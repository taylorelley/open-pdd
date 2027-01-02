#!/usr/bin/env python3
"""Guide a person through the reviews that wait, one question at a time.

Usage:
  pdd_review.py <crate>        (people run it as: open-pdd review [<dir>])

For people only, in a terminal of their own: it refuses to start without one,
and inside a coding agent's session. It shows each requirement with its formal
text and asks whether that is right, then the trusted register entry by entry,
open change requests with their diffs, and code review R7. Nothing is recorded
until the end, after one last question; a "no" anywhere in a review means that
review is not recorded, and the reasons are printed for the agent.

It records through the same functions as /pdd-approve (pdd_approve.py), so the
records, signatures, locks and refusals are the same. Before recording, it
checks that every file is still what was shown.
"""

import contextlib
import io
import os
import pathlib
import re
import shutil
import sys
import textwrap

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pdd_approve as approvals  # noqa: E402
import pdd_spec as spec  # noqa: E402
from pdd_approve import Refuse, title  # noqa: E402


class Quit(Exception):
    """The person stopped. Nothing since the last record is kept."""


class Screen:
    """Plain output and questions. Colour only where a terminal wants it."""

    def __init__(self):
        self.colour = not os.environ.get("NO_COLOR") and os.environ.get("TERM") != "dumb"
        self.width = min(shutil.get_terminal_size((88, 24)).columns, 100)

    def bold(self, s: str) -> str:
        return f"\033[1m{s}\033[0m" if self.colour else s

    def say(self, s: str = "") -> None:
        print(s, flush=True)

    def head(self, s: str) -> None:
        self.say("\n" + "-" * self.width)
        self.say(self.bold(s) + "\n")

    def prose(self, s: str) -> None:
        for para in s.splitlines():
            self.say(textwrap.fill(para, self.width, subsequent_indent="  " if para.startswith("- ") else "",
                                   break_long_words=False, break_on_hyphens=False) if para.strip() else "")

    def line(self, prompt: str) -> str:
        try:
            return input(self.bold(prompt) + " ").strip()
        except (EOFError, KeyboardInterrupt):
            raise Quit from None

    def choose(self, question: str, **choices: str) -> str:
        """One of the choices, by its first letter or whole word. There is no
        default: an empty line is never an answer."""
        keys = {**choices, "q": "quit"}
        while True:
            a = self.line(f"{question} [{' / '.join(f'{k} = {v}' for k, v in keys.items())}]").lower()
            hit = next((k for k, v in keys.items() if a in (k, v)), None)
            if hit == "q":
                raise Quit
            if hit:
                return hit


def readable(md: str) -> str:
    """Markdown as plain text for a terminal: no fences, tags or emphasis."""
    md = re.sub(r"</?(details|summary)>", "", md)
    md = re.sub(r"<!--.*?-->", "", md, flags=re.S)
    out, code = [], False
    for l in md.splitlines():
        if l.startswith("```"):
            code = not code
            continue
        out.append("    " + l if code else re.sub(r"\*\*(.+?)\*\*", r"\1", l).removeprefix("> ").rstrip("\r"))
    return re.sub(r"\n{3,}", "\n\n", "\n".join(out)).strip("\n")


def formal_sections(crate: pathlib.Path) -> tuple[str, dict[str, str]]:
    """(shared vocabulary, requirement -> what the spec says about it)."""
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        spec.cmd_decisions(crate)
    shared, by_id = "", {}
    for part in re.split(r"(?m)^### ", buf.getvalue())[1:]:
        name, _, body = part.partition("\n")
        body = re.sub(r"(?m)^\*\*Decision .*$", "", body).replace(" Is that right?", "")
        if name.strip() == "Shared vocabulary":
            shared = body
        else:
            # The requirement's own text is shown from the intent file.
            by_id[name.strip()] = re.sub(r"(?s)^\s*\*\*The requirement\*\*\n+((?:>[^\n]*\n)*)", "", body)
    return shared, by_id


def rest_of_intent(crate: pathlib.Path) -> str:
    """The intent file without its requirements and its sign-off table: the
    scope, assumptions and answers, which R1 approves as well."""
    f = crate / spec.input_files(spec.load_config(crate))[0]
    out, keep = [], True
    for l in f.read_text(encoding="utf-8").splitlines():
        if re.match(r"#+\s", l):
            keep = not (spec.REQ_HEADING.match(l) or re.match(r"#+\s.*sign-?off", l, re.I))
        if keep:
            out.append(l)
    return "\n".join(out)


class Review:
    def __init__(self, crate: pathlib.Path, scr: Screen):
        self.crate, self.scr = crate, scr
        self.opts: dict = {}
        self.noes: list[tuple[str, str]] = []
        self.recorded: list[str] = []

    # ------------------------------------------------------------ who

    def people(self) -> None:
        git = all(approvals.git_config(self.crate, k) for k in ("user.name", "user.email"))
        while not git and not all(approvals.parse_person(self.opts.get("approver", ""))):
            self.opts["approver"] = self.scr.line("Your name and email, as Name <email>:")
        self.who, self.need = approvals.who_is(self.crate, self.opts)
        self.who["via"] = "guided-review"
        self.scr.say(f"You are recorded as:  {self.who['approver']}"
                     + (f"  (from git config; signing with {self.who['key']})" if self.who["key"] else
                        "  (from git config)" if git else ""))

    def author(self) -> None:
        """Who directed the agent. Asked once, then remembered in this clone."""
        if self.opts.get("author"):
            return
        known = approvals.git_config(self.crate, "pdd.author")
        ask = "Who directed the agent that wrote this? Name <email>, or `me`"
        while True:
            a = self.scr.line(f"{ask}{f', or Enter for {known}' if known else ''}:")
            a = self.who["approver"] if a.lower() == "me" else a or known
            if not a:
                continue
            problem = approvals.people_problem(self.who["person"], approvals.parse_person(a),
                                               approvals.independence_required(self.crate))
            if not problem:
                break
            self.scr.prose(problem)
        self.opts["author"] = a
        approvals.remember_author(self.crate, a)

    # ------------------------------------------------------------ asking

    def ask(self, what: str, question: str) -> bool:
        """A yes or no. A no asks why, for the agent."""
        if self.scr.choose(question, y="yes", n="no") == "y":
            return True
        self.noes.append((what, self.scr.line("What is wrong?") or "(no reason given)"))
        return False

    def requirements(self, r1: bool, r2: bool) -> bool:
        shared, formal = formal_sections(self.crate) if r2 else ("", {})
        reqs = spec.requirement_text(self.crate)
        ok = True
        if r1:
            self.scr.head("Scope, assumptions and answers")
            self.scr.prose(readable(rest_of_intent(self.crate)))
            self.scr.say()
            ok &= self.ask("intent.md", "Is this right?")
        if shared:
            self.scr.head("Words the spec uses")
            self.scr.say(readable(shared))
            self.scr.say()
            ok &= self.ask("shared definitions", "Do these mean what they say?")
        for n, (rid, text) in enumerate(reqs, 1):
            self.scr.head(f"{rid}   requirement {n} of {len(reqs)}")
            self.scr.prose(readable(text))
            if r2:
                self.scr.say("\n" + self.scr.bold("What the prover is told") + "\n")
                self.scr.say(readable(formal.get(rid, "")) or "Nothing formal states this requirement.")
            self.scr.say()
            question = ("Is this what you want, and does the formal text say it, no more and no less?" if r1 and r2
                        else "Is this what you want?" if r1 else "Does the formal text say this, no more and no less?")
            ok &= self.ask(rid, question)
        if r2:
            self.scr.head("open-pdd.toml: what each function promises, and how the gates run")
            self.scr.say((self.crate / "open-pdd.toml").read_text(encoding="utf-8").strip() + "\n")
            ok &= self.ask("open-pdd.toml", "Is this right?")
        return ok

    def register(self) -> tuple[bool, list[str]]:
        """(accepted, entries to sign off)."""
        text = (self.crate / "trusted.md").read_text(encoding="utf-8")
        entries = re.findall(r"(?m)^#+\s+(TCB-\d+)", text)
        before = re.split(r"(?m)^#+\s+TCB-\d+", text)[0]
        self.scr.head(f"Trusted without proof: {len(entries)} entr{'y' if len(entries) == 1 else 'ies'}")
        self.scr.prose(readable(before))
        ok, sign = True, []
        if not entries:
            return self.ask("trusted.md", "Is it right that nothing else is trusted?"), sign
        for n, entry in enumerate(entries, 1):
            body, value = approvals.entry_body(text, entry) or ("", "")
            pending = not value.replace("_pending_", "").strip()
            self.scr.head(f"{entry}   entry {n} of {len(entries)}"
                          + ("" if pending else f"   signed off: {value}"))
            self.scr.prose(readable(re.sub(rf"^#+\s+{entry}[ \t:.-]*", "", body)))
            self.scr.say()
            yes = self.ask(entry, "Do you accept trusting this without proof" + (", and sign it off?" if pending else "?"))
            ok &= yes
            if yes and pending:
                sign.append(entry)
        return ok, sign

    # ------------------------------------------------------------ recording

    def snapshot(self, cr: str | None = None) -> dict[str, str]:
        """The files a decision rests on, by hash; with `cr`, that change
        request and its proposal as well."""
        files = {f for fs in approvals.default_files(self.crate).values() for f in fs}
        files |= set(approvals.code_review_files(self.crate)) | set(approvals.locked_files(approvals.load(self.crate)))
        if cr:
            files |= {f"change-requests/{cr}{end}" for end in (".md", ".proposal.json")}
        return {f: approvals.sha256(self.crate / f) for f in sorted(files) if (self.crate / f).is_file()}

    def same(self, then: dict[str, str], cr: str | None = None) -> None:
        now = self.snapshot(cr)
        changed = sorted(f for f in now.keys() | then.keys() if now.get(f) != then.get(f))
        if changed:
            raise Refuse(f"{', '.join(changed)} changed while you were reading. "
                         f"Nothing {'more ' if self.recorded else ''}was recorded; start again.")

    def record(self, make, then: dict[str, str] | None = None, cr: str | None = None) -> None:
        """Apply one pdd_approve action, with the code it would have shown.
        The action holds the files as `make` read them and refuses if they
        change after that, so `then` is compared once it has read them."""
        _, basis, apply = make()
        if then is not None:
            self.same(then, cr)
        who = self.who
        code = approvals.confirmation_code(self.crate, basis, who, self.opts)
        for l in apply(code):
            self.recorded.append(l)
            self.scr.say(f"  {l}")

    # ------------------------------------------------------------ steps

    def change_requests(self) -> None:
        folder = self.crate / "change-requests"
        for md in sorted(folder.glob("CR-*.md")) if folder.is_dir() else []:
            cr = md.stem
            then = self.snapshot(cr)
            text = md.read_text(encoding="utf-8")
            if not approvals.cr_status(text).lower().startswith("open"):
                continue
            self.scr.head(f"Change request {cr}")
            self.scr.prose(readable(text))
            prop, _ = approvals.load_proposal(self.crate, cr)
            if prop:
                self.scr.say("\n" + self.scr.bold("The change") + "\n\n" + approvals.proposal_diff(self.crate, prop))
            else:
                self.scr.say("\nThe agent has proposed no change to a file yet.")
            self.scr.say()
            self.same(then, cr)  # what was printed is what `then` holds
            a = self.scr.choose(f"Decide {cr}?", a="accept", r="reject", s="skip")
            if a == "s" or a == "a" and not self.entries_of(cr, prop):
                continue
            self.opts["note"] = self.scr.line("A note for the record (Enter for none):")
            decision = {"a": "accept", "r": "reject"}[a]
            try:
                lines, basis, apply = approvals.tui_change_request(self.crate, cr, decision, self.opts, self.who)
                self.scr.say()
                for l in lines:
                    if l.startswith(("WARNING", "STALE", "Then", "  ")) and not l.startswith("   "):
                        self.scr.say(l)
                if self.scr.choose(f"Record: {cr} {decision}ed by {self.who['approver']}?", y="yes", n="no") == "y":
                    self.record(lambda b=basis, x=apply: (None, b, x), then, cr)
            except Refuse as exc:
                self.scr.prose(f"Not recorded: {exc}")
            finally:
                self.opts.pop("note", None)
                self.opts.pop("signoff", None)

    def entries_of(self, cr: str, prop: dict | None) -> bool:
        """Accepting a change to the register signs off the entries it adds or
        changes, so each is asked about. False if the person does not accept one."""
        new = ((prop or {}).get("files", {}).get("trusted.md") or {}).get("content")
        if new is None:
            return True
        reg = self.crate / "trusted.md"
        entries = approvals.unsigned_changed_entries(reg.read_text() if reg.is_file() else "", new)
        for entry in entries:
            self.scr.head(f"{entry}   new or changed by {cr}")
            self.scr.prose(readable(approvals.entry_body(new, entry)[0]))
            self.scr.say()
            if not self.ask(f"{cr}, {entry}", "Do you accept trusting this without proof, and sign it off?"):
                self.scr.say(f"\nYou said no, so {cr} is not accepted. It stays open.")
                return False
        if entries:
            self.opts["signoff"] = ",".join(entries)
        return True

    def waiting(self) -> list[str]:
        """The reviews whose files exist and are not approved as they are."""
        latest = approvals.locked_files(approvals.load(self.crate))
        out = []
        for r in approvals.DEFAULT_FILES:
            files = approvals.review_files(self.crate, latest, r)
            if not all((self.crate / f).is_file() for f in files):
                break  # later reviews build on this one
            stands = [f in latest and latest[f]["sha256"] == approvals.sha256(self.crate / f)
                      and not latest[f]["simulated"] and not latest[f]["autonomous"] for f in files]
            if not all(stands):
                out.append(r)
        return out

    def reviews(self) -> None:
        wait = self.waiting()
        if not wait:
            self.signoffs()
            return
        together = wait == list(approvals.DEFAULT_FILES) and not approvals.load(self.crate)["approvals"] and not (
            approvals.independence_required(self.crate) or approvals.signatures_required(self.crate))
        # Signing an entry of a register that is already locked records R3 at
        # once, and then the three can no longer be recorded as one.
        together = together and not (self.unsigned() and "trusted.md" in approvals.cli_locked(self.crate))
        self.author()
        for group in [wait] if together else [[r] for r in wait]:
            # Find out now what would be refused, not after the questions.
            target = (lambda: approvals.tui_all(self.crate, self.opts, self.who)) if together else \
                (lambda r=group[0]: approvals.tui_review(self.crate, r, self.opts, self.who))
            target()
            then = self.snapshot()
            self.scr.say(f"\nNow: {' and '.join(title(r) for r in group)}.")
            ok, sign = True, []
            if "R1" in group or "R2" in group:
                ok &= self.requirements("R1" in group, "R2" in group)
            if "R3" in group:
                accepted, sign = self.register()
                ok &= accepted
            if not ok:
                self.scr.say(f"\nYou said no, so {' and '.join(title(r) for r in group)} "
                             f"{'is' if len(group) == 1 else 'are'} not recorded.")
                return
            what = ", ".join(title(r) for r in group) + (f", and sign-offs {', '.join(sign)}" if sign else "")
            self.scr.head("You said yes to everything")
            self.scr.prose(f"This records, as {self.who['approver']}: {what}. The files are then locked: "
                           "changing them needs a change request that you accept."
                           if "R3" in group else f"This records, as {self.who['approver']}: {what}. "
                           "An agent cannot change those files after it.")
            shown = {f for fs in approvals.default_files(self.crate).values() for f in fs}
            unseen = sorted(approvals.cli_lock_list(self.crate) - shown) if "R3" in group else []
            if unseen:
                self.scr.prose(f"Locked with them, and not shown here: {', '.join(unseen)}. Look at them too if "
                               "they have changed.")
            if "R2" in group:
                self.scr.prose("Proof bodies were not shown: the prover checks those.")
            self.scr.say()
            if self.scr.choose("Record it?", y="yes", n="no") == "n":
                return
            self.same(then)
            register = (self.crate / "trusted.md").read_text(encoding="utf-8") if sign else ""
            for entry in sign:
                self.record(lambda e=entry: approvals.tui_signoff(self.crate, e, self.opts, self.who))
            if sign:
                # Signing changed the sign-off lines of the register, and nothing else.
                now = (self.crate / "trusted.md").read_text(encoding="utf-8")
                plain = [[l for l in t.splitlines() if not approvals.SIGNOFF_LINE.match(l)] for t in (register, now)]
                if plain[0] != plain[1]:
                    raise Refuse("trusted.md changed while the sign-offs were recorded. The review was not recorded.")
                then["trusted.md"] = approvals.sha256(self.crate / "trusted.md")
            if group == ["R3"] and sign and "R3" not in self.waiting():
                continue  # signing a locked register already recorded R3
            self.record(target, then)

    def unsigned(self) -> list[str]:
        """Entries of the register that nobody has signed off."""
        reg = self.crate / "trusted.md"
        text = reg.read_text(encoding="utf-8") if reg.is_file() else ""
        return [e for e in re.findall(r"(?m)^#+\s+(TCB-\d+)", text)
                if not (approvals.entry_body(text, e) or ("", "x"))[1].replace("_pending_", "").strip()]

    def signoffs(self) -> None:
        """Sign off what is left in a register that is approved."""
        for entry in self.unsigned():
            then = self.snapshot()
            text = (self.crate / "trusted.md").read_text(encoding="utf-8")
            self.scr.head(f"{entry}   not signed off")
            self.scr.prose(readable(approvals.entry_body(text, entry)[0]))
            self.scr.say()
            a = self.scr.choose(f"Sign off {entry} as {self.who['approver']}?", y="yes", s="skip")
            if a == "y":
                self.record(lambda e=entry: approvals.tui_signoff(self.crate, e, self.opts, self.who), then)

    def code(self) -> None:
        """R7: the files no prover checks, once the three reviews stand."""
        st = approvals.code_review_state(self.crate)
        if self.waiting() or not approvals.load(self.crate)["approvals"]:
            return
        rec = st["record"] or {}
        if not st["files"] or st["state"] == "current" and not (rec.get("simulated") or rec.get("autonomous")):
            return
        self.scr.head(f"{title('R7')}: {len(st['files'])} file(s) that no prover checks")
        self.scr.prose("This records that you have read them line by line, so read them first. You can do it later.")
        for f in st["files"]:
            self.scr.say(f"  {f}" + ("  (changed since the last code review)" if rec and f in st["changed"] else ""))
        self.scr.say()
        if self.scr.choose("Review them now?", y="yes", s="skip") == "s":
            return
        self.author()
        # The files as they are now: one may have come or gone since the list.
        then = self.snapshot()
        files = approvals.code_review_files(self.crate)
        self.same(then)
        for n, f in enumerate(files, 1):
            self.scr.head(f"{f}   file {n} of {len(files)}")
            body = (self.crate / f).read_text(encoding="utf-8", errors="replace").splitlines()
            for i, l in enumerate(body, 1):
                self.scr.say(f"{i:4}  {l}")
            self.scr.say()
            if not self.ask(f, f"Have you read {f}, and is it right?"):
                self.scr.say(f"\nYou said no, so {title('R7')} is not recorded.")
                return
        if self.scr.choose(f"Record {title('R7')} as {self.who['approver']}?", y="yes", n="no") == "y":
            self.record(lambda: approvals.tui_code_review(self.crate, self.opts, self.who), then)

    def run(self) -> int:
        self.scr.say(self.scr.bold(f"Review of {self.crate.resolve().name}"))
        self.scr.prose("Answer each question. Nothing is recorded until you confirm at the end of a review; "
                       "q stops at any time.\n")
        status = 0
        try:
            self.people()
            self.change_requests()
            self.reviews()
            if not self.noes:
                self.code()
        except Quit:
            self.scr.say("\nStopped.")
        except (Refuse, approvals.ConfigError, OSError, ValueError) as exc:
            self.scr.prose(f"\nStopped: {exc}")
            status = 1
        if self.noes:
            self.scr.say("\nGive this to your agent:\n")
            for what, why in self.noes:
                self.scr.say(f"  - {what}: {why}")
        elif not self.recorded and not status:
            self.scr.say("\nNothing was recorded.")
        self.scr.say("\nNext: open-pdd status")
        return status


def main() -> int:
    if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
        print(__doc__)
        return 0 if sys.argv[1:] in (["-h"], ["--help"]) else 2
    crate = pathlib.Path(sys.argv[1])
    if any(os.environ.get(k) for k in approvals.AGENT_ENV):
        print("open-pdd review is for people, and this is a coding agent's session. Open a terminal of your own, "
              "or type /pdd-approve in the agent.", file=sys.stderr)
        return 2
    if not (sys.stdin.isatty() and sys.stdout.isatty()):
        print("open-pdd review asks questions, so it needs a terminal.", file=sys.stderr)
        return 2
    if not (crate / "open-pdd.toml").is_file():
        print(f"{crate} has no open-pdd.toml.", file=sys.stderr)
        return 2
    return Review(crate, Screen()).run()


if __name__ == "__main__":
    sys.exit(main())
