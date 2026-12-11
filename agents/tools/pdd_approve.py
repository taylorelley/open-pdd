#!/usr/bin/env python3
"""Record and check review approvals that lock open-pdd artefacts.

Usage:
  pdd_approve.py approve <crate> --review R1|R2|R3 --approver NAME --author NAME [--file F ...]
  pdd_approve.py status  <crate>
  pdd_approve.py verify  <crate> [--allow-simulated]

Add --simulated to `approve` to record a stand-in approval for a demo or a
test of the workflow (for example an agent driving an example end to end).
A simulated record is marked as such, locks files the same way, and is never
evidence: `verify` fails on it unless given --allow-simulated, and `status`
labels it SIMULATED.

`approve` is for people. It records, in <crate>/approvals.json, who approved
which files at which review, with each file's SHA-256. Recorded files are
locked: agent hooks refuse edits to them, and `verify` fails if any of them
has changed since its latest approval. Default files per review:

  R1  intent.md       (high-level requirements)
  R2  src/spec.rs     (formal spec) and open-pdd.toml (contract bindings)
  R3  trusted.md      (trusted-boundary register)

These review records sit beside the open-pdd CLI's own lock file
(pdd.lock, written by `open-pdd lock`, checked by the `spec-lock` gate; see
docs/cli.md). The CLI locks the approved set once, after R2 and R3; this
records who approved what at each review, and locks `intent.md` at R1 so
requirements cannot drift while they are formalised. After R3, the approver
also runs `open-pdd --config <crate> lock`.

`verify` fails (exit 1) if any recorded file is missing or differs from its
approved hash, if an approval record names the same person as author and
approver, if the crate has moved past a review with no record of it, or if a
file's latest approval was recorded at the wrong review (intent.md at R1,
src/spec.rs and open-pdd.toml at R2, trusted.md at R3).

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

DEFAULT_FILES = {"R1": ["intent.md"], "R2": ["src/spec.rs", "open-pdd.toml"], "R3": ["trusted.md"]}
# A review must be recorded once any artefact of a later stage exists.
REQUIRED_BY = {"R1": ["src/spec.rs"], "R2": ["trusted.md", "src/verified.rs"], "R3": ["src/verified.rs"]}
AGENT_ENV = ("CLAUDECODE", "OPENCODE", "OPENCODE_BIN_PATH", "AI_AGENT")
LOCK_NAME = "approvals.json"


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load(crate: pathlib.Path) -> dict:
    if not crate.is_dir():
        # A mistyped crate path must not read as an unapproved (stage 1) crate.
        print(f"{crate} is not a directory: name the crate directory (the one holding intent.md).",
              file=sys.stderr)
        sys.exit(2)
    p = crate / LOCK_NAME
    if not p.exists():
        return {"approvals": []}
    return json.loads(p.read_text())


def norm(f: str) -> str:
    """One spelling per file: crate-relative, `/`-separated, no `./` or `a/../`."""
    return pathlib.PurePosixPath(os.path.normpath(f.replace("\\", "/"))).as_posix()


def locked_files(data: dict) -> dict[str, dict]:
    """Latest approval record for each locked file (equivalent spellings of a path count as one file)."""
    latest: dict[str, dict] = {}
    for rec in data.get("approvals", []):
        for f, h in rec.get("files", {}).items():
            latest[norm(f)] = {"sha256": h, "review": rec.get("review"), "approver": rec.get("approver"),
                         "date": rec.get("date"), "simulated": bool(rec.get("simulated"))}
    return latest


def cmd_approve(args) -> int:
    agent_vars = [v for v in AGENT_ENV if os.environ.get(v)]
    if agent_vars and not args.simulated:
        print(f"Refusing: this looks like a coding-agent session ({', '.join(agent_vars)} set). "
              "Approvals are recorded by people, from their own shell.", file=sys.stderr)
        return 2
    if args.approver.strip().lower() == args.author.strip().lower():
        print("Refusing: the approver must not be the author (the person who directed the agent).",
              file=sys.stderr)
        return 2
    crate = pathlib.Path(args.crate)
    if not crate.is_dir():
        print(f"Refusing: {crate} is not a directory.", file=sys.stderr)
        return 2
    files = list(dict.fromkeys(norm(f) for f in (args.file or DEFAULT_FILES[args.review])))
    for f in files:
        if pathlib.PurePosixPath(f).is_absolute() or f.split("/")[0] == "..":
            print(f"Refusing: {f} is not inside the crate; give a path relative to {crate}.", file=sys.stderr)
            return 2
    for f in files:
        owner = next((r for r, fs in DEFAULT_FILES.items() if f in fs), None)
        if owner and owner != args.review:
            print(f"Refusing: {f} is approved at review {owner}, not {args.review}.", file=sys.stderr)
            return 2
    hashes = {}
    for f in files:
        p = crate / f
        try:
            p.resolve().relative_to(crate.resolve())
        except ValueError:
            print(f"Refusing: {f} resolves outside the crate (through a symlink).", file=sys.stderr)
            return 2
        if not p.is_file():
            print(f"Refusing: {p} does not exist.", file=sys.stderr)
            return 2
        hashes[f] = sha256(p)
    data = load(crate)
    record = {
        "review": args.review,
        "approver": args.approver,
        "author": args.author,
        "date": datetime.date.today().isoformat(),
        "files": hashes,
    }
    if args.simulated:
        record["simulated"] = True
        record["note"] = "Stand-in approval for a demo or workflow test. Not a review and not evidence."
    data["approvals"].append(record)
    (crate / LOCK_NAME).write_text(json.dumps(data, indent=2) + "\n")
    kind = "SIMULATED approval" if args.simulated else "approval"
    print(f"Recorded {args.review} {kind} by {args.approver}; locked: {', '.join(files)}")
    if args.lock:
        sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
        from pdd_gates import find_cli, repo_root
        cli = find_cli(repo_root())
        if cli is None:
            print("open-pdd CLI not found; run `open-pdd --config <crate> lock` yourself.", file=sys.stderr)
            return 1
        import subprocess
        proc = subprocess.run(cli + ["--config", args.crate, "lock"])
        return proc.returncode
    if args.review == "R3":
        print(f"Next, as approver: open-pdd --config {args.crate} lock  (or re-run with --lock)")
    return 0


def check(crate: pathlib.Path, allow_simulated: bool = False) -> tuple[list[str], list[str]]:
    data = load(crate)
    lines, errors = [], []
    sims = sorted({r.get("review") for r in data.get("approvals", []) if r.get("simulated")})
    if sims and not allow_simulated:
        errors.append(f"simulated approvals ({', '.join(sims)}) are not evidence; a person must review and "
                      "approve (or pass --allow-simulated for a demo)")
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
        sim = "  SIMULATED (not a review)" if rec["simulated"] else ""
        lines.append(f"{rec['review']}  {f}  approved by {rec['approver']} on {rec['date']}{sim}  "
                     f"sha256 {rec['sha256'][:12]}  {state}")
    for review, files in DEFAULT_FILES.items():
        for f in files:
            if f not in locked_files(data):
                lines.append(f"{review}  {f}  not approved")
    latest = locked_files(data)
    for review, needed_by in REQUIRED_BY.items():
        if any((crate / later).exists() for later in needed_by):
            for f in DEFAULT_FILES[review]:
                if f not in latest:
                    errors.append(f"{f}: no {review} approval recorded, but the crate has moved past "
                                  f"{review} ({', '.join(x for x in needed_by if (crate / x).exists())} exists)")
                elif latest[f]["review"] != review:
                    errors.append(f"{f}: its latest approval is recorded as {latest[f]['review']}, but this "
                                  f"file is approved at {review}")
    return lines, errors


def cmd_status(args) -> int:
    lines, errors = check(pathlib.Path(args.crate), allow_simulated=True)
    print("\n".join(lines))
    for e in errors:
        print(f"PROBLEM: {e}")
    return 0


def cmd_verify(args) -> int:
    lines, errors = check(pathlib.Path(args.crate), allow_simulated=args.allow_simulated)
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
    a.add_argument("--simulated", action="store_true")
    a.add_argument("--lock", action="store_true", help="then write the CLI lock file (open-pdd lock)")
    s = sub.add_parser("status")
    s.add_argument("crate")
    v = sub.add_parser("verify")
    v.add_argument("crate")
    v.add_argument("--allow-simulated", action="store_true")
    args = ap.parse_args()
    return {"approve": cmd_approve, "status": cmd_status, "verify": cmd_verify}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
