"""Tests for the agent-neutral open-pdd tools: guard hook, approvals, spec helper.

Run: python3 -m unittest discover -s agents/tests
"""

import hashlib
import json
import os
import shutil
import pathlib
import re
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
CHANGE = AGENTS / "tools" / "pdd_change.py"
REVIEWER = "Rae Reviewer <rae@example.org>"
AUTHOR = "Ari Author <ari@example.org>"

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
    # No signing keys, names or emails from the machine's own git config.
    for k in [k for k in e if k.startswith("GIT_CONFIG_KEY_") or k.startswith("GIT_CONFIG_VALUE_")]:
        del e[k]
    e.update({"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_COUNT": "0",
              "GIT_CONFIG_PARAMETERS": "", "PDD_SIGNING_KEY": ""})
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

    def tui(self, *args, env=None):
        e = {"GIT_AUTHOR_NAME": "x"}
        e.update(env or {})
        return run([sys.executable, str(APPROVE), "tui", "examples/demo", *args, f"approver={REVIEWER}"],
                   self.root, env=e)

    @staticmethod
    def code(result):
        import re
        m = re.search(r"code=([0-9a-f]{10})", result.stdout)
        assert m, result.stdout
        return m.group(1)

    def require_independence(self):
        """Approver and author must differ, as under a standards profile."""
        (self.root / "pdd-agent.json").write_text(json.dumps({"require_independent_approvals": True}))

    def approve(self, review, approver=REVIEWER, author=AUTHOR):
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

    def test_reads_of_locked_files_allowed_beside_redirections(self):
        self.approve("R2")
        for cmd in ("cat examples/demo/src/spec.rs 2>/dev/null | head",
                    "git log --oneline -- examples/demo/src/spec.rs 2>&1 | head",
                    "grep -rn spec . | head; git checkout -q -b topic",
                    "cat pdd-agent.json examples/demo/approvals.json > /tmp/out.txt",
                    "sed -n 1,5p examples/demo/intent.md 2>&1",
                    "cd examples/demo && cat src/spec.rs >/dev/null",
                    "python3 - <<'EOF'\n# the crate's pdd-agent.json; rm examples/demo/src/spec.rs\nprint(1)\nEOF",
                    "cat > /tmp/notes.txt <<EOF\ncp x examples/demo/src/spec.rs\nEOF",
                    "cp -r examples/demo /tmp/demo-copy",
                    "cp examples/demo/src/spec.rs examples/demo/approvals.json /tmp/",
                    "rsync -a examples/demo/ /tmp/demo-copy/"):
            r = self.guard("bash", {"command": cmd})
            self.assertEqual(r.returncode, 0, f"{cmd}: {r.stderr}")

    def test_writes_found_in_any_segment(self):
        self.approve("R2")
        for cmd in ("ls; cp /tmp/x examples/demo/src/spec.rs",
                    "cat /tmp/x | tee examples/demo/src/spec.rs",
                    "cd examples/demo && sed -i s/a/b/ src/spec.rs",
                    "cd examples/demo\nprintf x > src/spec.rs",
                    "bash -c \"echo x > examples/demo/src/spec.rs\"",
                    "sh -c 'sed -i s/a/b/ examples/demo/src/spec.rs'",
                    "find examples/demo -name '*.rs' -delete",
                    "echo x 2>examples/demo/src/spec.rs",
                    "cat /tmp/x > pdd-agent.json",
                    "bash <<'EOF'\nrm examples/demo/src/spec.rs\nEOF",
                    "cat > examples/demo/src/spec.rs <<'EOF'\nfn x() {}\nEOF",
                    "cp -t examples/demo/src /tmp/spec.rs",
                    "sudo cp /tmp/spec.rs examples/demo/src/spec.rs",
                    "mv examples/demo/src/spec.rs /tmp/",
                    "cp /tmp/x examples/demo"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)

    def test_relative_cwd_still_guards(self):
        self.approve("R2")
        for event in ({"tool": "edit", "args": {"filePath": "examples/demo/src/spec.rs", "oldString": "100",
                                                "newString": "101"}, "cwd": "."},
                      {"tool": "bash", "args": {"command": "printf x > examples/demo/src/spec.rs"}, "cwd": "."}):
            r = run([sys.executable, str(GUARD)], self.root, json.dumps(event))
            self.assertEqual(r.returncode, 2, event)
            self.assertIn("approved at review R2", r.stderr)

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

    def test_shell_syntax_does_not_hide_a_write(self):
        self.approve("R2")
        spec = "examples/demo/src/spec.rs"
        for cmd in (f"# a comment\nrm {spec}",
                    f"ls # a comment\nrm {spec}",
                    f"echo a#b; rm {spec}",
                    f"rm \\\n {spec}",
                    f"printf X 1<>{spec}",
                    f"echo '<<EOF'\nrm {spec}",
                    f"echo \"<<EOF\"\nrm {spec}\nEOF",
                    f"echo '\n# not a comment' ; rm {spec}",
                    f"cat <<EOF\n$(\nrm {spec}\n)\nEOF",
                    f"cat <<EOF\n`rm {spec}`\nEOF",
                    f"cat <<'EOF' | bash\nrm {spec}\nEOF",
                    f"cat <<'EOF' | sudo sh\nrm {spec}\nEOF",
                    f"cat <<A; cat <<B\nx\nA\ny\nB\nrm {spec}",
                    "# set\nprintf '%s\\n' '{}' > pdd-agent.json",
                    "install -d examples/demo/approvals.json other"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        for cmd in (f"# rm {spec}\nls > /tmp/x",
                    f"cat > /tmp/n <<'EOF'\n$(rm {spec}) and `rm {spec}`\nEOF",
                    f"cat > /tmp/n <<EOF\nit's $(date), # rm {spec}\nEOF",
                    f"cat > /tmp/n.sh <<'EOF'\nrm {spec}\nEOF",
                    "install -d /tmp/a /tmp/b"):
            r = self.guard("bash", {"command": cmd})
            self.assertEqual(r.returncode, 0, f"{cmd}: {r.stderr}")

    def test_locked_name_with_a_space_is_guarded(self):
        (self.crate / "pdd.lock").write_text("0" * 64 + "  src/space spec.rs\n")
        for cmd in ("rm 'examples/demo/src/space spec.rs'", "echo x > 'examples/demo/src/space spec.rs'"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)

    def test_rsync_options_that_write_outside_the_destination_refused(self):
        self.approve("R2")
        for cmd in ("rsync --remove-source-files examples/demo/src/spec.rs /tmp/",
                    "rsync -a --remove-source-files examples/demo/ /tmp/demo-copy/",
                    "rsync --remove-sent-files examples/demo/src/spec.rs /tmp/",
                    "rsync -a --log-file=examples/demo/src/spec.rs /tmp/a /tmp/b",
                    "rsync -a --log-file examples/demo/src/spec.rs /tmp/a /tmp/b"):
            r = self.guard("bash", {"command": cmd})
            self.assertEqual(r.returncode, 2, cmd)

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
        self.require_independence()
        self.assertEqual(self.approve("R1", approver="Sam <sam@example.org>", author="sam <sam@example.org>").returncode, 2)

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
                 "--file", "src/spec.rs", "--approver", REVIEWER, "--author", AUTHOR], self.root)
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
                 "--approver", REVIEWER, "--author", AUTHOR], self.root)
        self.assertEqual(r.returncode, 2)

    def test_path_spellings_share_one_record(self):
        self.approve("R1")
        self.assertEqual(self.approve("R2").returncode, 0)
        (self.crate / "open-pdd.toml").write_text(CONFIG + "\n# reviewed change\n")
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R2", "--file",
                 "./open-pdd.toml", "--approver", REVIEWER, "--author", AUTHOR], self.root)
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
                 "../demo/../../x", "--approver", REVIEWER, "--author", AUTHOR], self.root)
        self.assertEqual(r.returncode, 2)
        (self.root / "outside.toml").write_text("x")
        (self.crate / "linked.toml").symlink_to(self.root / "outside.toml")
        r = run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R2", "--file",
                 "linked.toml", "--approver", REVIEWER, "--author", AUTHOR], self.root)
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


TRUSTED = textwrap.dedent("""\
    # Trusted computing base register

    ## Code

    ### TCB-01
    - **What:** `src/shell.rs`.
    - **Covers requirement:** DEM-01
    - **Sign-off:** _pending_

    ### TCB-02
    - **What:** the toolchain.
    - **Sign-off:** _pending_
    """)

CR_MD = textwrap.dedent("""\
    # CR-001: raise the limit

    - **Raised by:** coding agent, directed by Ari Author
    - **Date:** 2026-12-12
    - **Status:** open

    ## What is affected

    intent.md, DEM-01.

    ## Decision (people only)

    | Decision | By | Date | Notes |
    |---|---|---|---|
    | | | | |
    """)


class IdentityAndR1Tests(Base):
    """Review fixes: independence by identity, open questions block R1, stub register."""

    def test_name_variants_of_one_person_are_refused(self):
        self.require_independence()
        for approver, author in (("Taylor <t@example.org>", "Taylor Elley <te@example.net>"),
                                 ("Taylor Elley <a@example.org>", "taylor <b@example.org>"),
                                 ("Dana Smith <same@example.org>", "D. Jones <SAME@example.org>"),
                                 ("Taylor <x@example.org>", "Someone <taylor.elley@example.org>")):
            r = self.approve("R1", approver=approver, author=author)
            self.assertEqual(r.returncode, 2, (approver, author, r.stdout))
            self.assertIn("same person", r.stderr)
        self.assertFalse((self.crate / "approvals.json").exists())

    def test_people_are_identified_by_email(self):
        r = self.approve("R1", approver=REVIEWER, author="Ari Author")
        self.assertEqual(r.returncode, 2)
        self.assertIn("email", r.stderr)
        r = self.approve("R1", approver="Rae Reviewer", author=AUTHOR)
        self.assertEqual(r.returncode, 2)
        self.assertIn("approver email", r.stderr)
        self.assertEqual(self.approve("R1").returncode, 0)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertEqual((rec["approver_email"], rec["author_email"]), ("rae@example.org", "ari@example.org"))

    def test_verify_catches_a_hand_made_record_with_name_variants(self):
        self.approve("R1")
        data = json.loads((self.crate / "approvals.json").read_text())
        rec = data["approvals"][0]
        rec.update({"approver": "Taylor", "author": "Taylor Elley"})
        rec.pop("approver_email"), rec.pop("author_email")
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("same person", v.stdout)

    def test_r1_refused_while_questions_are_open(self):
        open_q = INTENT.replace("## 5. Sign-off", textwrap.dedent("""\
            ## 4. Open questions

            1. Should 0 be rejected? Recommended: no.
            2. What unit is the limit in? Recommended: none.
               Answered: none (INT-02).

            ## 5. Sign-off"""))
        (self.crate / "intent.md").write_text(open_q)
        r = self.approve("R1")
        self.assertEqual(r.returncode, 2)
        self.assertIn("1 open question", r.stderr)
        t = self.tui("R1", f"author={AUTHOR}")
        self.assertIn("open question", t.stdout)
        self.assertIn("RESULT: NOTHING RECORDED", t.stdout)
        (self.crate / "intent.md").write_text(open_q.replace("Recommended: no.", "Recommended: no.\n   Answered: no."))
        self.assertEqual(self.approve("R1").returncode, 0)

    def test_word_answered_is_not_a_marker(self):
        (self.crate / "intent.md").write_text(INTENT.replace("## 5. Sign-off", textwrap.dedent("""\
            ## 4. Open questions

            1. What can be resolved later? Recommended: nothing.
            2. Is this answered elsewhere?

            ## 5. Sign-off""")))
        r = self.approve("R1")
        self.assertEqual(r.returncode, 2)
        self.assertIn("2 open question", r.stderr)
        (self.crate / "intent.md").write_text(INTENT.replace("## 5. Sign-off", textwrap.dedent("""\
            ## 4. Open questions

            1. What can be resolved later? **Answered:** nothing.
            2. Is this answered elsewhere? Withdrawn: duplicate of 1.

            ## 5. Sign-off""")))
        self.assertEqual(self.approve("R1").returncode, 0)

    def test_r1_allowed_when_section_says_none(self):
        (self.crate / "intent.md").write_text(INTENT.replace(
            "## 5. Sign-off", "## 4. Open questions\n\nNone. <!-- - a commented-out item -->\n\n## 5. Sign-off"))
        self.assertEqual(self.approve("R1").returncode, 0)

    def test_a_project_nobody_has_approved_waits_and_has_no_problems(self):
        """What `init --starter` writes: every stage's files, and no review yet."""
        (self.crate / "trusted.md").write_text(TRUSTED)
        (self.crate / "src" / "verified.rs").write_text("// code\n")
        st = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertNotIn("PROBLEM", st.stdout)
        for review in ("R1: intent.md", "R2: src/spec.rs, open-pdd.toml", "R3: trusted.md"):
            self.assertRegex(st.stdout, rf"WAITING for the \w+ review \({review[:2]}\){re.escape(review[2:])}")
        # Waiting is still not approved.
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 1)
        self.assertIn("no R3 approval recorded", v.stdout)

    def test_gate_runner_lists_each_gate_once_and_details_only_what_needs_attention(self):
        r = run([sys.executable, str(APPROVE.parent / "pdd_gates.py"), "examples/demo"], self.root,
                env={"OPEN_PDD": "/bin/true"})
        self.assertNotIn("=====", r.stdout)
        self.assertRegex(r.stdout, r"(?m)^spec +passed")
        self.assertRegex(r.stdout, r"(?m)^approvals FAILED:\n  Approvals|^approvals +passed")
        v = run([sys.executable, str(APPROVE.parent / "pdd_gates.py"), "examples/demo", "--verbose"], self.root,
                env={"OPEN_PDD": "/bin/true"})
        self.assertIn("===== spec =====", v.stdout)

    def test_stub_register_from_init_is_not_a_later_stage(self):
        self.approve("R1")
        (self.crate / "trusted.md").write_text("# Trusted register: Demo\n\nNo entries yet.\n")
        st = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertNotIn("PROBLEM", st.stdout)
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        (self.crate / "trusted.md").write_text(TRUSTED)
        st = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertIn("PROBLEM: src/spec.rs: no R2 approval recorded", st.stdout)


class TuiTests(Base):
    """/pdd-approve: the TUI entry a person's slash command runs."""

    def test_two_step_review_approval_from_an_agent_session(self):
        env = {"CLAUDECODE": "1"}
        prev = self.tui("R1", f"author={AUTHOR}", env=env)
        self.assertIn("RESULT: NOTHING RECORDED (preview)", prev.stdout)
        self.assertFalse((self.crate / "approvals.json").exists())
        code = self.code(prev)
        bad = self.tui("R1", f"author={AUTHOR}", "code=0000000000", env=env)
        self.assertIn("does not match", bad.stdout)
        # Anything that changes after the preview invalidates its code.
        (self.crate / "intent.md").write_text(INTENT + "\nlate edit\n")
        late = self.tui("R1", f"author={AUTHOR}", f"code={code}", env=env)
        self.assertIn("does not match", late.stdout)
        code = self.code(self.tui("R1", f"author={AUTHOR}", env=env))
        ok = self.tui("R1", f"author={AUTHOR}", f"code={code}", env=env)
        self.assertIn("RESULT: RECORDED", ok.stdout, ok.stdout)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertEqual((rec["review"], rec["via"], rec["code"]), ("R1", "tui:claude-code", code))
        self.assertEqual(rec["approver_email"], "rae@example.org")
        again = self.tui("R1", f"author={AUTHOR}", env=env)
        self.assertIn("add the word again", again.stdout)
        # A repeat review of unchanged files is recorded only when asked for.
        code = self.code(self.tui("R1", "again", f"author={AUTHOR}", env=env))
        self.assertIn("RESULT: RECORDED", self.tui("R1", "again", f"author={AUTHOR}", f"code={code}", env=env).stdout)
        self.assertTrue(json.loads((self.crate / "approvals.json").read_text())["approvals"][-1]["repeat"])
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

    def test_tui_refuses_self_approval_and_missing_author(self):
        self.require_independence()
        r = self.tui("R1", "author=Rae <rae@example.org>")
        self.assertIn("same person", r.stdout)
        r = self.tui("R1")
        self.assertIn("author", r.stdout)
        self.assertIn("NOTHING RECORDED", r.stdout)
        r = self.tui("R9")
        self.assertIn("unknown target", r.stdout)

    def test_register_entry_sign_off(self):
        (self.crate / "trusted.md").write_text(TRUSTED)
        code = self.code(self.tui("TCB-01"))
        r = self.tui("TCB-01", f"code={code}", env={"OPENCODE": "1"})
        self.assertIn("RESULT: RECORDED", r.stdout, r.stdout)
        text = (self.crate / "trusted.md").read_text()
        self.assertIn("- **Sign-off:** Rae Reviewer, ", text)
        self.assertEqual(text.count("_pending_"), 1)  # TCB-02 untouched
        so = json.loads((self.crate / "approvals.json").read_text())["signoffs"][0]
        self.assertEqual((so["entry"], so["via"]), ("TCB-01", "tui:opencode"))
        self.assertIn("already signed off", self.tui("TCB-01").stdout)
        self.assertIn("no entry headed TCB-07", self.tui("TCB-07").stdout)

    def test_changing_a_signed_entry_invalidates_its_sign_off(self):
        (self.crate / "trusted.md").write_text(TRUSTED)
        self.tui("TCB-01", f"code={self.code(self.tui('TCB-01'))}")
        v = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertNotIn("TCB-01: its text changed", v.stdout)
        reg = self.crate / "trusted.md"
        reg.write_text(reg.read_text().replace("`src/shell.rs`.", "`src/shell.rs` and `src/io.rs`."))
        v = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertIn("TCB-01: its text changed after it was signed off", v.stdout)
        # Resetting the sign-off to pending clears it (the entry awaits a fresh sign-off).
        text = reg.read_text()
        import re
        reg.write_text(re.sub(r"- \*\*Sign-off:\*\* Rae Reviewer.*", "- **Sign-off:** _pending_", text))
        v = run([sys.executable, str(APPROVE), "status", "examples/demo"], self.root)
        self.assertNotIn("TCB-01: its text changed", v.stdout)

    def test_proposal_may_not_change_a_signed_entry_and_keep_its_sign_off(self):
        signed = TRUSTED.replace("- **Sign-off:** _pending_", "- **Sign-off:** Rae Reviewer, 2026-12-12", 1)
        (self.crate / "trusted.md").write_text(signed)
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "trusted-draft.md"
        draft.write_text(signed.replace("`src/shell.rs`.", "`src/shell.rs` and more."))
        pj = self.crate / "change-requests" / "CR-001.proposal.json"
        pj.write_text(json.dumps({"change_request": "CR-001", "author": AUTHOR, "files": {"trusted.md": {
            "base_sha256": hashlib.sha256(signed.encode()).hexdigest(), "content": draft.read_text()}}}))
        r = self.tui("CR-001", "accept")
        self.assertIn("keeps its sign-off", r.stdout)

    def test_proposal_may_not_rename_a_signed_entry_and_keep_its_sign_off(self):
        signed = TRUSTED.replace("- **Sign-off:** _pending_", "- **Sign-off:** Rae Reviewer, 2026-12-12", 1)
        (self.crate / "trusted.md").write_text(signed)
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "trusted-draft.md"
        draft.write_text(signed.replace("### TCB-01", "### TCB-03").replace("`src/shell.rs`.", "`src/shell.rs` and more."))
        r = run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", f"trusted.md={draft}",
                 "--author", AUTHOR], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("TCB-03", r.stderr)
        self.assertIn("keeps its sign-off", r.stderr)

    def test_duplicate_register_entry_is_refused_at_propose_and_accept(self):
        signed = TRUSTED.replace("- **Sign-off:** _pending_", "- **Sign-off:** Rae Reviewer, 2026-12-12", 1)
        (self.crate / "trusted.md").write_text(signed)
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        start = signed.index("### TCB-01")
        end = signed.index("### TCB-02")
        copy = signed[start:end].replace("`src/shell.rs`.", "`src/other.rs`.")
        draft = self.root / "trusted-draft.md"
        draft.write_text(signed.rstrip("\n") + "\n\n" + copy)
        r = run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", f"trusted.md={draft}",
                 "--author", AUTHOR], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("more than one entry headed TCB-01", r.stderr)
        pj = self.crate / "change-requests" / "CR-001.proposal.json"
        pj.write_text(json.dumps({"change_request": "CR-001", "author": AUTHOR, "files": {"trusted.md": {
            "base_sha256": hashlib.sha256(signed.encode()).hexdigest(), "content": draft.read_text()}}}))
        self.assertIn("more than one entry headed TCB-01", self.tui("CR-001", "accept").stdout)
        # An indented copy is a duplicate too.
        draft.write_text(signed.rstrip("\n") + "\n\n" + copy.replace("### TCB-01", " ### TCB-01"))
        r = run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", f"trusted.md={draft}",
                 "--author", AUTHOR], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("more than one entry headed TCB-01", r.stderr)

    def test_sign_off_refused_once_register_is_locked(self):
        (self.crate / "trusted.md").write_text(TRUSTED)
        self.approve("R1"), self.approve("R2"), self.approve("R3")
        r = self.tui("TCB-02")
        self.assertIn("trusted.md is locked", r.stdout)

    def write_cr(self):
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "draft-intent.md"
        draft.write_text(INTENT.replace("at most 100", "at most 200"))
        return draft

    def propose(self, *changes, author=AUTHOR, env=None):
        return run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", *changes,
                    "--author", author], self.root, env=env or {"CLAUDECODE": "1"})

    def test_agent_proposal_then_person_accepts_it(self):
        self.approve("R1")
        draft = self.write_cr()
        before = (self.crate / "intent.md").read_text()
        r = self.propose(f"intent.md={draft}")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.crate / "intent.md").read_text(), before)  # nothing applied
        diff = (self.crate / "change-requests" / "CR-001.diff").read_text()
        self.assertIn("+Double the input if it is at most 200", diff)
        show = run([sys.executable, str(CHANGE), "show", "examples/demo"], self.root)
        self.assertIn("applies cleanly", show.stdout)
        prev = self.tui("CR-001", "accept")
        self.assertIn("at most 200", prev.stdout)
        self.assertIn("On accept: record a new R1 approval for intent.md", prev.stdout)
        ok = self.tui("CR-001", "accept", f"code={self.code(prev)}", env={"CLAUDECODE": "1"})
        self.assertIn("RESULT: RECORDED", ok.stdout, ok.stdout)
        self.assertIn("at most 200", (self.crate / "intent.md").read_text())
        data = json.loads((self.crate / "approvals.json").read_text())
        last = data["approvals"][-1]
        self.assertEqual((last["review"], last["change_request"], last["author_email"]),
                         ("R1", "CR-001", "ari@example.org"))
        self.assertEqual(data["decisions"][0]["decision"], "accepted")
        cr = (self.crate / "change-requests" / "CR-001.md").read_text()
        self.assertIn("- **Status:** accepted", cr)
        self.assertRegex(cr, r"\| Accepted \| Rae Reviewer \| \d{4}-\d\d-\d\d \| tui:claude-code, code ")
        self.assertNotIn("| | | | |", cr)
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)
        self.assertIn("is not open (Status: accepted)", self.tui("CR-001", "reject").stdout)
        self.assertEqual(self.propose(f"intent.md={draft}").returncode, 2)

    def test_stale_or_tampered_proposals_are_not_applied(self):
        self.approve("R1")
        draft = self.write_cr()
        self.propose(f"intent.md={draft}")
        code = self.code(self.tui("CR-001", "accept"))
        # The agent edits the proposal after the person read the preview.
        pj = self.crate / "change-requests" / "CR-001.proposal.json"
        prop = json.loads(pj.read_text())
        prop["files"]["intent.md"]["content"] += "\nsneaked in\n"
        pj.write_text(json.dumps(prop))
        self.assertIn("does not match", self.tui("CR-001", "accept", f"code={code}").stdout)
        prev = self.tui("CR-001", "accept")
        self.assertIn("WARNING: CR-001.diff does not match", prev.stdout)
        # The locked file changes under the proposal.
        (self.crate / "intent.md").write_text(INTENT + "\nother change\n")
        r = self.tui("CR-001", "accept")
        self.assertIn("changed since the proposal was drafted", r.stdout)
        self.assertNotIn("sneaked in", (self.crate / "intent.md").read_text())

    def test_reject_changes_nothing_but_the_record(self):
        self.approve("R1")
        draft = self.write_cr()
        self.propose(f"intent.md={draft}")
        before = (self.crate / "intent.md").read_text()
        # The note is part of what the code confirms.
        code = self.code(self.tui("CR-001", "reject", "note=keep 100"))
        self.assertIn("does not match", self.tui("CR-001", "reject", f"code={code}", "note=other").stdout)
        r = self.tui("CR-001", "reject", f"code={code}", "note=keep 100")
        self.assertIn("RESULT: RECORDED", r.stdout, r.stdout)
        self.assertEqual((self.crate / "intent.md").read_text(), before)
        cr = (self.crate / "change-requests" / "CR-001.md").read_text()
        self.assertIn("- **Status:** rejected", cr)
        self.assertIn("keep 100", cr)

    def test_proposal_may_not_fill_in_a_sign_off(self):
        self.approve("R1")
        self.write_cr()
        draft = self.root / "signed.md"
        draft.write_text(INTENT.replace("| Requirement owner | _pending_ | |", "| Requirement owner | Ari | 2026-12-12 |"))
        r = self.propose(f"intent.md={draft}")
        self.assertEqual(r.returncode, 2)
        self.assertIn("sign-off", r.stderr)
        r = self.propose(f"approvals.json={draft}")
        self.assertEqual(r.returncode, 2)
        r = self.propose(f"../../outside.md={draft}")
        self.assertEqual(r.returncode, 2)
        r = self.propose(f"intent.md={draft}", author="Ari Author")
        self.assertIn("email", r.stderr)

    def test_accept_refused_when_decider_wrote_the_proposal(self):
        self.approve("R1")
        self.require_independence()
        draft = self.write_cr()
        self.propose(f"intent.md={draft}", author="Rae <rae@example.org>")
        self.assertIn("same person", self.tui("CR-001", "accept").stdout)


class ReviewHardeningTests(Base):
    """Second review round: CodeRabbit findings on PR 20."""

    write_cr = TuiTests.write_cr
    propose = TuiTests.propose

    def test_bad_agent_config_is_reported_not_a_traceback(self):
        (self.root / "pdd-agent.json").write_text("[]")
        r = self.tui("R1", f"author={AUTHOR}")
        self.assertIn("pdd-agent.json must hold a JSON object", r.stdout)
        self.assertIn("RESULT: NOTHING RECORDED", r.stdout)
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 2)
        self.assertIn("Configuration error", v.stderr)

    def test_code_covers_the_lock_state(self):
        self.approve("R1")
        (self.crate / "intent.md").write_text(INTENT + "\nrevised\n")
        code = self.code(self.tui("R1", f"author={AUTHOR}"))
        (self.crate / "pdd.lock").write_text("# lock\n")
        self.assertIn("does not match", self.tui("R1", f"author={AUTHOR}", f"code={code}").stdout)

    def test_relock_refused_when_other_locked_files_drifted(self):
        self.approve("R1")
        (self.crate / "pdd.lock").write_text(
            f"{'0' * 64}  open-pdd.toml\n"
            f"{hashlib.sha256((self.crate / 'intent.md').read_bytes()).hexdigest()}  intent.md\n")
        (self.crate / "intent.md").write_text(INTENT + "\nrevised\n")
        r = self.tui("R1", f"author={AUTHOR}")
        self.assertIn("open-pdd.toml no longer match pdd.lock", r.stdout)

    def test_real_review_supersedes_a_simulated_one(self):
        run([sys.executable, str(APPROVE), "approve", "examples/demo", "--review", "R1", "--simulated",
             "--approver", "Stand-in", "--author", "Driver"], self.root)
        prev = self.tui("R1", f"author={AUTHOR}")
        self.assertIn("SIMULATED", prev.stdout)
        self.tui("R1", f"author={AUTHOR}", f"code={self.code(prev)}")
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

    def test_signing_a_locked_register_records_a_new_r3(self):
        (self.crate / "trusted.md").write_text(TRUSTED)
        self.approve("R1"), self.approve("R2"), self.approve("R3")
        prev = self.tui("TCB-02")
        self.assertIn("also records a new R3 approval", prev.stdout)
        r = self.tui("TCB-02", f"code={self.code(prev)}")
        self.assertIn("RESULT: RECORDED", r.stdout, r.stdout)
        data = json.loads((self.crate / "approvals.json").read_text())
        self.assertEqual((data["approvals"][-1]["review"], data["approvals"][-1]["signoff"]), ("R3", "TCB-02"))
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

    def test_changed_entry_is_signed_off_before_its_r3_on_accept(self):
        import re
        (self.crate / "trusted.md").write_text(TRUSTED)
        self.tui("TCB-01", f"code={self.code(self.tui('TCB-01'))}")
        self.approve("R1"), self.approve("R2"), self.approve("R3")
        signed = (self.crate / "trusted.md").read_text()
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "trusted-draft.md"
        draft.write_text(re.sub(r"- \*\*Sign-off:\*\* Rae Reviewer.*", "- **Sign-off:** _pending_",
                                signed.replace("`src/shell.rs`.", "`src/shell.rs` and `src/io.rs`.")))
        r = self.propose(f"trusted.md={draft}")
        self.assertEqual(r.returncode, 0, r.stderr)
        # Without signoff= the change cannot be accepted: R3 would come before the sign-off.
        prev = self.tui("CR-001", "accept")
        self.assertIn("CANNOT ACCEPT AS IT STANDS", prev.stdout)
        no = self.tui("CR-001", "accept", f"code={self.code(prev)}")
        self.assertIn("NOTHING RECORDED", no.stdout)
        self.assertEqual((self.crate / "trusted.md").read_text(), signed)
        self.assertIn("only for entries", self.tui("CR-001", "accept", "signoff=TCB-02").stdout)
        # With signoff= the entry is signed off first, then R3 approves the signed register.
        prev = self.tui("CR-001", "accept", "signoff=TCB-01")
        self.assertIn("On accept: sign off TCB-01", prev.stdout)
        ok = self.tui("CR-001", "accept", "signoff=TCB-01", f"code={self.code(prev)}")
        self.assertIn("RESULT: RECORDED", ok.stdout, ok.stdout)
        reg = (self.crate / "trusted.md").read_text()
        self.assertIn("`src/io.rs`", reg)
        self.assertNotRegex(reg.split("TCB-01", 1)[1].split("TCB-02", 1)[0], r"Sign-off:\*\* _pending_")
        data = json.loads((self.crate / "approvals.json").read_text())
        self.assertEqual((data["signoffs"][-1]["entry"], data["signoffs"][-1]["change_request"]), ("TCB-01", "CR-001"))
        r3 = data["approvals"][-1]
        self.assertEqual((r3["review"], r3["files"]["trusted.md"]),
                         ("R3", hashlib.sha256(reg.encode()).hexdigest()))
        v = run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(v.returncode, 0, v.stdout)

    def test_proposal_author_cannot_be_replaced_at_decision(self):
        self.approve("R1")
        draft = self.write_cr()
        self.propose(f"intent.md={draft}")
        r = self.tui("CR-001", "accept", "author=Somebody Else <se@example.org>")
        self.assertIn("cannot be replaced", r.stdout)

    def test_proposed_intent_must_have_no_open_questions(self):
        self.approve("R1")
        self.write_cr()
        draft = self.root / "q.md"
        draft.write_text(INTENT.replace("## 5. Sign-off", "## 4. Open questions\n\n1. Which units apply?\n\n## 5. Sign-off"))
        r = self.propose(f"intent.md={draft}")
        self.assertEqual(r.returncode, 2)
        self.assertIn("open question", r.stderr)

    def test_proposal_paths_and_records_are_checked(self):
        self.approve("R1")
        draft = self.write_cr()
        bad_id = run([sys.executable, str(CHANGE), "propose", "examples/demo", "../../ESCAPE", f"intent.md={draft}",
                      "--author", AUTHOR], self.root)
        self.assertEqual(bad_id.returncode, 2)
        self.assertIn("not a change-request number", bad_id.stderr)
        r = self.propose(f"change-requests/CR-001.md={draft}")
        self.assertIn("change-request records are not proposed", r.stderr)
        r = self.propose(f"out={draft}", f"out/report.md={draft}")
        self.assertIn("one path cannot be a file and a directory", r.stderr)
        # An artefact path planted as a link is replaced, never written through.
        (self.crate / "change-requests" / "CR-001.proposal.json").symlink_to(self.crate / "intent.md")
        before = (self.crate / "intent.md").read_text()
        r = self.propose(f"intent.md={draft}")
        self.assertEqual(r.returncode, 2)
        self.assertIn("symbolic link", r.stderr)
        self.assertEqual((self.crate / "intent.md").read_text(), before)

    def test_change_request_needs_an_explicit_open_status(self):
        draft = self.write_cr()
        md = self.crate / "change-requests" / "CR-001.md"
        md.write_text(CR_MD.replace("- **Status:** open\n", ""))
        self.assertIn("is not open", self.propose(f"intent.md={draft}").stderr)
        self.assertIn("is not open", self.tui("CR-001", "reject").stdout)

    def test_proposal_that_turns_on_do278a_must_be_signed(self):
        self.approve("R1"), self.approve("R2")
        self.write_cr()
        draft = self.root / "toml"
        draft.write_text(CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"'))
        self.assertEqual(self.propose(f"open-pdd.toml={draft}").returncode, 0)
        r = self.tui("CR-001", "accept")
        self.assertIn("needs signed approvals", r.stdout)


@unittest.skipUnless(shutil.which("ssh-keygen"), "ssh-keygen not installed")
class LedgerTests(unittest.TestCase):
    """The ledger writes decision files and approvals.json as one unit, and
    re-checks what was confirmed while it holds the crate lock."""

    def setUp(self):
        import importlib.util
        spec = importlib.util.spec_from_file_location("pdd_approve_under_test", APPROVE)
        self.A = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.A)
        self.tmp = tempfile.TemporaryDirectory()
        self.crate = pathlib.Path(self.tmp.name)
        (self.crate / "intent.md").write_text("old\n")
        (self.crate / "approvals.json").write_text('{"approvals": []}\n')

    def tearDown(self):
        self.tmp.cleanup()

    def test_failed_ledger_save_puts_the_decision_files_back(self):
        real = self.A.write_safely

        def failing(path, text):
            if pathlib.Path(path).name == "approvals.json":
                raise OSError("disk full")
            real(path, text)
        self.A.write_safely = failing
        with self.assertRaises(OSError):
            with self.A.ledger(self.crate, {"intent.md": "new\n", "change-requests-note.md": "x\n"}) as d:
                d["approvals"].append({"review": "R1"})
        self.assertEqual((self.crate / "intent.md").read_text(), "old\n")
        self.assertFalse((self.crate / "change-requests-note.md").exists())
        self.assertEqual(json.loads((self.crate / "approvals.json").read_text()), {"approvals": []})

    def test_a_rollback_that_also_fails_names_the_files_left_changed(self):
        real = self.A.write_safely
        calls = []

        def failing(path, text):
            calls.append(pathlib.Path(path).name)
            if len(calls) > 1:  # the disk stays full: every write after the first fails
                raise OSError("disk full")
            real(path, text)
        self.A.write_safely = failing
        with self.assertRaises(OSError) as cm:
            with self.A.ledger(self.crate, {"intent.md": "new\n"}) as d:
                d["approvals"].append({"review": "R1"})
        self.assertIn("could not be put back", str(cm.exception))
        self.assertIn("intent.md", str(cm.exception))
        self.assertEqual(json.loads((self.crate / "approvals.json").read_text()), {"approvals": []})

    def test_check_runs_under_the_lock_and_refusal_writes_nothing(self):
        import fcntl
        seen = []

        def check():
            fd = os.open(self.crate, os.O_RDONLY)
            try:
                with self.assertRaises(BlockingIOError):
                    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                seen.append("locked")
            finally:
                os.close(fd)
            raise self.A.Refuse("intent.md changed after the code was confirmed")
        with self.assertRaises(self.A.Refuse):
            with self.A.ledger(self.crate, {"intent.md": "new\n"}, check) as d:
                d["approvals"].append({"review": "R1"})
        self.assertEqual(seen, ["locked"])
        self.assertEqual((self.crate / "intent.md").read_text(), "old\n")
        # The lock was released.
        fd = os.open(self.crate, os.O_RDONLY)
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        os.close(fd)


@unittest.skipUnless(shutil.which("ssh-keygen"), "ssh-keygen is not installed (needed to sign approvals)")
class SignatureTests(Base):
    def setUp(self):
        super().setUp()
        self.key = self.root / "key"
        run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "rae", "-f", str(self.key)], self.root)
        pub = (self.root / "key.pub").read_text().split()
        (self.root / "pdd").mkdir()
        (self.root / "pdd" / "approvers").write_text(
            f'rae@example.org namespaces="open-pdd-approval" {pub[0]} {pub[1]}\n')
        (self.crate / "open-pdd.toml").write_text(CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"'))

    def verify(self):
        return run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)

    def test_do278a_requires_signed_approvals(self):
        r = self.approve("R1")
        self.assertEqual(r.returncode, 2)
        self.assertIn("must be signed", r.stderr)
        self.assertIn("must be signed", self.tui("R1", f"author={AUTHOR}").stdout)
        code = self.code(self.tui("R1", f"author={AUTHOR}", f"sign={self.key}"))
        ok = self.tui("R1", f"author={AUTHOR}", f"sign={self.key}", f"code={code}")
        self.assertIn("(signed)", ok.stdout, ok.stdout)
        self.assertEqual(self.verify().returncode, 0, self.verify().stdout)
        # Any change to the signed record breaks its signature.
        data = json.loads((self.crate / "approvals.json").read_text())
        data["approvals"][0]["approver"] = "Someone Else"
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("does not verify", v.stdout)

    def test_signer_must_be_the_named_approver(self):
        # The author holds a listed key and tries to sign a record naming someone else as approver.
        pub = (self.root / "key.pub").read_text().split()
        with open(self.root / "pdd" / "approvers", "a") as fh:
            fh.write(f'ari@example.org namespaces="open-pdd-approval" {pub[0]} {pub[1]}\n')
        r = self.tui("R1", f"author={AUTHOR}", f"sign={self.key}", "signer=ari@example.org")
        self.assertIn("must be the approver", r.stdout)
        # A record re-signed by hand under another principal fails verify.
        code = self.code(self.tui("R1", f"author={AUTHOR}", f"sign={self.key}"))
        self.tui("R1", f"author={AUTHOR}", f"sign={self.key}", f"code={code}")
        data = json.loads((self.crate / "approvals.json").read_text())
        rec = data["approvals"][0]
        rec["signer"] = "ari@example.org"
        sys.path.insert(0, str(AGENTS / "tools"))
        import pdd_approve
        msg = self.root / "rec"
        msg.write_bytes(pdd_approve.payload(rec))
        run(["ssh-keygen", "-Y", "sign", "-q", "-f", str(self.key), "-n", "open-pdd-approval", str(msg)], self.root)
        rec["signature"] = (self.root / "rec.sig").read_text()
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("signed by ari@example.org, but the record names rae@example.org", v.stdout)

    def test_unsigned_record_fails_verify_under_do278a(self):
        data = {"approvals": [{"review": "R1", "approver": "Rae", "approver_email": "rae@example.org",
                               "author": "Ari", "author_email": "ari@example.org", "date": "2026-12-12",
                               "files": {"intent.md": hashlib.sha256((self.crate / "intent.md").read_bytes()).hexdigest()}}]}
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("not signed", v.stdout)

    def propose_config_switch(self, to_profile):
        (self.crate / "change-requests").mkdir(exist_ok=True)
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "draft-config.toml"
        draft.write_text(CONFIG.replace('package = "demo"',
                                         f'package = "demo"\nprofile = "{to_profile}"'))
        return run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001",
                    f"open-pdd.toml={draft}", "--author", AUTHOR],
                   self.root, env={"CLAUDECODE": "1"})

    def test_switch_to_a_signed_profile_with_unsigned_history_is_refused_at_accept(self):
        # A generic crate with an unsigned approval in force cannot switch
        # profiles: the approvals check would then reject the old record
        # for ever, and re-approving cannot clear it. The proposal may be
        # drafted, but accepting it is refused before anything is applied,
        # with or without a signing key.
        (self.crate / "open-pdd.toml").write_text(CONFIG)
        self.assertEqual(self.approve("R1").returncode, 0)
        r = self.propose_config_switch("ed-153")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("needs signed approvals", self.tui("CR-001", "accept").stdout)
        refused = self.tui("CR-001", "accept", f"sign={self.key}")
        self.assertIn("fresh approvals.json", refused.stdout)
        self.assertIn("RESULT: NOTHING RECORDED", refused.stdout)
        self.assertNotIn("ed-153", (self.crate / "open-pdd.toml").read_text())
        self.assertIn("- **Status:** open", (self.crate / "change-requests" / "CR-001.md").read_text())

    def test_unsigned_history_recorded_after_the_preview_still_refuses_at_apply(self):
        # The switch check runs again inside the ledger lock: an unsigned
        # approval recorded between the preview and the confirmed run is
        # caught before anything is applied.
        (self.crate / "open-pdd.toml").write_text(CONFIG)
        self.assertEqual(self.propose_config_switch("ed-153").returncode, 0)
        prev = self.tui("CR-001", "accept", f"sign={self.key}")
        code = self.code(prev)
        self.assertEqual(self.approve("R1").returncode, 0)
        refused = self.tui("CR-001", "accept", f"sign={self.key}", f"code={code}")
        self.assertIn("fresh approvals.json", refused.stdout)
        self.assertIn("RESULT: NOTHING RECORDED", refused.stdout)
        self.assertNotIn("ed-153", (self.crate / "open-pdd.toml").read_text())

    def test_switch_to_a_signed_profile_without_history_is_allowed(self):
        (self.crate / "open-pdd.toml").write_text(CONFIG)
        r = self.propose_config_switch("ed-153")
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_signed_to_signed_switch_with_unsigned_history_is_allowed(self):
        # Born-signed enforcement is unchanged: the refusal is only for
        # crossing from unsigned history into a signed profile.
        data = {"approvals": [{"review": "R1", "approver": "Rae", "approver_email": "rae@example.org",
                               "author": "Ari", "author_email": "ari@example.org", "date": "2026-12-12",
                               "files": {"intent.md": hashlib.sha256((self.crate / "intent.md").read_bytes()).hexdigest()}}]}
        (self.crate / "approvals.json").write_text(json.dumps(data))
        r = self.propose_config_switch("ed-153")
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_unlisted_key_does_not_verify(self):
        other = self.root / "other"
        run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(other)], self.root)
        code = self.code(self.tui("R1", f"author={AUTHOR}", f"sign={other}"))
        r = self.tui("R1", f"author={AUTHOR}", f"sign={other}", f"code={code}")
        # Checked before anything is saved: an unusable signature records nothing.
        self.assertIn("would not pass the approvals check", r.stdout)
        self.assertFalse((self.crate / "approvals.json").exists())


class TuiGuardAndAdapterTests(Base):
    def test_agent_shell_may_not_record(self):
        for cmd in ("python3 agents/tools/pdd_approve.py tui examples/demo R1 code=x",
                    "python3 'agents/tools/pdd_approve.py' tui examples/demo CR-001 accept",
                    "cd agents/tools && python3 -c 'import pdd_approve; pdd_approve.cmd_tui([])'",
                    "python3 -c \"from pdd_approve import cmd_tui\"",
                    "python3 -c \"import runpy; runpy.run_path('agents/tools/pdd_approve.py')\""):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        for cmd in ("python3 agents/tools/pdd_approve.py status examples/demo",
                    "python3 agents/tools/pdd_approve.py verify examples/demo",
                    "cat agents/tools/pdd_approve.py",
                    "python3 agents/tools/pdd_change.py propose examples/demo CR-001 intent.md=/tmp/d --author 'A <a@b.org>'"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 0, cmd)

    def test_model_may_not_invoke_the_human_only_command(self):
        for name in ("pdd-approve", "/pdd-approve", "open-pdd:pdd-approve"):
            ev = {"tool_name": "Skill", "tool_input": {"skill": name, "args": "examples/demo R1"}, "cwd": str(self.root)}
            r = run([sys.executable, str(GUARD), "--claude"], self.root, json.dumps(ev))
            self.assertEqual(r.returncode, 2, name)
            self.assertIn("for people only", r.stderr)
        r = self.guard("skill", {"name": "pdd-approve"})
        self.assertEqual(r.returncode, 2)
        ev = {"tool_name": "Skill", "tool_input": {"skill": "pdd-status"}, "cwd": str(self.root)}
        self.assertEqual(run([sys.executable, str(GUARD), "--claude"], self.root, json.dumps(ev)).returncode, 0)

    def test_adapters_run_the_tool_only_from_the_persons_command(self):
        sys.path.insert(0, str(AGENTS.parent / "scripts"))
        import pdd_agents
        files = pdd_agents.render(AGENTS.parent)
        skill = files[".claude/skills/pdd-approve/SKILL.md"]
        fm = skill.split("---")[1]
        self.assertIn("disable-model-invocation: true", fm)
        self.assertIn('allowed-tools: "Bash(python3 agents/tools/pdd_approve.py tui*)"', fm)
        block = "\n!`python3 agents/tools/pdd_approve.py tui $ARGUMENTS`\n"
        self.assertIn(block, skill)
        self.assertIn(block, files[".opencode/commands/pdd-approve.md"])
        # OpenCode runs any `!` followed by a backquoted span in a command
        # (its pattern is /!`([^`]+)`/g, anywhere in the text), so no other
        # command may contain one, even in prose such as `verus!`.
        for other, text in files.items():
            if "pdd-approve" not in other and (other.startswith(".opencode/commands/") or "/skills/" in other):
                self.assertNotIn("!`", text, other)
        settings = json.loads(files[".claude/settings.json"])
        self.assertIn("Skill", settings["hooks"]["PreToolUse"][-1]["matcher"].split("|"))
        perm = json.loads(pdd_agents.merge_opencode(self.root / "none.json"))["permission"]
        self.assertEqual(perm["bash"]["*pdd_approve.py tui*"], "deny")
        self.assertEqual(perm["skill"]["pdd-approve"], "deny")
        # Accepted change requests are applied by /pdd-approve, not by hand.
        cr_step = files[".claude/skills/pdd-change-request/SKILL.md"]
        self.assertIn("pdd_change.py propose", cr_step)
        self.assertIn("Nobody edits the locked file by hand", cr_step)
        self.assertNotIn("a person edits the locked file", cr_step)
        # Installed elsewhere, the command points at the copied tools.
        other = pdd_agents.render(self.root)
        self.assertIn("!`python3 pdd/agent/tools/pdd_approve.py tui $ARGUMENTS`",
                      other[".claude/skills/pdd-approve/SKILL.md"])


class ProfileDataTests(unittest.TestCase):
    """pdd_approve.py's list of profiles needing signed approvals matches the
    profile data the CLI is built from."""

    def test_signed_profiles_match_the_profile_files(self):
        import tomllib
        tools = str(AGENTS / "tools")
        if tools not in sys.path:
            sys.path.insert(0, tools)
        import pdd_approve
        profiles = AGENTS.parent / "crates" / "open-pdd" / "profiles"
        want = set()
        for f in profiles.glob("*.toml"):
            meta = tomllib.loads(f.read_text())["profile"]
            if meta.get("signed_approvals"):
                want.add(meta["id"])
        self.assertTrue(want)
        self.assertEqual(set(pdd_approve.SIGNED_PROFILES), want)

    def test_independent_profiles_match_the_profile_files(self):
        import tomllib
        tools = str(AGENTS / "tools")
        if tools not in sys.path:
            sys.path.insert(0, tools)
        import pdd_approve
        profiles = AGENTS.parent / "crates" / "open-pdd" / "profiles"
        want = set()
        for f in profiles.glob("*.toml"):
            data = tomllib.loads(f.read_text())
            if any(level.get("independent_reviews") for level in data.get("level", [])):
                want.add(data["profile"]["id"])
        self.assertTrue(want)
        self.assertEqual(set(pdd_approve.INDEPENDENT_PROFILES), want)


class SelfApprovalTests(Base):
    """Independence is a profile setting: the generic profile lets a person
    approve their own work, and the record says so."""

    SAME = "Sam Solo <sam@example.org>"

    def verify(self):
        return run([sys.executable, str(APPROVE), "verify", "examples/demo"], self.root)

    def test_generic_profile_records_self_approval(self):
        r = self.approve("R1", approver=self.SAME, author=self.SAME)
        self.assertEqual(r.returncode, 0, r.stderr)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertTrue(rec["self_approved"])
        v = self.verify()
        self.assertEqual(v.returncode, 0, v.stdout)
        self.assertIn("SELF-APPROVED", v.stdout)

    def test_independent_approval_is_not_marked(self):
        self.assertEqual(self.approve("R1").returncode, 0)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertNotIn("self_approved", rec)
        self.assertNotIn("SELF-APPROVED", self.verify().stdout)

    def test_tui_records_self_approval_under_generic(self):
        code = self.code(self.tui("R1", "author=Rae <rae@example.org>"))
        r = self.tui("R1", "author=Rae <rae@example.org>", f"code={code}")
        self.assertNotIn("NOTHING RECORDED", r.stdout)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertTrue(rec["self_approved"])

    def test_unmarked_same_person_record_fails_verify(self):
        self.approve("R1", approver=self.SAME, author=self.SAME)
        data = json.loads((self.crate / "approvals.json").read_text())
        data["approvals"][0].pop("self_approved")
        (self.crate / "approvals.json").write_text(json.dumps(data))
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("not marked self_approved", v.stdout)

    def test_standards_profile_refuses_self_approval(self):
        (self.crate / "open-pdd.toml").write_text(
            CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"'))
        r = self.approve("R1", approver=self.SAME, author=self.SAME)
        self.assertEqual(r.returncode, 2)
        self.assertIn("do-278a", r.stderr)

    def test_self_approval_fails_verify_once_independence_is_required(self):
        self.approve("R1", approver=self.SAME, author=self.SAME)
        self.require_independence()
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("independent approvals are required", v.stdout)


if __name__ == "__main__":
    unittest.main()
