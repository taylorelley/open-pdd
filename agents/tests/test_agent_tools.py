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
TEMPLATES = AGENTS / "workflow" / "templates"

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

    def test_creating_files_from_templates_allowed(self):
        # The templates' sign-off tables have header rows; those are not filled sign-offs.
        for name, rel in (("intent.md", "examples/new/intent.md"),
                          ("change-request.md", "examples/demo/change-requests/CR-001.md")):
            r = self.guard("write", {"filePath": rel, "content": (TEMPLATES / name).read_text()})
            self.assertEqual(r.returncode, 0, f"{name}: {r.stderr}")

    def test_shell_edge_routes_refused(self):
        self.approve("R2")
        for cmd in ("printf x >examples/demo/src/spec.rs",
                    "echo x >>examples/demo/src/spec.rs",
                    "rm -rf examples/demo",
                    "rm -rf examples",
                    "git restore .",
                    "sed -i s/_pending_/Reviewer/ examples/demo/intent.md"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        (self.root / "examples" / "other").mkdir()
        for cmd in ("rm -rf examples/other", "cargo test -p demo 2>&1 | tee /tmp/out.txt",
                    "echo x >examples/demo/src/verified.rs"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 0, cmd)

    def test_bash_workdir_is_where_relative_paths_resolve(self):
        self.approve("R2")
        cmd = {"command": "printf x > src/spec.rs", "workdir": "examples/demo"}
        r = self.guard("bash", cmd)
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("examples/demo/src/spec.rs", r.stderr)
        cmd["workdir"] = str(self.crate)  # absolute workdir
        self.assertEqual(self.guard("bash", cmd).returncode, 2)
        ok = {"command": "printf x > src/verified.rs", "workdir": "examples/demo"}
        self.assertEqual(self.guard("bash", ok).returncode, 0)
        self.assertEqual(self.guard("bash", {"command": "printf x > src/spec.rs"}).returncode, 0)  # root src/
        outside = {"command": "printf x > y", "workdir": "../.."}
        r = self.guard("bash", outside)
        self.assertEqual(r.returncode, 2)
        self.assertIn("outside the project", r.stderr)

    def test_rsync_into_locked_directory_refused(self):
        self.approve("R2")
        r = self.guard("bash", {"command": "rsync -a --delete /tmp/empty/ examples/demo/"})
        self.assertEqual(r.returncode, 2, r.stderr)
        (self.root / "examples" / "other").mkdir()
        r = self.guard("bash", {"command": "rsync -a /tmp/empty/ examples/other/"})
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_malformed_approval_record_refuses_edits(self):
        self.approve("R1")
        (self.crate / "approvals.json").write_text("{not json")
        r = self.guard("edit", {"filePath": "examples/demo/intent.md", "oldString": "Double the input",
                                "newString": "Twice the input"})
        self.assertEqual(r.returncode, 2)
        self.assertIn("approvals.json", r.stderr)

    def test_filling_one_signoff_field_refused(self):
        date_only = {"filePath": "examples/demo/intent.md", "oldString": "| _pending_ | |",
                     "newString": "| _pending_ | 2026-12-10 |"}
        self.assertEqual(self.guard("edit", date_only).returncode, 2)
        text = INTENT.replace("| _pending_ | |", "| _pending_ | 2026-12-10 |")
        (self.crate / "intent.md").write_text(text)
        change = {"filePath": "examples/demo/intent.md", "oldString": "2026-12-10", "newString": "2026-12-11"}
        self.assertEqual(self.guard("edit", change).returncode, 2)
        add_pending = {"filePath": "examples/demo/intent.md", "content": text + "| Extra | Role | _pending_ | |\n"}
        self.assertEqual(self.guard("write", add_pending).returncode, 0)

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

    def test_files_must_be_approved_at_their_own_review(self):
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1", "--file", "intent.md",
                 "--file", "src/spec.rs", "--approver", "Reviewer", "--author", "Author"], self.root)
        self.assertEqual(r.returncode, 2)
        self.assertIn("approved at review R2", r.stderr)
        # A hand-made record that approves R2 files under R1 does not satisfy R2.
        self.approve("R1")
        data = json.loads((self.crate / "approvals.json").read_text())
        import hashlib
        data["approvals"][0]["files"]["src/spec.rs"] = hashlib.sha256((self.crate / "src/spec.rs").read_bytes()).hexdigest()
        (self.crate / "approvals.json").write_text(json.dumps(data))
        (self.crate / "src" / "verified.rs").write_text("// code\n")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("src/spec.rs: its latest approval is recorded as R1", v.stdout)

    def test_missing_crate_is_an_error_not_an_empty_record(self):
        v = run([sys.executable, str(APPROVE), "verify", "examples/typo"], self.root)
        self.assertEqual(v.returncode, 2)
        self.assertIn("not a directory", v.stderr)
        r = run([sys.executable, str(APPROVE), "approve", "examples/typo", "--review", "R1",
                 "--approver", "Reviewer", "--author", "Author"], self.root)
        self.assertEqual(r.returncode, 2)

    def test_path_spellings_share_one_record(self):
        self.approve("R1")
        self.assertEqual(self.approve("R2").returncode, 0)
        (self.crate / "open-pdd.toml").write_text(CONFIG + "\n# reviewed change\n")
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R2", "--file",
                 "./open-pdd.toml", "--approver", "Reviewer", "--author", "Author"], self.root)
        self.assertEqual(r.returncode, 0, r.stderr)
        data = json.loads((self.crate / "approvals.json").read_text())
        self.assertEqual(list(data["approvals"][-1]["files"]), ["open-pdd.toml"])
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        # An old record written with another spelling is coalesced too.
        data["approvals"][-1]["files"] = {"./open-pdd.toml": data["approvals"][-1]["files"]["open-pdd.toml"]}
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R2", "--file",
                 "../demo/../../x", "--approver", "Reviewer", "--author", "Author"], self.root)
        self.assertEqual(r.returncode, 2)
        (self.root / "outside.toml").write_text("x")
        (self.crate / "linked.toml").symlink_to(self.root / "outside.toml")
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R2", "--file",
                 "linked.toml", "--approver", "Reviewer", "--author", "Author"], self.root)
        self.assertEqual(r.returncode, 2)
        self.assertIn("outside the crate", r.stderr)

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

    def test_formal_keeps_whitespace_inside_string_literals(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_spec
        src = 'x  \nconst S: &str = "a   \n\n  b";   // note\n\n\ny'
        self.assertEqual(pdd_spec.strip_comments(src, drop_blank=True), 'x\nconst S: &str = "a   \n\n  b";\ny')

    def test_table_keeps_clauses_after_braces_in_a_contract(self):
        lemma = textwrap.dedent("""\
            /// [DEM-01] Property with braces in a clause.
            proof fn lemma_braces(b: bool)
                ensures
                    (if b { b } else { !b }),
                    b || !b,
            {
            }

            """)
        (self.crate / "src" / "spec.rs").write_text(SPEC_RS.replace("} // verus!", lemma + "} // verus!"))
        r = self.spec("table")
        row = next(l for l in r.stdout.splitlines() if "lemma_braces" in l)
        self.assertIn("b \\|\\| !b,", row)
        self.assertIn("<br>{<br>}", row)
        other = next(l for l in r.stdout.splitlines() if "example_dem01_limit" in l)
        self.assertNotIn("lemma_braces", other)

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

    def test_block_commented_items_do_not_count(self):
        text = SPEC_RS.replace("/// [DEM-01] Example: 100 doubles to 200.", "/*\n/// [DEM-01] Example: 100 doubles to 200.")
        text = text.replace("/// [DEM-01] Satisfiability", "*/\n/// [DEM-01] Satisfiability")
        (self.crate / "src" / "spec.rs").write_text(text)
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("no example_ proof fn", r.stdout)

    def test_formal_keeps_code_between_line_comments_with_block_markers(self):
        text = SPEC_RS.replace("/// [DEM-01] Postcondition", "// see /* here\n/// [DEM-01] Postcondition")
        text = text.replace("/// [DEM-01] Example", "// and */ here\n/// [DEM-01] Example")
        (self.crate / "src" / "spec.rs").write_text(text)
        out = self.spec("formal").stdout
        self.assertIn("pub open spec fn double_post", out)
        self.assertNotIn("here", out)

    def test_qualified_predicate_accepted(self):
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace('"double_post(a, r)"', '"spec::double_post(a, r)"'))
        r = self.spec("check")
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_table_escapes_generics(self):
        out = self.spec("table").stdout
        self.assertIn("Option&lt;u16&gt;", out)
        self.assertNotIn("Option<u16>", out)

    def test_precondition_needs_a_witness(self):
        spec = SPEC_RS.replace("/// [DEM-01] Example", "/// [DEM-01] Precondition of `double`.\n"
                               "pub open spec fn double_pre(a: u16) -> bool { a <= 100 }\n\n/// [DEM-01] Example")
        (self.crate / "src" / "spec.rs").write_text(spec)
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace('ensures =', 'requires = ["double_pre(a)"]\nensures ='))
        r = self.spec("check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("sat_double_pre", r.stdout)
        spec = spec.replace("} // verus!", "/// [DEM-01] Some input meets the precondition.\n"
                            "proof fn sat_double_pre() ensures exists|a: u16| double_pre(a), { assert(double_pre(0)); }\n\n} // verus!")
        (self.crate / "src" / "spec.rs").write_text(spec)
        r = self.spec("check")
        self.assertEqual(r.returncode, 0, r.stdout)


class GateRunnerAndInstallerTests(Base):
    def test_direct_verify_and_test_use_configured_commands(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_gates
        cmd, cwd = pdd_gates.direct_command(self.crate, "test")
        self.assertEqual(cmd, ["cargo", "test", "-p", "demo"])
        self.assertEqual(cwd, self.crate.resolve())  # no workspace set: the crate directory, as in the CLI
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace(
            'package = "demo"', 'package = "demo"\nworkspace = "../.."') +
            '\n[test]\ncommand = ["cargo", "test", "-p", "demo", "--features", "spec-support"]\n')
        cmd, cwd = pdd_gates.direct_command(self.crate, "test")
        self.assertEqual(cmd[-2:], ["--features", "spec-support"])
        self.assertEqual(cwd, self.root.resolve())
        cmd, _ = pdd_gates.direct_command(self.crate, "verify")
        self.assertEqual(cmd, ["cargo", "verus", "verify", "-p", "demo"])

    def test_configured_verifier_is_attempted_without_verus_on_path(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_gates
        from unittest import mock
        with mock.patch.object(pdd_gates, "have_verus", return_value=False):
            self.assertFalse(pdd_gates.verifier_available(self.crate))  # default command needs Verus on PATH
            wrapper = self.crate / "verify.sh"
            wrapper.write_text("#!/bin/sh\n")
            (self.crate / "open-pdd.toml").write_text(CONFIG + '\n[verify]\ncommand = ["./verify.sh"]\n')
            self.assertTrue(pdd_gates.verifier_available(self.crate))
            (self.crate / "open-pdd.toml").write_text(CONFIG + '\n[verify]\ncommand = ["./missing.sh"]\n')
            self.assertFalse(pdd_gates.verifier_available(self.crate))

    def test_mutation_uses_its_own_command(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_gates
        from unittest import mock
        (self.crate / "remote.sh").write_text("#!/bin/sh\n")
        (self.crate / "open-pdd.toml").write_text(CONFIG + '\n[mutate]\ncommand = ["./remote.sh"]\n')
        with mock.patch.object(pdd_gates, "have_verus", return_value=False):
            self.assertFalse(pdd_gates.verifier_available(self.crate, "verify"))
            self.assertTrue(pdd_gates.verifier_available(self.crate, "mutate"))
        (self.crate / "open-pdd.toml").write_text(CONFIG)
        cmd, _ = pdd_gates.direct_command(self.crate, "mutate")
        self.assertEqual(cmd, ["cargo", "verus", "verify", "-p", "demo"])  # falls back to verify

    def test_stage_follows_configured_source_paths(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_gates
        (self.crate / "src" / "core.rs").write_text("// code\n")
        (self.crate / "register.md").write_text("# register\n")
        self.assertFalse(pdd_gates.stage_files(self.crate)["src/verified.rs"])
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace(
            "[[contract]]", '[register]\nfile = "register.md"\n\n[sources]\nspec = ["src/spec.rs"]\n'
            'core = ["src/core.rs"]\n\n[[contract]]'))
        have = pdd_gates.stage_files(self.crate)
        self.assertTrue(have["src/verified.rs"])
        self.assertTrue(have["trusted.md"])
        self.assertTrue(have["src/spec.rs"])

    def test_installer_keeps_other_handlers_in_the_guard_group(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        settings = self.root / "settings.json"
        audit = {"type": "command", "command": "audit.sh"}
        settings.write_text(json.dumps({"hooks": {"PreToolUse": [
            {"matcher": "Bash", "hooks": [{"type": "command", "command": "python3 old/pdd_guard.py --claude"}, audit]},
            {"matcher": "Edit", "hooks": [{"type": "command", "command": "python3 x/pdd_guard.py --claude"}]}]}}))
        pre = json.loads(pdd_agents.merge_claude_settings(settings, {"HOOKS": "agents/hooks"}))["hooks"]["PreToolUse"]
        self.assertEqual(pre[0], {"matcher": "Bash", "hooks": [audit]})
        self.assertEqual(len(pre), 2)
        self.assertIn("agents/hooks/pdd_guard.py", json.dumps(pre[1]))

    def test_back_translator_has_no_tools_and_simulated_approval_is_not_denied(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        files = pdd_agents.render(AGENTS.parent)
        fm = files[".opencode/agents/pdd-back-translator.md"].split("---")[1]
        for key in ('"*"', "read", "grep", "glob", "bash", "task"):
            self.assertIn(f"  {key}: deny\n", fm)
        bash = json.loads(pdd_agents.merge_opencode(self.root / "none.json"))["permission"]["bash"]
        keys = list(bash)
        self.assertEqual(bash["*pdd_approve.py approve*"], "deny")
        self.assertEqual(bash["*pdd_approve.py approve*--simulated*"], "ask")
        self.assertGreater(keys.index("*pdd_approve.py approve*--simulated*"), keys.index("*pdd_approve.py approve*"))

    def test_installer_accepts_root_permission_shorthand(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        cfg = self.root / "opencode.json"
        cfg.write_text(json.dumps({"permission": "ask"}))
        perm = json.loads(pdd_agents.merge_opencode(cfg))["permission"]
        self.assertEqual(perm["*"], "ask")
        self.assertEqual(perm["edit"]["*approvals.json"], "deny")

    def test_opencode_plugin_serves_v1_and_v2(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        plugin = pdd_agents.render(AGENTS.parent)[".opencode/plugins/pdd-guard.ts"]
        self.assertNotIn("{{", plugin)
        self.assertNotIn("import type", plugin)  # imports nothing that needs node_modules
        self.assertIn("export const PddGuard", plugin)  # V1
        self.assertIn('export default {\n  id: "open-pdd.guard",', plugin)  # V2
        self.assertIn('ctx.tool.hook("execute.before"', plugin)
        self.assertIn("shell: \"bash\"", plugin)
        self.assertIn("const REQUIRE_OPT_IN: boolean = false", plugin)
        self.assertIn("const GUARD_SCRIPT: string | null = null", plugin)

    def test_global_install_points_at_the_clone_and_needs_opt_in(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        files = pdd_agents.render_global()
        self.assertIn("agents/pdd-back-translator.md", files)
        self.assertTrue(any(f.startswith("commands/pdd-") for f in files))
        plugin = files["plugins/pdd-guard.ts"]
        self.assertIn("const REQUIRE_OPT_IN: boolean = true", plugin)
        self.assertIn(json.dumps(str(AGENTS / "hooks" / "pdd_guard.py")), plugin)
        self.assertIn('id: "open-pdd.guard.global"', plugin)
        for rel, text in files.items():
            self.assertNotIn("{{", text, rel)
            self.assertNotIn("pdd/agent/", text, rel)  # no project-relative copies
        out = self.root / "oc"
        script = str(AGENTS.parent / "scripts" / "pdd_agents.py")
        self.assertEqual(subprocess.run([sys.executable, script, "check", "--global", str(out)],
                                        capture_output=True).returncode, 1)
        subprocess.run([sys.executable, script, "install", "--global", str(out)], check=True, capture_output=True)
        self.assertEqual(subprocess.run([sys.executable, script, "check", "--global", str(out)],
                                        capture_output=True).returncode, 0)
        (out / "commands" / "pdd-retired.md").write_text("<!-- Generated by scripts/pdd_agents.py from x. -->\n")
        (out / "commands" / "mine.md").write_text("my own command\n")
        subprocess.run([sys.executable, script, "install", "--global", str(out)], check=True, capture_output=True)
        self.assertFalse((out / "commands" / "pdd-retired.md").exists())
        self.assertTrue((out / "commands" / "mine.md").exists())

    def test_explicit_root_selects_that_projects_config(self):
        # The global OpenCode guard names the opted-in root, which may sit below the git root.
        sub = self.root / "sub"
        sub.mkdir()
        (sub / "pdd-agent.json").write_text(json.dumps({"protected": ["custom.txt"]}))
        event = {"tool": "write", "args": {"filePath": "custom.txt", "content": "x"}, "cwd": str(sub)}
        self.assertEqual(run([sys.executable, str(GUARD)], sub, json.dumps(event)).returncode, 0)
        refused = run([sys.executable, str(GUARD)], sub, json.dumps({**event, "root": str(sub)}))
        self.assertEqual(refused.returncode, 2)
        self.assertIn("custom.txt is protected", refused.stderr)

    def test_global_install_refuses_a_clone_path_the_commands_cannot_quote(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        saved = pdd_agents.SRC
        try:
            pdd_agents.SRC = pathlib.Path("/tmp/My Projects/open-pdd/agents")
            with self.assertRaises(SystemExit) as caught:
                pdd_agents.render_global()
            self.assertIn("spaces or shell special characters", str(caught.exception))
        finally:
            pdd_agents.SRC = saved

    def test_global_plugin_escapes_the_hooks_path(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        plugin = pdd_agents.render_opencode_plugin({"WORKFLOW": "w", "TOOLS": "t", "HOOKS": 'a"b'}, True)
        self.assertIn('join(root, "a\\"b", "pdd_guard.py")', plugin)


if __name__ == "__main__":
    unittest.main()
