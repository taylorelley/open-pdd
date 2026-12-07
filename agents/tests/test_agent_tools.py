"""Tests for the agent-neutral open-pdd tools: guard hook, approvals, spec helper.

Run: python3 -m unittest discover -s agents/tests
"""

import json
import os
import pathlib
import subprocess
import sys
import tempfile
import textwrap
import unittest

AGENTS = pathlib.Path(__file__).resolve().parent.parent
GUARD = AGENTS / "hooks" / "pdd_guard.py"
APPROVE = AGENTS / "tools" / "pdd_approve.py"
SPEC = AGENTS / "tools" / "pdd_spec.py"

INTENT = textwrap.dedent("""\
    # Intent: demo

    **INT-01.** The request:
    > "double small numbers"

    ## 2. Requirements

    ### DEM-01
    Double the input if it is at most 100, otherwise reject it.

    ## 5. Sign-off

    | Item | Role | Name | Date |
    |---|---|---|---|
    | Intent and requirements (R1) | Requirement owner | _pending_ | |
    """)

SPEC_RS = textwrap.dedent("""\
    use vstd::prelude::*;

    verus! {

    /// [DEM-01] The answer: twice the input when it is at most 100.
    pub open spec fn spec_double(a: u16) -> Option<u16> {
        if a <= 100 { Some((2 * a) as u16) } else { None }
    }

    /// [DEM-01] Postcondition of `double`.
    pub open spec fn post_double(a: u16, r: Option<u16>) -> bool {
        r == spec_double(a)
    }

    // CONTRACT: fn double(a: u16) -> (r: Option<u16>) ensures post_double(a, r)

    /// [DEM-01] Example: 100 doubles to 200.
    proof fn example_dem01_limit()
        ensures spec_double(100) == Some(200u16),
    {
    }

    /// [DEM-01] Satisfiability of `double`.
    proof fn sat_double(a: u16)
        ensures exists|r: Option<u16>| post_double(a, r),
    {
        assert(post_double(a, spec_double(a)));
    }

    } // verus!
    """)

VERIFIED_RS = textwrap.dedent("""\
    use vstd::prelude::*;
    use crate::spec;

    verus! {

    // [DEM-01] Double small numbers.
    pub fn double(a: u16) -> (r: Option<u16>)
        ensures
            // [DEM-01] Exactly the spec.
            spec::post_double(a, r),
    {
        if a <= 100 { Some(a * 2) } else { None }
    }

    } // verus!
    """)


def run(cmd, cwd, stdin=None, env=None):
    e = {k: v for k, v in os.environ.items() if k not in ("CLAUDECODE", "OPENCODE", "AI_AGENT",
                                                          "OPENCODE_BIN_PATH", "CLAUDE_PROJECT_DIR")}
    e.update(env or {})
    return subprocess.run(cmd, cwd=cwd, input=stdin, capture_output=True, text=True, env=e)


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.tmp.name)
        run(["git", "init", "-q"], self.root)
        self.crate = self.root / "examples" / "demo"
        (self.crate / "src").mkdir(parents=True)
        (self.crate / "intent.md").write_text(INTENT)
        (self.crate / "src" / "spec.rs").write_text(SPEC_RS)
        (self.crate / "src" / "verified.rs").write_text(VERIFIED_RS)

    def tearDown(self):
        self.tmp.cleanup()

    def guard(self, tool, args):
        return run([sys.executable, str(GUARD)], self.root,
                   json.dumps({"tool": tool, "args": args, "cwd": str(self.root)}))

    def approve(self, review, approver="Reviewer", author="Author"):
        return run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", review,
                    "--approver", approver, "--author", author], self.root)


class GuardTests(Base):
    def test_ordinary_edit_allowed(self):
        self.assertEqual(self.guard("write", {"filePath": "examples/demo/src/verified.rs", "content": "x"}).returncode, 0)

    def test_approvals_file_refused(self):
        r = self.guard("write", {"filePath": str(self.crate / "approvals.json"), "content": "{}"})
        self.assertEqual(r.returncode, 2)
        self.assertIn("approvals.json", r.stderr)

    def test_locked_after_approval(self):
        self.assertEqual(self.guard("edit", {"filePath": "examples/demo/src/spec.rs", "oldString": "100",
                                             "newString": "101"}).returncode, 0)
        self.assertEqual(self.approve("R2").returncode, 0)
        r = self.guard("edit", {"filePath": "examples/demo/src/spec.rs", "oldString": "100", "newString": "101"})
        self.assertEqual(r.returncode, 2)
        self.assertIn("locked", r.stderr)

    def test_filling_signoff_refused_but_other_edits_allowed(self):
        fill = {"filePath": "examples/demo/intent.md", "oldString": "| _pending_ | |",
                "newString": "| A. Person | 2026-12-08 |"}
        self.assertEqual(self.guard("edit", fill).returncode, 2)
        other = {"filePath": "examples/demo/intent.md", "oldString": "Double the input",
                 "newString": "Twice the input"}
        self.assertEqual(self.guard("edit", other).returncode, 0)
        add_pending = {"filePath": "examples/demo/intent.md", "content": INTENT + "| Extra | Role | _pending_ | |\n"}
        self.assertEqual(self.guard("write", add_pending).returncode, 0)

    def test_shell_routes_refused(self):
        self.approve("R2")
        for cmd in ("echo x > examples/demo/src/spec.rs",
                    "sed -i s/100/101/ examples/demo/src/spec.rs",
                    "python3 agents/tools/pdd_approve.py approve examples/demo --review R1 --approver a --author b",
                    "git commit --no-verify -m x",
                    "cp /tmp/x examples/demo/approvals.json"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        for cmd in ("cat examples/demo/src/spec.rs", "cargo test -p demo",
                    "python3 agents/tools/pdd_approve.py status examples/demo"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 0, cmd)

    def test_claude_event_format(self):
        event = {"tool_name": "Write", "cwd": str(self.root),
                 "tool_input": {"file_path": str(self.crate / "approvals.json"), "content": "{}"}}
        r = run([sys.executable, str(GUARD), "--claude"], self.root, json.dumps(event))
        self.assertEqual(r.returncode, 2)

    def test_fails_closed_on_bad_input(self):
        r = run([sys.executable, str(GUARD)], self.root, "not json")
        self.assertEqual(r.returncode, 2)


class ApproveTests(Base):
    def test_refuses_inside_agent_session(self):
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1",
                 "--approver", "R", "--author", "A"], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 2)

    def test_refuses_self_approval(self):
        self.assertEqual(self.approve("R1", approver="Sam", author="sam").returncode, 2)

    def test_verify_detects_change(self):
        self.approve("R1")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        (self.crate / "intent.md").write_text(INTENT + "\nchanged\n")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("changed since", v.stdout)


class SpecTests(Base):
    def spec(self, cmd):
        return run([sys.executable, str(SPEC), cmd, "examples/demo"], self.root)

    def test_check_passes(self):
        r = self.spec("check")
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_check_flags_missing_example_and_comment(self):
        text = SPEC_RS.replace("/// [DEM-01] Example: 100 doubles to 200.\n", "")
        (self.crate / "src" / "spec.rs").write_text(text)
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("example_dem01_limit has no /// comment", r.stdout)

    def test_formal_view_has_no_comments(self):
        out = self.spec("formal").stdout
        self.assertNotIn("twice the input", out)
        self.assertIn("fn double(a: u16) -> (r: Option<u16>)", out)

    def test_binding_passes_and_catches_weakening(self):
        self.assertEqual(self.spec("binding").returncode, 0)
        weak = VERIFIED_RS.replace("spec::post_double(a, r),", "spec::post_double(a, r),\n            a < 50,")
        (self.crate / "src" / "verified.rs").write_text(weak)
        self.assertEqual(self.spec("binding").returncode, 1)
        pre = VERIFIED_RS.replace("    ensures", "    requires\n            a < 50,\n    ensures")
        (self.crate / "src" / "verified.rs").write_text(pre)
        self.assertEqual(self.spec("binding").returncode, 1)
        extra = VERIFIED_RS + "\nverus! {\npub fn extra() {}\n}\n"
        (self.crate / "src" / "verified.rs").write_text(extra)
        self.assertEqual(self.spec("binding").returncode, 1)


if __name__ == "__main__":
    unittest.main()
