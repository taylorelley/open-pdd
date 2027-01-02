#!/usr/bin/env python3
"""Choose which jobs of verify.yml a change needs.

Prints one `name=value` line per output for $GITHUB_OUTPUT. Reads the event
from GitHub's variables; to try it by hand, give changed paths as arguments:

    python3 .github/ci_jobs.py examples/sector-handover/src/verified.rs

A file no rule knows runs every job except control-grant, so a forgotten rule
costs time and not a missed check. control-grant takes half an hour, so only
its own files and the Quint pin start it; a manual run (workflow_dispatch)
runs every job.
"""
import json
import os
import re
import subprocess
import sys

GATES = ["c-ring-buffer", "flight-plan-validator", "ring-buffer-kani", "sector-handover", "transition-level"]
VERUS = ["flight-plan-validator", "sector-handover"]

ALL_GATES = {f"gates:{e}" for e in GATES}
VERUS_JOBS = {f"verify:{e}" for e in VERUS} | {"transition-level"}
# Every job that builds the open-pdd CLI, and the agent tests.
SHARED = ALL_GATES | VERUS_JOBS | {"kani", "c-gates", "agents"}


def example(name):
    """The jobs for one example. `agents` is there because its tests read them."""
    own = {"ring-buffer-kani": "kani", "c-ring-buffer": "c-gates", "transition-level": "transition-level"}
    return {f"gates:{name}", own.get(name, f"verify:{name}"), "agents"}


# The first pattern that matches a path decides. The CLI has agents/, scripts/
# and toolchain/ compiled in, so a change there needs its tests (in `gates`).
# Each toolchain pin is also a locked file of the examples that use it.
RULES = [
    (r"examples/control-grant/.*Cargo\.toml", SHARED | {"control-grant"}),
    (r"examples/control-grant/", {"control-grant", "agents"}),
    # A workspace member's manifest is read by every cargo command.
    (r"examples/[^/]+/Cargo\.toml", SHARED),
    *((rf"examples/{re.escape(e)}/", example(e)) for e in GATES),
    (r"toolchain/verus\.env|scripts/setup-verus\.sh", ALL_GATES | VERUS_JOBS | {"agents"}),
    (r"toolchain/kani\.env|scripts/setup-kani\.sh", ALL_GATES | {"kani", "agents"}),
    # The CLI has these in it. Only control-grant uses them, and it is slow.
    (r"toolchain/quint(\.env|/)|scripts/setup-quint\.sh", ALL_GATES | {"agents", "control-grant"}),
    (r"toolchain/c-tools\.env|scripts/setup-c-tools\.sh", ALL_GATES | {"c-gates", "agents"}),
    (r"toolchain/test-tools\.env", ALL_GATES | {"kani", "c-gates", "agents"}),
    (r"agents/tests/", {"agents"}),
    (r"agents/tools/", ALL_GATES | {"transition-level", "agents"}),
    (r"agents/|scripts/pdd_agents\.py", ALL_GATES | {"agents"}),
    (r"\.claude/|\.opencode/|opencode\.json|AGENTS\.md|CLAUDE\.md", {"agents"}),
    # An open-pdd test reads this folder.
    (r"docs/qualification/", ALL_GATES),
    (r"docs/|(README|CHANGELOG|CONTRIBUTING|CODE_OF_CONDUCT|SECURITY)\.md$|LICENSE$", set()),
    (r"\.github/(ISSUE_TEMPLATE/|pull_request_template\.md|workflows/release\.yml)", set()),
]


def jobs_for(paths):
    jobs = set()
    for path in paths:
        jobs |= next((j for pattern, j in RULES if re.match(pattern, path)), SHARED)
    return jobs


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def base_commit(env):
    """The commit to compare with: for a pull request all of it, for a push what was pushed."""
    if env["GITHUB_EVENT_NAME"] == "pull_request":
        return "HEAD^1"  # HEAD is the merge commit; its first parent is the base branch
    before = env.get("BEFORE", "")
    if before.strip("0") and subprocess.run(
            ["git", "merge-base", "--is-ancestor", before, "HEAD"], capture_output=True).returncode == 0:
        return before
    # A new or force-pushed branch.
    return git("merge-base", f"origin/{env['DEFAULT_BRANCH']}", "HEAD").strip()


def select(env):
    if env["GITHUB_EVENT_NAME"] == "workflow_dispatch":
        return SHARED | {"control-grant"}
    if env.get("GITHUB_REF_TYPE") == "tag":
        return SHARED
    # --no-renames lists a moved file under both its old and its new path.
    return jobs_for(p for p in git("diff", "--name-only", "--no-renames", "-z", base_commit(env), "HEAD").split("\0") if p)


def outputs(jobs):
    yield "gates", json.dumps([e for e in GATES if f"gates:{e}" in jobs])
    yield "verify", json.dumps([e for e in VERUS if f"verify:{e}" in jobs])
    for job in ("kani", "c-gates", "transition-level", "control-grant", "agents"):
        yield job, json.dumps(job in jobs)


if __name__ == "__main__":
    for name, value in outputs(jobs_for(sys.argv[1:]) if sys.argv[1:] else select(os.environ)):
        print(f"{name}={value}")
