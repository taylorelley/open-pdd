#!/usr/bin/env python3
"""Stage a proposed change to locked files, for a person to decide.

Usage:
  pdd_change.py propose <crate> CR-nnn <file>=<draft> [<file>=<draft> ...] --author "Name <email>"
  pdd_change.py show    <crate> [CR-nnn]

An agent may not edit a locked file (one approved at R1, R2 or R3, or listed
in pdd.lock). When one must change, the agent raises a change request
(change-requests/CR-nnn.md, /pdd-change-request), writes the new content in
a draft file somewhere it may write (never the locked file itself), and runs
`propose`. That writes:

  change-requests/CR-nnn.proposal.json  each file's current SHA-256 (the base
                                        the proposal was drafted against),
                                        its new content and new SHA-256
  change-requests/CR-nnn.diff           the same change as a unified diff,
                                        for people to read

Nothing else changes. A person decides with `/pdd-approve <crate> CR-nnn
accept` (or `reject`) typed in the agent's TUI, or `pdd_approve.py tui ...`
from their own shell. Accepting checks that every file still has its base
hash, writes the new content, records the decision and the new approvals
for the reviews that own the changed files, and re-locks.

`propose` refuses a change that fills in or changes a sign-off or decision
(it may reset one to _pending_, since a changed entry needs a fresh
sign-off), a change to approvals.json or pdd.lock, a path outside the crate,
and a change request that is already decided. Running it again for the same
change request replaces the proposal, until a person decides.

--author names the person who directed the agent, with their email. Where
independence is required (a standards profile, or pdd-agent.json sets
require_independent_approvals) the person who decides must be someone else.
The agent asks the person for it;
it never makes up a name.
"""

import argparse
import datetime
import hashlib
import json
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "hooks"))
import pdd_approve as A  # noqa: E402
from pdd_guard import signoff_lines  # noqa: E402


def fail(msg: str) -> int:
    print(f"Refusing: {msg}", file=sys.stderr)
    return 2


def cmd_propose(args) -> int:
    crate = pathlib.Path(args.crate)
    if not crate.is_dir():
        return fail(f"{crate} is not a directory: name the crate directory.")
    cr = args.cr.upper()
    if not re.fullmatch(r"CR-\d+", cr):
        return fail(f"{args.cr} is not a change-request number (CR-001, CR-002, ...).")
    crs = crate / "change-requests"
    if crs.is_symlink() or not crs.is_dir():
        return fail(f"{crs} must be a directory in the crate (not a link).")
    md = crs / f"{cr}.md"
    if not md.is_file():
        return fail(f"write the change request {md} first (/pdd-change-request), then propose its change.")
    status = A.cr_status(md.read_text())
    if not status.lower().startswith("open"):
        return fail(f"{cr} is not open (Status: {status or 'missing'}); it needs a `- **Status:** open` line, and a "
                    "decided change request takes a new one.")
    name, email = A.parse_person(args.author or "")
    try:
        autonomous = A.human_mode_reason(crate) is None
    except A.ConfigError as exc:
        return fail(str(exc))
    if not email and (name or not autonomous):
        return fail("give --author \"Name <email>\": the person who directed you. Ask them; do not guess.")
    latest = A.locked_files(A.load(crate))
    cli = A.cli_locked(crate)
    files, notes = {}, []
    for spec in args.changes:
        f, eq, draft = spec.partition("=")
        if not eq or not f or not draft:
            return fail(f"{spec}: give each change as <file in the crate>=<draft file>.")
        f = A.norm(f)
        if pathlib.PurePosixPath(f).is_absolute() or f.split("/")[0] == "..":
            return fail(f"{f} is not inside the crate; give a path relative to {crate}.")
        if pathlib.PurePosixPath(f).name in (A.LOCK_NAME, "pdd.lock"):
            return fail(f"{f} is written only by the approval tools, never proposed.")
        target = crate / f
        try:
            target.resolve().relative_to(crate.resolve())
        except ValueError:
            return fail(f"{f} resolves outside the crate.")
        d = pathlib.Path(draft)
        if not d.is_file():
            return fail(f"draft {draft} does not exist.")
        try:
            if d.resolve() == target.resolve():
                return fail(f"the draft for {f} is the file itself; draft the new content in another file.")
        except OSError:
            pass
        new = d.read_text(encoding="utf-8")
        old = target.read_text() if target.exists() else ""
        added = signoff_lines(new) - signoff_lines(old)
        if added:
            return fail(f"the new {f} fills in or changes a sign-off or decision ({sorted(added)[0]}); "
                        "only people do that. Leave sign-offs as they are or reset them to _pending_.")
        if new == old:
            return fail(f"the draft for {f} is the same as the current file.")
        if f not in latest and f not in cli:
            notes.append(f"{f} is not locked; you could edit it directly, but it is included in the proposal.")
        files[f] = {"base_sha256": A.sha256(target) if target.exists() else None,
                    "sha256": hashlib.sha256(new.encode()).hexdigest(), "content": new}
    prop = {"change_request": cr, "author": A.show((name, email)),
            "date": datetime.date.today().isoformat(), "files": files,
            "note": "Proposal drafted by a coding agent. Not applied. "
                    + ("The agent decides with pdd_auto.py (autonomous mode)." if autonomous
                       else "A person decides with /pdd-approve.")}
    problem = A.proposal_problem(crate, prop)
    if problem:
        return fail(problem)
    out = crs / f"{cr}.proposal.json"
    try:
        A.write_safely(out, json.dumps(prop, indent=2, ensure_ascii=False) + "\n")
        A.write_safely(crs / f"{cr}.diff", A.proposal_diff(crate, prop))
    except OSError as exc:
        return fail(str(exc))
    for n in notes:
        print(f"Note: {n}")
    print(f"Proposed {len(files)} file change(s) for {cr}: {', '.join(files)}.")
    if autonomous:
        print(f"Wrote {out} and {cr}.diff. Nothing is applied. Autonomous mode: decide it with")
        print(f"  pdd_auto.py {args.crate} {cr} accept --reason \"...\"    (or reject)")
        return 0
    print(f"Wrote {out} and {cr}.diff. Nothing is applied. The person reviews it with:")
    print(f"  /pdd-approve {args.crate} {cr} accept    (or reject)")
    return 0


def cmd_show(args) -> int:
    crate = pathlib.Path(args.crate)
    crs = crate / "change-requests"
    names = [args.cr.upper()] if args.cr else sorted(p.name[:-len(".proposal.json")]
                                                     for p in crs.glob("CR-*.proposal.json"))
    if not names:
        print("No proposals.")
        return 0
    for cr in names:
        try:
            prop, _ = A.load_proposal(crate, cr)
        except A.Refuse as exc:
            print(f"{cr}: {exc}")
            continue
        if prop is None:
            print(f"{cr}: no proposal.")
            continue
        md = crs / f"{cr}.md"
        status = A.cr_status(md.read_text()) if md.exists() else "(no CR file)"
        print(f"{cr}  status: {status}  author: {prop.get('author', '?')}  drafted: {prop.get('date', '?')}")
        for f, e in sorted(prop["files"].items()):
            p = crate / f
            cur = A.sha256(p) if p.exists() else None
            print(f"  {f}: {'applies cleanly' if cur == e['base_sha256'] else 'STALE (changed since drafted)'}")
        print(A.proposal_diff(crate, prop))
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("propose")
    p.add_argument("crate")
    p.add_argument("cr")
    p.add_argument("changes", nargs="+", metavar="FILE=DRAFT")
    p.add_argument("--author", help="required, except in autonomous mode")
    s = sub.add_parser("show")
    s.add_argument("crate")
    s.add_argument("cr", nargs="?")
    args = ap.parse_args()
    return {"propose": cmd_propose, "show": cmd_show}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
