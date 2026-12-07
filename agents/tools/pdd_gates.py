#!/usr/bin/env python3
"""Run the open-pdd gates for one crate and print what each one said.

Usage: pdd_gates.py <crate> [gate ...] [--all]

Gates, in order:
  spec       pdd_spec.py check          (spec.rs well formed, IDs, examples, satisfiability lemmas)
  approvals  pdd_approve.py verify      (locked files unchanged since approval)
  binding    pdd_spec.py binding        (verified.rs uses exactly the locked contracts)
  verify     cargo verus verify -p PKG  (needs Verus on PATH)
  evidence   scripts/check_evidence.py  (traceability and trusted register; needs receipt.md)
  tests      cargo test -p PKG
  mutants    scripts/mutants.py         (needs Verus; slow, so only with --all or by name)
  cli        the open-pdd CLI, if one is installed (see docs/cli.md)

With no gate names, runs every gate that applies to the crate's current stage
and says which it skipped and why. Exit status is 1 if any gate that ran
failed. Agent commands call this one script, so that when the open-pdd CLI
lands only this file has to change.
"""

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ORDER = ["spec", "approvals", "binding", "verify", "evidence", "tests", "mutants", "cli"]


def repo_root() -> pathlib.Path:
    try:
        out = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True)
        return pathlib.Path(out.stdout.strip())
    except (subprocess.CalledProcessError, FileNotFoundError):
        return pathlib.Path.cwd()


def open_pdd_root(root: pathlib.Path) -> pathlib.Path | None:
    """Where open-pdd's own scripts are: this repository, or the path in pdd-agent.json."""
    if (root / "scripts" / "check_evidence.py").exists():
        return root
    cfg = root / "pdd-agent.json"
    if cfg.exists():
        p = json.loads(cfg.read_text()).get("open_pdd_root")
        if p and (pathlib.Path(p) / "scripts" / "check_evidence.py").exists():
            return pathlib.Path(p)
    return None


def package_name(crate: pathlib.Path) -> str:
    m = re.search(r'^name\s*=\s*"([^"]+)"', (crate / "Cargo.toml").read_text(), re.M)
    return m.group(1) if m else crate.name


def have_verus() -> bool:
    return shutil.which("verus") is not None or shutil.which("cargo-verus") is not None


def run(cmd: list[str], cwd: pathlib.Path) -> tuple[int, str]:
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return proc.returncode, (proc.stdout + proc.stderr).strip()


def main() -> int:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    if not args:
        print(__doc__)
        return 2
    root = repo_root()
    crate = pathlib.Path(args[0]).resolve()
    rel = os.path.relpath(crate, root)
    wanted = args[1:] or ORDER
    explicit = bool(args[1:]) or "--all" in flags
    opdd = open_pdd_root(root)
    py = sys.executable
    results = []

    def skip(gate, why):
        results.append((gate, "skipped", why))

    for gate in wanted:
        if gate not in ORDER:
            print(f"unknown gate {gate}; choose from {', '.join(ORDER)}")
            return 2
        if gate == "spec":
            if not (crate / "src" / "spec.rs").exists():
                skip(gate, "no src/spec.rs yet")
                continue
            code, out = run([py, str(HERE / "pdd_spec.py"), "check", rel], root)
        elif gate == "approvals":
            code, out = run([py, str(HERE / "pdd_approve.py"), "verify", rel], root)
        elif gate == "binding":
            if not (crate / "src" / "verified.rs").exists():
                skip(gate, "no src/verified.rs yet")
                continue
            code, out = run([py, str(HERE / "pdd_spec.py"), "binding", rel], root)
        elif gate == "verify":
            if not have_verus():
                skip(gate, "Verus is not installed here; CI on the branch is the record")
                continue
            if not (crate / "src" / "lib.rs").exists():
                skip(gate, "no src/lib.rs yet")
                continue
            code, out = run(["cargo", "verus", "verify", "-p", package_name(crate)], root)
        elif gate == "evidence":
            if opdd is None:
                skip(gate, "open-pdd scripts not found (set open_pdd_root in pdd-agent.json)")
                continue
            missing = [f for f in ("intent.md", "trusted.md", "receipt.md") if not (crate / f).exists()]
            if missing:
                skip(gate, f"not at this stage yet: missing {', '.join(missing)}")
                continue
            code, out = run([py, str(opdd / "scripts" / "check_evidence.py"), rel], root)
        elif gate == "tests":
            if not (crate / "src" / "lib.rs").exists():
                skip(gate, "no src/lib.rs yet")
                continue
            code, out = run(["cargo", "test", "-p", package_name(crate)], root)
        elif gate == "mutants":
            if not explicit:
                skip(gate, "slow; run with --all or name it")
                continue
            if not (crate / "mutants.json").exists():
                skip(gate, "no mutants.json yet")
                continue
            if not have_verus():
                skip(gate, "Verus is not installed here; CI on the branch is the record")
                continue
            if opdd is None or opdd != root:
                skip(gate, "mutants.py currently runs only inside the open-pdd repository")
                continue
            code, out = run([py, str(opdd / "scripts" / "mutants.py"), rel], root)
        elif gate == "cli":
            if shutil.which("pdd") is None:
                skip(gate, "open-pdd CLI not installed (docs/cli.md)")
                continue
            code, out = run(["pdd", "check", rel], root)
        print(f"===== {gate} =====\n{out}\n")
        results.append((gate, "passed" if code == 0 else "FAILED", f"exit {code}"))

    print("===== summary =====")
    for gate, state, why in results:
        print(f"{gate:10} {state:8} {why}")
    return 1 if any(state == "FAILED" for _, state, _ in results) else 0


if __name__ == "__main__":
    sys.exit(main())
