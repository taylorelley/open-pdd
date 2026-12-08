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
TEMPLATES = AGENTS / "workflow" / "templates"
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
    pub open spec fn double_post(a: u16, r: Option<u16>) -> bool {
        r == spec_double(a)
    }

    /// [DEM-01] Example: 100 doubles to 200.
    proof fn example_dem01_limit()
        ensures spec_double(100) == Some(200u16),
    {
    }

    /// [DEM-01] Satisfiability of `double`.
    proof fn sat_double(a: u16)
        ensures exists|r: Option<u16>| double_post(a, r),
    {
        assert(double_post(a, spec_double(a)));
    }

    } // verus!
    """)

CONFIG = textwrap.dedent("""\
    [project]
    name = "demo"
    package = "demo"

    [[contract]]
    fn = "double"
    req = "DEM-01"
    ensures = ["double_post(a, r)"]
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
        (self.crate / "open-pdd.toml").write_text(CONFIG)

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

    def test_creating_signoff_files_from_templates_allowed(self):
        # The table header above |---| is not a filled sign-off, so a fresh file with every sign-off
        # pending is allowed; a filled data row in the new file is still refused.
        for name, rel in (("intent.md", "examples/new/intent.md"),
                          ("change-request.md", "examples/demo/change-requests/CR-001.md")):
            text = (TEMPLATES / name).read_text()
            r = self.guard("write", {"filePath": rel, "content": text})
            self.assertEqual(r.returncode, 0, f"{name}: {r.stderr}")
        filled = (TEMPLATES / "intent.md").read_text().replace(
            "| Requirement owner | _pending_ | |", "| Requirement owner | A. Person | 2026-12-08 |")
        self.assertEqual(self.guard("write", {"filePath": "examples/new/intent.md", "content": filled}).returncode, 2)
        decided = (TEMPLATES / "change-request.md").read_text().replace("| | | | |", "| Accepted | A. Person | 2026-12-08 | |")
        r = self.guard("write", {"filePath": "examples/demo/change-requests/CR-001.md", "content": decided})
        self.assertEqual(r.returncode, 2)

    def test_cli_lock_file_protects_listed_files(self):
        (self.crate / "pdd.lock").write_text("# header\nabc123  src/spec.rs\n")
        r = self.guard("write", {"filePath": "examples/demo/src/spec.rs", "content": "x"})
        self.assertEqual(r.returncode, 2)
        self.assertEqual(self.guard("write", {"filePath": "examples/demo/pdd.lock", "content": "x"}).returncode, 2)
        r = self.guard("bash", {"command": "cargo run -q -p open-pdd -- --config examples/demo lock"})
        self.assertEqual(r.returncode, 2)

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
    def test_simulated_approval_is_marked_and_not_evidence(self):
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1", "--simulated",
                 "--approver", "Stand-in reviewer", "--author", "Driver"], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(json.loads((self.crate / "approvals.json").read_text())["approvals"][0]["simulated"])
        st = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertIn("SIMULATED", st.stdout)
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo", "--allow-simulated"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

    def test_refuses_inside_agent_session(self):
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1",
                 "--approver", "R", "--author", "A"], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 2)

    def test_refuses_self_approval(self):
        self.assertEqual(self.approve("R1", approver="Sam", author="sam").returncode, 2)

    def test_verify_fails_when_a_required_review_is_missing(self):
        # spec.rs exists, so R1 is required; verified.rs is absent, so R2 and R3 are not yet.
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("no R1 approval recorded", v.stdout)
        self.approve("R1")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        (self.crate / "src" / "verified.rs").write_text("// code\n")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("no R2 approval recorded", v.stdout)
        self.assertIn("no R3 approval recorded", v.stdout)

    def test_review_identity_is_checked(self):
        # One R1 record cannot stand in for R2 by listing the spec files.
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1", "--approver", "R",
                 "--author", "A", "--file", "intent.md", "--file", "src/spec.rs"], self.root)
        self.assertEqual(r.returncode, 2)
        self.assertIn("cannot be approved at R1", r.stderr)
        self.approve("R1")
        data = json.loads((self.crate / "approvals.json").read_text())
        data["approvals"][0]["files"]["src/spec.rs"] = data["approvals"][0]["files"]["intent.md"]
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("src/spec.rs: latest approval is a R1 record", v.stdout)
        self.approve("R2")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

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
        self.assertIn("ensures double_post(a, r)", out)

    def test_contract_must_call_a_spec_fn(self):
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace("double_post(a, r)", "a < 50"))
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("must be one call to a spec fn", r.stdout)

    def test_contract_needs_satisfiability_lemma(self):
        (self.crate / "src" / "spec.rs").write_text(SPEC_RS.replace("sat_double", "sat_other"))
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("sat_double", r.stdout)

    def test_precondition_needs_a_witness_lemma(self):
        cfg = CONFIG.replace('ensures = ', 'requires = ["double_pre(a)"]\nensures = ')
        (self.crate / "open-pdd.toml").write_text(cfg)
        pre = ("/// [DEM-01] Precondition of `double`.\n"
               "pub open spec fn double_pre(a: u16) -> bool { a <= 100 }\n\n")
        text = SPEC_RS.replace("/// [DEM-01] Postcondition", pre + "/// [DEM-01] Postcondition")
        (self.crate / "src" / "spec.rs").write_text(text)
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("sat_double_pre", r.stdout)
        lemma = ("/// [DEM-01] Some input meets the precondition of `double`.\n"
                 "proof fn sat_double_pre() ensures exists|a: u16| double_pre(a) { assert(double_pre(0)); }\n\n")
        (self.crate / "src" / "spec.rs").write_text(text.replace("} // verus!", lemma + "} // verus!"))
        r = self.spec("check")
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_block_commented_items_are_not_in_the_spec(self):
        text = SPEC_RS.replace("/// [DEM-01] Example: 100", "/*\n/// [DEM-01] Example: 100")
        text = text.replace("/// [DEM-01] Satisfiability", "*/\n/// [DEM-01] Satisfiability")
        (self.crate / "src" / "spec.rs").write_text(text)
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("DEM-01: formalised in spec.rs but has no example_", r.stdout)
        self.assertNotIn("example_dem01_limit", self.spec("formal").stdout)

    def test_line_comments_holding_block_markers_keep_the_code_between(self):
        text = SPEC_RS.replace("/// [DEM-01] Postcondition of `double`.",
                               "// note: /* is not a comment opener here\n/// [DEM-01] Postcondition of `double`.")
        text = text.replace("/// [DEM-01] Example: 100", "// nor is */ here\n/// [DEM-01] Example: 100")
        (self.crate / "src" / "spec.rs").write_text(text)
        out = self.spec("formal").stdout
        self.assertIn("pub open spec fn double_post", out)
        self.assertNotIn("not a comment opener", out)
        self.assertEqual(self.spec("check").returncode, 0)


if __name__ == "__main__":
    unittest.main()
