#!/usr/bin/env python3
"""Record the agent's own decisions, in autonomous mode only.

  pdd_auto.py <crate> R1|R2|R3 [again] --reason "..."
  pdd_auto.py <crate> TCB-nn           --reason "..."
  pdd_auto.py <crate> CR-nnn accept|reject --reason "..." [--signoff TCB-nn,...]

Works only where pdd-agent.json sets autonomous mode (see pdd_approve.py),
which a person does. It writes the same records as /pdd-approve through the
same checks, but each one is marked "autonomous" and names the agent, never
a person: it says that the agent decided, not that anyone reviewed the work.

With no person to ask, the order of the workflow is checked here instead:
  R1      intent.md has no unanswered question
  R2      R1 holds; pdd_spec.py check passes; spec-review.md exists
  TCB-nn  R2 holds
  R3      R2 holds; every register entry is signed off; then pdd.lock is written
"""

import argparse
import os
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pdd_approve as A  # noqa: E402


def agent_name() -> tuple[str, str]:
    if os.environ.get("CLAUDECODE"):
        return "Claude Code", "claude-code"
    if os.environ.get("OPENCODE") or os.environ.get("OPENCODE_BIN_PATH"):
        return "OpenCode", "opencode"
    return "Coding agent", "agent"


def require_review(crate: pathlib.Path, review: str) -> None:
    latest = A.locked_files(A.load(crate))
    for f in A.DEFAULT_FILES[review]:
        p = crate / f
        if f not in latest or not p.is_file() or A.sha256(p) != latest[f]["sha256"]:
            raise A.Refuse(f"{f} is not approved at {review} as it stands; do {review} first.")


def check_order(crate: pathlib.Path, target: str) -> None:
    if target == "R2":
        require_review(crate, "R1")
        if not (crate / "spec-review.md").is_file():
            raise A.Refuse("there is no spec-review.md; do the spec check (stage 2a) first.")
        proc = subprocess.run([sys.executable, str(HERE / "pdd_spec.py"), "check", str(crate)],
                              capture_output=True, text=True)
        if proc.returncode != 0:
            raise A.Refuse(f"pdd_spec.py check fails:\n{(proc.stdout + proc.stderr).strip()}")
    elif target == "R3" or target.startswith("TCB-"):
        require_review(crate, "R2")
    if target == "R3" and (crate / "trusted.md").is_file():
        text = (crate / "trusted.md").read_text()
        pending = [e for e in sorted(set(re.findall(r"^\s*#+\s*(TCB-\d+)\b", text, re.M)))
                   if not A.entry_body(text, e)[1].replace("_pending_", "").strip()]
        if pending:
            raise A.Refuse(f"{', '.join(pending)} not signed off yet; decide each entry first.")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("crate", type=pathlib.Path)
    ap.add_argument("target")
    ap.add_argument("word", nargs="?", choices=["again", "accept", "reject"])
    ap.add_argument("--reason", required=True, help="why, for whoever reads the record later")
    ap.add_argument("--signoff", default="", help="entries to sign off with an accepted change request")
    args = ap.parse_args()
    crate, target, word = args.crate, args.target.upper(), args.word
    try:
        if not crate.is_dir():
            raise A.Refuse(f"{crate} is not a directory: name the crate directory.")
        why = A.human_mode_reason(crate)
        if why:
            raise A.Refuse(f"a person decides here: {why}. They use /pdd-approve.")
        if not args.reason.strip():
            raise A.Refuse("give a --reason.")
        name, slug = agent_name()
        name += " (autonomous agent)"
        who = {"approver": name, "person": (name, None), "via": f"autonomous:{slug}", "key": None,
               "signer": None, "agent": True}
        opts = {"note": " ".join(args.reason.split()), "signoff": args.signoff}
        if target in A.DEFAULT_FILES and word in (None, "again"):
            check_order(crate, target)
            opts["again"] = word == "again"
            lines, basis, apply = A.tui_review(crate, target, opts, who)
        elif re.fullmatch(r"TCB-\d+", target) and word is None:
            check_order(crate, target)
            lines, basis, apply = A.tui_signoff(crate, target, opts, who)
        elif re.fullmatch(r"CR-\d+", target) and word in ("accept", "reject"):
            lines, basis, apply = A.tui_change_request(crate, target, word, opts, who)
        else:
            raise A.Refuse("use R1|R2|R3 [again], TCB-nn, or CR-nnn accept|reject.")
        done = apply(A.code_of(str(crate.resolve()), *basis, name, opts["note"]))
    except (A.Refuse, A.ConfigError, OSError, ValueError) as exc:
        print(f"Refused: {exc}\n\nRESULT: NOTHING RECORDED", file=sys.stderr)
        return 2
    print("\n".join(lines + [""] + done))
    print("\nRESULT: RECORDED as the agent's decision (no person has reviewed it)")
    return 1 if any("open-pdd lock FAILED" in d for d in done) else 0


if __name__ == "__main__":
    sys.exit(main())
