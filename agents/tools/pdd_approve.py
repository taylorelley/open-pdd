#!/usr/bin/env python3
"""Record and check review approvals that lock open-pdd artefacts.

Usage:
  pdd_approve.py approve <crate> --review R1|R2|R3 --approver NAME --author NAME [--file F ...]
  pdd_approve.py status  <crate>
  pdd_approve.py verify  <crate>

`approve` is for people. It records, in <crate>/approvals.json, who approved
which files at which review, with each file's SHA-256. Recorded files are
locked: agent hooks refuse edits to them, and `verify` fails if any of them
has changed since its latest approval. Default files per review:

  R1  intent.md       (high-level requirements)
  R2  src/spec.rs     (formal spec)
  R3  trusted.md      (trusted-boundary register)

`verify` is the stand-in for the spec-lock gate until the open-pdd CLI
provides it (see docs/cli.md). It fails (exit 1) if any locked file is
missing or differs from its approved hash, or if an approval record names
the same person as author and approver.

This is a convenience, not access control. A person (or an agent) with write
access to the repository can edit approvals.json; protect it with code owners
and branch protection, and keep approval records in the applicant's records
system. As a guard against accidents, `approve` refuses to run inside a
coding-agent session it can detect.
"""

import argparse
import datetime
import hashlib
import json
import os
import pathlib
import sys

DEFAULT_FILES = {"R1": ["intent.md"], "R2": ["src/spec.rs"], "R3": ["trusted.md"]}
AGENT_ENV = ("CLAUDECODE", "OPENCODE", "OPENCODE_BIN_PATH", "AI_AGENT")
LOCK_NAME = "approvals.json"


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load(crate: pathlib.Path) -> dict:
    p = crate / LOCK_NAME
    if not p.exists():
        return {"approvals": []}
    return json.loads(p.read_text())


def locked_files(data: dict) -> dict[str, dict]:
    """Latest approval record for each locked file."""
    latest: dict[str, dict] = {}
    for rec in data.get("approvals", []):
        for f, h in rec.get("files", {}).items():
            latest[f] = {"sha256": h, "review": rec.get("review"), "approver": rec.get("approver"),
                         "date": rec.get("date")}
    return latest


def cmd_approve(args) -> int:
    agent_vars = [v for v in AGENT_ENV if os.environ.get(v)]
    if agent_vars:
        print(f"Refusing: this looks like a coding-agent session ({', '.join(agent_vars)} set). "
              "Approvals are recorded by people, from their own shell.", file=sys.stderr)
        return 2
    if args.approver.strip().lower() == args.author.strip().lower():
        print("Refusing: the approver must not be the author (the person who directed the agent).",
              file=sys.stderr)
        return 2
    crate = pathlib.Path(args.crate)
    files = args.file or DEFAULT_FILES[args.review]
    hashes = {}
    for f in files:
        p = crate / f
        if not p.is_file():
            print(f"Refusing: {p} does not exist.", file=sys.stderr)
            return 2
        hashes[f] = sha256(p)
    data = load(crate)
    data["approvals"].append({
        "review": args.review,
        "approver": args.approver,
        "author": args.author,
        "date": datetime.date.today().isoformat(),
        "files": hashes,
    })
    (crate / LOCK_NAME).write_text(json.dumps(data, indent=2) + "\n")
    print(f"Recorded {args.review} approval by {args.approver}; locked: {', '.join(files)}")
    return 0


def check(crate: pathlib.Path) -> tuple[list[str], list[str]]:
    data = load(crate)
    lines, errors = [], []
    for rec in data.get("approvals", []):
        if str(rec.get("approver", "")).strip().lower() == str(rec.get("author", "")).strip().lower():
            errors.append(f"{rec.get('review')}: approver and author are the same person")
    for f, rec in sorted(locked_files(data).items()):
        p = crate / f
        if not p.is_file():
            state = "MISSING"
            errors.append(f"{f}: approved at {rec['review']} but missing")
        elif sha256(p) != rec["sha256"]:
            state = "CHANGED since approval"
            errors.append(f"{f}: changed since its {rec['review']} approval; needs a change request "
                          "and re-review")
        else:
            state = "unchanged"
        lines.append(f"{rec['review']}  {f}  approved by {rec['approver']} on {rec['date']}  "
                     f"sha256 {rec['sha256'][:12]}  {state}")
    for review, files in DEFAULT_FILES.items():
        for f in files:
            if f not in locked_files(data):
                lines.append(f"{review}  {f}  not approved")
    return lines, errors


def cmd_status(args) -> int:
    lines, errors = check(pathlib.Path(args.crate))
    print("\n".join(lines))
    for e in errors:
        print(f"PROBLEM: {e}")
    return 0


def cmd_verify(args) -> int:
    lines, errors = check(pathlib.Path(args.crate))
    if errors:
        print("Approvals check FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1
    n = len(locked_files(load(pathlib.Path(args.crate))))
    print(f"Approvals check passed: {n} locked files unchanged since approval.")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("approve")
    a.add_argument("crate")
    a.add_argument("--review", required=True, choices=sorted(DEFAULT_FILES))
    a.add_argument("--approver", required=True)
    a.add_argument("--author", required=True)
    a.add_argument("--file", action="append")
    for name in ("status", "verify"):
        s = sub.add_parser(name)
        s.add_argument("crate")
    args = ap.parse_args()
    return {"approve": cmd_approve, "status": cmd_status, "verify": cmd_verify}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
