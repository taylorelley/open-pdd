#!/usr/bin/env python3
"""Mutation check: show the specification catches planted bugs.

Usage: python3 scripts/mutants.py <crate-dir>

Reads <crate-dir>/mutants.json. For each mutant, copies the workspace to a
temporary directory, applies one textual change to the implementation (the
spec is left alone), and runs `cargo verus verify`. Every mutant must be
REJECTED by Verus. A mutant that still verifies means the spec is too weak to
notice that bug, and the check fails.

Also runs the unmutated code first and requires it to verify, so a broken
toolchain cannot make every mutant look "caught".
"""

import json
import re
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
IGNORE = shutil.ignore_patterns("target", ".verus", ".git")


def verify(workdir: pathlib.Path, package: str) -> tuple[bool, str]:
    proc = subprocess.run(
        ["cargo", "verus", "verify", "-p", package],
        cwd=workdir, capture_output=True, text=True,
    )
    return proc.returncode == 0, proc.stdout + proc.stderr


def main() -> int:
    crate = (ROOT / sys.argv[1]).resolve()
    spec = json.loads((crate / "mutants.json").read_text())
    rel_file = crate.relative_to(ROOT) / spec["file"]
    package = spec["verify_package"]

    with tempfile.TemporaryDirectory() as tmp:
        work = pathlib.Path(tmp) / "ws"
        shutil.copytree(ROOT, work, ignore=IGNORE)
        target = work / rel_file
        original = target.read_text()

        ok, out = verify(work, package)
        if not ok:
            print("Baseline does not verify; fix that first.\n" + out)
            return 1
        print("baseline: verifies")

        survivors = []
        invalid = []
        for m in spec["mutants"]:
            if original.count(m["from"]) != 1:
                print(f"{m['id']}: mutation text must occur exactly once in {spec['file']}")
                return 1
            target.write_text(original.replace(m["from"], m["to"]))
            ok, out = verify(work, package)
            # Count a mutant as caught only if Verus ran and reported a
            # verification error, not if the mutant merely broke the build.
            proof_failed = re.search(r"verification results:: \d+ verified, [1-9]\d* errors", out)
            if ok:
                status = "SURVIVED"
                survivors.append(m["id"])
            elif proof_failed:
                status = "caught"
            else:
                status = "INVALID (did not reach verification)"
                invalid.append(m["id"])
                print(out[-2000:])
            print(f"{m['id']} [{m['req']}] {m['what']}: {status}")
            target.write_text(original)

    total = len(spec["mutants"])
    print(f"\n{total - len(survivors) - len(invalid)}/{total} mutants caught by the specification.")
    if invalid:
        print("Invalid mutants (fix the mutant, not the spec): " + ", ".join(invalid))
        return 1
    if survivors:
        print("Surviving mutants (spec too weak to notice them): " + ", ".join(survivors))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
