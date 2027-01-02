"""Tests for code review R7, the combined first approval, and the honest gate summary.

Run: python3 -m unittest discover -s agents/tests
"""

import json
import pathlib
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import test_agent_tools as T  # noqa: E402

sys.path.insert(0, str(T.AGENTS / "tools"))
import pdd_approve  # noqa: E402
import pdd_gates  # noqa: E402

ROOT = T.AGENTS.parent
ME = {"CLAUDECODE": "1"}
WHO = [f"approver={T.REVIEWER}", f"author={T.AUTHOR}"]


class ReviewTests(T.Base):
    def setUp(self):
        super().setUp()
        # A stand-in for the CLI, so locking can be observed without a build.
        self.cli = self.root / "fake-open-pdd"
        self.cli.write_text(f"#!{sys.executable}\nimport pathlib, sys\n"
                            "pathlib.Path(sys.argv[2], 'locked').write_text('x')\n")
        self.cli.chmod(0o755)
        (self.crate / "src" / "verified.rs").write_text("use vstd::prelude::*;\nverus! { fn double() {} }\n")
        (self.crate / "src" / "shell.rs").write_text("// not in verus! {}\nfn read() {}\n")
        (self.crate / "tests").mkdir(exist_ok=True)
        (self.crate / "tests" / "compiled.rs").write_text("#[test]\nfn dem01_x() {}\n")

    def tui(self, *args):
        return T.run([sys.executable, str(T.APPROVE), "tui", "examples/demo", *args], self.root,
                     env={"OPEN_PDD": str(self.cli), **ME}).stdout

    def record(self, *args):
        out = self.tui(*args)
        code = out.split("code=")[1].split()[0]
        return self.tui(*args, f"code={code}")

    def verify(self, *flags):
        r = T.run([sys.executable, str(T.APPROVE), "verify", "examples/demo", *flags], self.root)
        return r.returncode, r.stdout

    def test_r7_covers_what_no_prover_checks_and_goes_out_of_date(self):
        out = self.tui("R7", *WHO)
        self.assertIn("src/shell.rs  2 lines", out)
        self.assertIn("tests/compiled.rs", out)
        self.assertNotIn("src/verified.rs", out)
        self.assertIn("RESULT: RECORDED", self.record("R7", *WHO))
        data = json.loads((self.crate / "approvals.json").read_text())
        self.assertEqual(data["approvals"], [])
        self.assertEqual(sorted(data["code_reviews"][0]["files"]), ["src/shell.rs", "tests/compiled.rs"])
        self.assertNotIn("out of date", self.verify()[1])
        # The reviewed file is not locked, but a change to it is not hidden.
        (self.crate / "src" / "shell.rs").write_text("fn read() { panic!() }\n")
        code, out = self.verify()
        self.assertEqual(code, 1)
        self.assertIn("out of date: src/shell.rs", out)
        self.record("R7", *WHO)
        self.assertNotIn("out of date", self.verify()[1])
        # So is a file added later.
        (self.crate / "src" / "extra.rs").write_text("fn x() {}\n")
        self.assertIn("out of date: src/extra.rs", self.verify()[1])

    def test_r7_is_a_note_until_it_is_required(self):
        self.assertIn("RESULT: RECORDED", self.record("R1", *WHO))
        self.assertNotIn("no R7", self.verify()[1])
        self.assertIn("no R7 code review recorded", self.verify("--require-code-review")[1])

    def test_r7_needs_independence_where_reviews_do(self):
        (self.root / "pdd-agent.json").write_text('{"require_independent_approvals": true}')
        self.assertIn("must be someone else", self.tui("R7", f"approver={T.AUTHOR}", f"author={T.AUTHOR}"))

    def test_r7_scope_matches_the_cli(self):
        cli = next((p for p in (ROOT / "target/debug/open-pdd", ROOT / "target/release/open-pdd") if p.exists()), None)
        if cli is None:
            self.skipTest("open-pdd is not built")
        # An example is one crate, or a folder of them (control-grant).
        found = [p for g in ("*", "*/*") for p in (ROOT / "examples").glob(f"{g}/open-pdd.toml")]
        self.assertGreaterEqual(len(found), 7)
        for crate in sorted(p.parent for p in found):
            out = pathlib.Path(self.root / f"{crate.name}.json")
            subprocess.run([str(cli), "--config", str(crate), "receipt", "--out", str(self.root / "r.md"),
                            "--json", str(out)], check=True, capture_output=True)
            self.assertEqual(json.loads(out.read_text())["code_review"]["files"],
                             pdd_approve.code_review_files(crate), crate.name)

    def test_all_approves_the_three_reviews_once(self):
        (self.crate / "trusted.md").write_text("# Register\n\n### TCB-01\n- **Sign-off:** _pending_\n")
        out = self.tui("ALL", *WHO)
        for f in ("intent.md", "src/spec.rs", "open-pdd.toml", "trusted.md"):
            self.assertIn(f"  {f}  sha256", out)
        out = self.record("ALL", *WHO)
        self.assertIn("RESULT: RECORDED", out)
        data = json.loads((self.crate / "approvals.json").read_text())
        self.assertEqual([r["review"] for r in data["approvals"]], ["R1", "R2", "R3"])
        self.assertTrue((self.crate / "locked").exists())
        self.assertIn("only for the first approval", self.tui("ALL", *WHO))

    def test_all_is_not_for_a_standards_profile(self):
        p = self.crate / "open-pdd.toml"
        p.write_text(p.read_text().replace('name = "demo"',
                                           'name = "demo"\nprofile = "do-278a"\nassurance_level = "AL3"'))
        self.assertIn("NOTHING RECORDED", self.tui("ALL", *WHO))
        self.assertFalse((self.crate / "approvals.json").exists())

    def test_r2_covers_every_configured_spec_file(self):
        p = self.crate / "open-pdd.toml"
        p.write_text(p.read_text() + '\n[sources]\nspec = ["src/spec.rs", "src/spec_proofs.rs"]\n')
        (self.crate / "src" / "spec_proofs.rs").write_text("verus! {}\n")
        self.record("R1", *WHO)
        self.assertIn("src/spec_proofs.rs  sha256", self.tui("R2", *WHO))

    def test_a_gate_that_did_not_run_is_not_a_pass(self):
        self.assertEqual(pdd_gates.overall(["passed", "passed"]), "pass")
        self.assertEqual(pdd_gates.overall(["passed", "skipped"]), "incomplete")
        self.assertEqual(pdd_gates.overall(["skipped", "FAILED"]), "fail")
        self.assertEqual(pdd_gates.overall([]), "incomplete")
        self.assertEqual(pdd_gates.skip_why("x\n  SKIP  coverage      not configured\n"), "not configured")
        self.assertIsNone(pdd_gates.skip_why("  FAIL  test  1 failed\n  SKIP  coverage  quoted\n"))

    def test_a_gate_that_is_not_configured_is_skipped_not_failed(self):
        # The real CLI exits 1 here, because it checked nothing.
        cli = pdd_gates.find_cli(ROOT)
        if cli is None:
            self.skipTest("open-pdd CLI not available")
        for flags in ([], ["--json"]):
            r = T.run([sys.executable, str(T.AGENTS / "tools" / "pdd_gates.py"), "examples/transition-level",
                       "trace", "coverage", "mutate-tested", *flags], ROOT, env={"OPEN_PDD": cli[0]})
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertNotIn("FAILED", r.stdout)
            self.assertIn("incomplete" if flags else "INCOMPLETE", r.stdout)
