#!/usr/bin/env python3
"""Run the open-pdd gates for one crate and print what each one said.

Usage: pdd_gates.py <crate> [gate ...] [--all] [--verbose] [--json]

Gates, in order:
  spec          pdd_spec.py check             spec well formed before R2: English and IDs,
                                              contract clauses call spec fns, examples,
                                              satisfiability lemmas
  approvals     pdd_approve.py verify         review records: files unchanged since R1/R2/R3
  spec-lock     open-pdd check --gate ...     the CLI gates (docs/cli.md)
  trace
  escape-hatch
  contract
  evidence      cited external evidence records exist, hashes match
  verify        (needs Verus)
  test
  coverage      (needs cargo-llvm-cov or clang; only with --all or by name)
  mutate        (needs Verus; slow, so only with --all or by name)
  mutate-tested (mutation testing of tested code; slow, so only with --all or by name)

With no gate names, runs every gate that applies to the crate's current stage
and says which it skipped and why. Exit status is 1 if any gate that ran
failed. Agent commands call this one script, so the commands stay the same
when the CLI's interface grows.

The CLI is found as `open-pdd` on PATH, then target/release or target/debug
in the workspace, then built with `cargo build -q -p open-pdd` if this is the
open-pdd repository. Set OPEN_PDD to override.

Prints one line per gate, then what each gate that failed or warned found.
Name a gate, or give --verbose, for everything it printed.

With --json, prints one JSON object instead of text: {"crate", "status"
("pass": every gate passed; "incomplete": none failed but some did not
run; "fail"), "gates": [{"gate", "status" ("passed", "FAILED" or
"skipped"), "why", "summary", "findings", "output"}]}, where summary and
findings come from the CLI's own JSON report (docs/cli.md section 5) and
output is what the tool printed. The panels (pdd_panel.py) use it.
"""

import json

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
OURS = ["spec", "approvals"]
CLI = ["spec-lock", "trace", "escape-hatch", "contract", "evidence", "design", "verify", "test", "coverage",
       "mutate", "mutate-tested"]
ORDER = OURS + CLI
ALLOW_SIMULATED = "--allow-simulated"


def repo_root() -> pathlib.Path:
    try:
        out = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True)
        return pathlib.Path(out.stdout.strip())
    except (subprocess.CalledProcessError, FileNotFoundError):
        return pathlib.Path.cwd()


def find_cli(root: pathlib.Path) -> list[str] | None:
    if os.environ.get("OPEN_PDD"):
        return [os.environ["OPEN_PDD"]]
    if shutil.which("open-pdd"):
        return ["open-pdd"]
    for build in ("release", "debug"):
        p = root / "target" / build / "open-pdd"
        if p.exists():
            return [str(p)]
    if (root / "crates" / "open-pdd" / "Cargo.toml").exists():
        if subprocess.run(["cargo", "build", "-q", "-p", "open-pdd"], cwd=root).returncode == 0:
            return [str(root / "target" / "debug" / "open-pdd")]
    return None


def direct_command(crate: pathlib.Path, gate: str) -> tuple[list[str], pathlib.Path]:
    """The `verify`, `test` or `mutate` command and its working directory, as the CLI would use them.

    Reads `[verify] command`, `[test] command`, `[mutate] command` and
    `[project] workspace` from open-pdd.toml (docs/cli.md section 3), keeping
    the CLI's defaults when they are absent (`mutate` falls back to the verify
    command, as in crates/open-pdd/src/config.rs), without needing the
    register or core files to exist yet.
    """
    cfg = tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    project = cfg.get("project", {})
    pkg = project.get("package") or package_name(crate)
    verify = cfg.get("verify", {}).get("command") or ["cargo", "verus", "verify", "-p", pkg]
    if gate == "test":
        cmd = cfg.get("test", {}).get("command") or ["cargo", "test", "-p", pkg]
    elif gate == "mutate":
        cmd = cfg.get("mutate", {}).get("command") or verify
    else:
        cmd = verify
    # Like the CLI (crates/open-pdd/src/config.rs), `workspace` is relative to
    # the crate directory and defaults to "." (the crate itself).
    cwd = (crate / project.get("workspace", ".")).resolve()
    return [str(c) for c in cmd], cwd


def package_name(crate: pathlib.Path) -> str:
    m = re.search(r'^name\s*=\s*"([^"]+)"', (crate / "Cargo.toml").read_text(), re.M)
    return m.group(1) if m else crate.name


def use_installed_tools(crate: pathlib.Path) -> None:
    """Put a Verus and a Quint that `open-pdd setup` installed at the end of PATH, as the CLI does."""
    for d in [crate, *crate.parents]:
        quint = d / ".quint" / "node_modules" / ".bin"
        if (quint / "quint").exists():
            if str(quint) not in os.environ.get("PATH", "").split(os.pathsep):
                os.environ["PATH"] = os.pathsep.join([os.environ.get("PATH", ""), str(quint)])
            break
    for d in [crate, *crate.parents]:
        homes = sorted(p.parent for p in d.glob(".verus/*/verus"))
        if homes:
            path = os.environ.get("PATH", "").split(os.pathsep)
            if str(homes[0]) not in path:
                os.environ["PATH"] = os.pathsep.join([*path, str(homes[0])])
            return


def have_verus() -> bool:
    return shutil.which("verus") is not None or shutil.which("cargo-verus") is not None


def verifier_available(crate: pathlib.Path, gate: str = "verify") -> bool:
    """Whether the crate's `[verify] command` (or, for `mutate`, its `[mutate] command`) can be started here.

    The default (`cargo verus ...`) needs `verus` or `cargo-verus` on PATH. A
    configured command (an absolute path or a wrapper script) is attempted by
    the CLI as written, so only check that its program exists.
    """
    try:
        cmd, cwd = direct_command(crate, gate)
    except (OSError, ValueError):
        return have_verus()
    if not cmd or cmd[:2] == ["cargo", "verus"] or cmd[0] in ("verus", "cargo-verus"):
        return have_verus()
    if "/" in cmd[0] or os.sep in cmd[0]:
        return (cwd / cmd[0]).exists()  # an absolute path ignores cwd
    return shutil.which(cmd[0]) is not None


def has_design(crate: pathlib.Path) -> bool:
    """Whether open-pdd.toml has a `[design]`: a protocol between components, checked with Quint."""
    try:
        return "design" in tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return False


def stage_files(crate: pathlib.Path) -> dict[str, bool]:
    """Which of the crate's stage files exist, keyed by their default names.

    Paths come from open-pdd.toml where it sets them (`[requirements] file`,
    `[sources] spec` and `core`, `[register] file`, `[lock] file`, `[mutate]
    file`), so a crate with, say, `core = ["src/core.rs"]` is not taken for an
    early-stage one. Before open-pdd.toml exists the defaults are used.
    """
    cfg = {}
    try:
        cfg = tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        pass
    src = cfg.get("sources", {})

    def any_exists(paths: list[str]) -> bool:
        return any((crate / p).exists() for p in paths)

    def all_exist(paths: list[str]) -> bool:
        return bool(paths) and all((crate / p).exists() for p in paths)

    return {
        "intent.md": any_exists([cfg.get("requirements", {}).get("file") or "intent.md"]),
        "open-pdd.toml": (crate / "open-pdd.toml").exists(),
        "src/spec.rs": all_exist(src.get("spec") or ["src/spec.rs"]),
        "src/verified.rs": any_exists(src.get("core") or ["src/verified.rs"]),
        "trusted.md": any_exists([cfg.get("register", {}).get("file") or "trusted.md"]),
        "pdd.lock": any_exists([cfg.get("lock", {}).get("file") or "pdd.lock"]),
        "mutants.json": any_exists([cfg.get("mutate", {}).get("file") or "mutants.json"]),
        "approvals.json": (crate / "approvals.json").exists(),
    }


def run(cmd: list[str], cwd: pathlib.Path) -> tuple[int, str]:
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return proc.returncode, (proc.stdout + proc.stderr).strip()


def cli_report(out: str) -> dict | None:
    """The CLI's JSON report (docs/cli.md section 5) from what `check --json` printed, if it is one."""
    start = out.find("{")
    if start < 0:
        return None
    try:
        report = json.loads(out[start:])
    except ValueError:
        return None
    return report if isinstance(report, dict) and "gates" in report else None


def output_file(crate: pathlib.Path, gate: str) -> pathlib.Path:
    """Where the CLI keeps the raw tool output of verify and test."""
    try:
        cfg = tomllib.loads((crate / "open-pdd.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        cfg = {}
    return crate / cfg.get("results", {}).get("dir", "pdd/results") / f"{gate}-output.txt"


def output_mark(crate: pathlib.Path, gate: str) -> tuple | None:
    """Identifies one write of the output file (None when there is none)."""
    try:
        st = output_file(crate, gate).stat()
    except OSError:
        return None
    return (st.st_mtime_ns, st.st_size, st.st_ino)


def gate_output(crate: pathlib.Path, gate: str, before: tuple | None = None) -> str:
    """The raw tool output of verify or test, only if this run wrote it: a file whose
    mark is the one taken before the run is from an earlier run (the gate did not start)."""
    mark = output_mark(crate, gate)
    if mark is None or mark == before:
        return ""
    try:
        return output_file(crate, gate).read_text(encoding="utf-8", errors="replace")[-20000:]
    except OSError:
        return ""


def overall(states) -> str:
    """One word for a set of gate states. A gate that did not run is never a pass."""
    states = list(states)
    if "FAILED" in states:
        return "fail"
    return "pass" if states and all(s == "passed" for s in states) else "incomplete"


def skip_why(out: str) -> str | None:
    """Why the CLI itself skipped a gate (`SKIP  coverage  not configured`), or None."""
    # The first result line is the gate's own; anything later could be quoted output.
    m = re.search(r"^\s+(PASS|FAIL|WAIT|SKIP)\s+\S+\s+(.*)$", out, re.M)
    return m.group(2) if m and m.group(1) == "SKIP" else None


def findings(out: str, state: str) -> str:
    """What to show of a gate's output: everything it found if it failed, and
    its warnings and notes if it passed."""
    lines = [l for l in out.splitlines()
             if l.strip() and not re.match(r"open-pdd check: |Result: |`open-pdd explain ", l)]
    if state != "FAILED":
        lines = [l for l in lines if re.match(r"\s*(warning|note):", l)]
    return "\n".join("  " + l.strip() for l in lines)


def main() -> int:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    if not args:
        print(__doc__)
        return 2
    root = repo_root()
    crate = pathlib.Path(args[0]).resolve()
    rel = os.path.relpath(crate, root)
    use_installed_tools(crate)
    wanted = args[1:] or ORDER
    explicit = bool(args[1:]) or "--all" in flags
    py = sys.executable
    as_json = "--json" in flags
    verbose = "--verbose" in flags or bool(args[1:])
    outputs: dict[str, str] = {}
    marks: dict[str, tuple | None] = {}  # the verify/test output file as it was before each run
    results = []
    details: dict[str, dict] = {}
    cli = None

    def skip(gate, why):
        results.append((gate, "skipped", why))

    def show(gate: str, title: str, out: str) -> None:
        """Print a gate's output, or keep it for the JSON report."""
        if as_json:
            report = cli_report(out) if gate in CLI else None
            g = next(iter((report or {}).get("gates", [])), {})
            details[gate] = {"summary": g.get("summary", ""), "findings": g.get("findings", []),
                             "output": out if report is None else ""}
            if g.get("status") == "skipped":
                details[gate]["skipped"] = True
            if report is not None and gate in ("verify", "test"):
                details[gate]["output"] = gate_output(crate, gate, marks.get(gate))
        elif verbose:
            print(f"===== {title} =====\n{out}\n")
        else:
            outputs[gate] = out

    have = stage_files(crate)

    for gate in wanted:
        if gate not in ORDER:
            print(f"unknown gate {gate}; choose from {', '.join(ORDER)}")
            return 2
        if gate == "spec":
            if not (have["src/spec.rs"] and have["open-pdd.toml"]):
                skip(gate, "no src/spec.rs or open-pdd.toml yet")
                continue
            cmd = [py, str(HERE / "pdd_spec.py"), "check", rel]
        elif gate == "approvals":
            if not have["approvals.json"] and not have["src/spec.rs"]:
                skip(gate, "no approvals needed yet (stage 1)")
                continue
            cmd = [py, str(HERE / "pdd_approve.py"), "verify", rel]
            if ALLOW_SIMULATED in flags:
                cmd.append(ALLOW_SIMULATED)
        else:
            if not have["open-pdd.toml"]:
                skip(gate, "no open-pdd.toml yet (written at stage 2)")
                continue
            if gate == "spec-lock" and not have["pdd.lock"]:
                skip(gate, "no pdd.lock yet (the approver runs `open-pdd lock` after R3)")
                continue
            if gate in ("trace", "escape-hatch", "evidence") and not (have["trusted.md"] and have["src/verified.rs"]):
                skip(gate, "needs trusted.md (stage 3) and src/verified.rs (stage 4)")
                continue
            if gate == "design":
                if not has_design(crate):
                    skip(gate, "not configured: only a protocol between components needs it")
                    continue
                if not have["trusted.md"]:
                    skip(gate, "no trusted.md yet (`open-pdd init` writes a stub)")
                    continue
                if shutil.which("quint") is None:
                    skip(gate, "Quint is not installed here (`open-pdd setup --design`); pending until CI, or a "
                               "machine that has it, runs this crate and commit")
                    continue
            if gate in ("contract", "mutate") and not have["src/verified.rs"]:
                skip(gate, "no src/verified.rs yet (stage 4)")
                continue
            if gate in ("verify", "test") and not have["src/spec.rs"]:
                skip(gate, "no src/spec.rs yet (stage 2)")
                continue
            if gate in ("verify", "mutate") and not verifier_available(crate, gate):
                skip(gate, "the prover is not installed here (`open-pdd doctor`); pending until CI, or a machine "
                           "that has it, runs this crate and commit")
                continue
            if gate in ("mutate", "coverage", "mutate-tested") and not explicit:
                skip(gate, "slow; run with --all or name it")
                continue
            if gate in ("coverage", "mutate-tested") and not (have["trusted.md"] and have["src/verified.rs"]):
                skip(gate, "needs the code under test (stage 4)")
                continue
            if gate == "mutate" and not have["mutants.json"]:
                skip(gate, "no mutants.json yet (stage 6)")
                continue
            if gate in ("verify", "test") and not (have["trusted.md"] and have["src/verified.rs"]):
                # The CLI loads the whole project (register and core included)
                # before any gate, so before stage 4 run the tool directly.
                cmd, cwd = direct_command(crate, gate)
                code, out = run(cmd, cwd)
                if gate == "verify" and code == 0 and not re.search(r"\b0 errors\b", out):
                    code = 1
                show(gate, f"{gate} (direct, before stage 4)", out)
                results.append((gate, "passed" if code == 0 else "FAILED", f"exit {code}"))
                continue
            if cli is None:
                cli = find_cli(root)
            if cli is None:
                skip(gate, "open-pdd CLI not found (docs/cli.md section 1)")
                continue
            cmd = cli + ["--config", rel, "check", "--gate", gate] + (["--json"] if as_json else [])
            if gate in ("verify", "test"):
                marks[gate] = output_mark(crate, gate)
        code, out = run(cmd, root)
        show(gate, gate, out)
        # Run alone, a gate that is not configured exits 1: nothing was checked.
        # The CLI says SKIP, which is neither a pass nor a failure.
        if details.get(gate, {}).pop("skipped", False) or gate in CLI and skip_why(out):
            results.append((gate, "skipped", skip_why(out) or details.get(gate, {}).get("summary") or "not configured"))
            continue
        results.append((gate, "passed" if code == 0 else "FAILED", f"exit {code}"))

    status = overall(state for _, state, _ in results)
    failed = status == "fail"
    if as_json:
        print(json.dumps({"crate": rel, "status": status,
                          "gates": [{"gate": g, "status": st, "why": why, **details.get(g, {})}
                                    for g, st, why in results]}, indent=2))
        return 1 if failed else 0
    print("===== summary =====" if verbose else f"Gates for {rel}:")
    for gate, state, why in results:
        print(f"{gate:13} {state:8} {why}".rstrip())
    for gate, state, _ in results:
        found = findings(outputs.get(gate, ""), state)
        if found:
            print(f"\n{gate} {state}:\n{found}")
    print()
    skipped = [g for g, state, _ in results if state == "skipped"]
    print({"pass": "ALL PASSED", "fail": "FAILED",
           "incomplete": f"INCOMPLETE: no gate failed, but these did not run: {', '.join(skipped)}"}[status])
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
