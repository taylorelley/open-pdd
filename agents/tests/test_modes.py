"""Tests for the two modes: human (people decide) and autonomous (the agent does).

Run: python3 -m unittest discover -s agents/tests
"""

import hashlib
import json
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import test_agent_tools as T  # noqa: E402

AUTO = T.AGENTS / "tools" / "pdd_auto.py"
CHANGE = T.AGENTS / "tools" / "pdd_change.py"
INSTALL = T.AGENTS.parent / "scripts" / "pdd_agents.py"
REGISTER = ("# Trusted register\n\n### TCB-01 Parser\n- **What:** parsing.\n- **Covers:** DEM-01\n"
            "- **Sign-off:** _pending_\n")
CR = ("# CR-001: reword\n\n- **Status:** open\n\n## Decision\n\n| Decision | By | Date | Notes |\n"
      "|---|---|---|---|\n| | | | |\n")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class ModeTests(T.Base):
    def setUp(self):
        super().setUp()
        # A stand-in for the CLI, so locking can be observed without a build.
        self.cli = self.root / "fake-open-pdd"
        self.cli.write_text(f"#!{sys.executable}\nimport pathlib, sys\n"
                            "pathlib.Path(sys.argv[2], 'locked').write_text('x')\n")
        self.cli.chmod(0o755)

    def mode(self, **conf):
        (self.root / "pdd-agent.json").write_text(json.dumps(conf))

    def auto(self, *args, reason="checked against the request"):
        return T.run([sys.executable, str(AUTO), "examples/demo", *args, "--reason", reason], self.root,
                     env={"CLAUDECODE": "1", "OPEN_PDD": str(self.cli)})

    def verify(self):
        return T.run([sys.executable, str(T.APPROVE), "verify", "examples/demo"], self.root)

    def data(self):
        return json.loads((self.crate / "approvals.json").read_text())

    def ok(self, r):
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return r

    def refused(self, r, why):
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn(why, r.stdout + r.stderr)

    def through_r3(self):
        self.mode(mode="autonomous")
        self.ok(self.auto("R1"))
        (self.crate / "spec-review.md").write_text("# Review pack\n")
        self.ok(self.auto("R2"))
        (self.crate / "trusted.md").write_text(REGISTER)
        self.ok(self.auto("TCB-01"))
        self.ok(self.auto("R3"))

    def test_human_mode_is_the_default_and_refuses(self):
        self.refused(self.auto("R1"), "a person decides")
        self.mode(mode="human")
        self.refused(self.auto("R1"), "a person decides")
        self.assertFalse((self.crate / "approvals.json").exists())

    def test_unknown_mode_is_an_error(self):
        self.mode(mode="yolo")
        self.refused(self.auto("R1"), "must be one of")

    def test_whole_loop_without_a_person(self):
        self.through_r3()
        self.assertTrue((self.crate / "locked").exists())  # R3 wrote the lock
        for rec in self.data()["approvals"] + self.data()["signoffs"]:
            self.assertTrue(rec["autonomous"])
            self.assertEqual(rec["approver"], "Claude Code (autonomous agent)")
            self.assertNotIn("approver_email", rec)
            self.assertEqual(rec["note"], "checked against the request")
        v = self.ok(self.verify())
        self.assertIn("no person has reviewed", v.stdout)

    def test_order_is_enforced(self):
        self.mode(mode="autonomous")
        self.refused(self.auto("R2"), "R1 first")
        self.ok(self.auto("R1"))
        self.refused(self.auto("R2"), "spec-review.md")
        (self.crate / "spec-review.md").write_text("x")
        spec = self.crate / "src" / "spec.rs"
        spec.write_text(T.SPEC_RS.replace("proof fn sat_double", "proof fn other"))
        self.refused(self.auto("R2"), "pdd_spec.py check fails")
        spec.write_text(T.SPEC_RS)
        self.ok(self.auto("R2"))
        (self.crate / "trusted.md").write_text(REGISTER)
        self.refused(self.auto("R3"), "TCB-01 not signed off")

    def test_standards_profile_and_signing_keep_a_person(self):
        cfg = self.crate / "open-pdd.toml"
        cfg.write_text(T.CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"'))
        self.mode(mode="autonomous")
        self.refused(self.auto("R1"), "do-278a")
        cfg.write_text(T.CONFIG)
        for key in ("require_signed_approvals", "require_independent_approvals"):
            self.mode(mode="autonomous", **{key: True})
            self.refused(self.auto("R1"), key)

    def test_one_crate_can_be_autonomous(self):
        self.mode(mode="human", autonomous_crates=["examples/other"])
        self.refused(self.auto("R1"), "a person decides")
        self.mode(mode="human", autonomous_crates=["examples/demo"])
        self.ok(self.auto("R1"))

    def test_back_to_human_mode_needs_a_persons_review(self):
        self.through_r3()
        self.mode(mode="human")
        v = self.verify()
        self.assertEqual(v.returncode, 1)
        self.assertIn("approved only by an agent", v.stdout)
        # A person reviews the files as they stand; nothing has to be redone.
        for target in ("R1", "R2", "TCB-01"):
            author = f"author={T.AUTHOR}"
            code = self.code(self.tui(target, author))
            self.assertIn("RESULT: RECORDED", self.tui(target, author, f"code={code}",
                                                       env={"OPEN_PDD": str(self.cli)}).stdout)
        self.ok(self.verify())

    def test_change_request_is_decided_by_the_agent(self):
        self.through_r3()
        (self.crate / "change-requests").mkdir()
        cr = self.crate / "change-requests" / "CR-001.md"
        cr.write_text(CR)
        draft = self.root / "draft.md"
        draft.write_text(T.INTENT.replace("at most 100", "no more than 100"))
        propose = [sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", f"intent.md={draft}"]
        self.mode(mode="human")
        self.refused(T.run(propose, self.root), "--author")
        self.mode(mode="autonomous")
        self.ok(T.run(propose, self.root))
        self.ok(self.auto("CR-001", "accept", reason="clearer wording"))
        self.assertIn("no more than 100", (self.crate / "intent.md").read_text())
        self.assertIn("clearer wording", cr.read_text())
        self.assertTrue(self.data()["decisions"][0]["autonomous"])
        self.ok(self.verify())

    def test_change_request_cannot_adopt_a_standards_profile(self):
        self.through_r3()
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR)
        draft = self.root / "draft.toml"
        draft.write_text(T.CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"'))
        self.ok(T.run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001",
                       f"open-pdd.toml={draft}"], self.root))
        self.refused(self.auto("CR-001", "accept"), "a person decides CR-001")

    def propose(self, **files):
        """Stage CR-001 with the given drafts (path with / as __) in autonomous mode."""
        (self.crate / "change-requests").mkdir(exist_ok=True)
        (self.crate / "change-requests" / "CR-001.md").write_text(CR)
        args = []
        for n, (f, text) in enumerate(files.items()):
            draft = self.root / f"draft{n}"
            draft.write_text(text)
            args.append(f"{f}={draft}")
        return self.ok(T.run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", *args], self.root))

    def test_change_request_is_held_to_the_review_checks(self):
        self.through_r3()
        self.propose(**{"src/spec.rs": "pub fn incomplete() {}\n"})
        self.refused(self.auto("CR-001", "accept"), "fails with the proposal applied")
        self.assertEqual((self.crate / "src/spec.rs").read_text(), T.SPEC_RS)
        self.propose(**{"src/spec.rs": T.SPEC_RS.replace("The answer: twice", "The result: twice")})
        self.ok(self.auto("CR-001", "accept"))
        self.ok(self.verify())

    def test_change_request_check_covers_configured_spec_files(self):
        (self.crate / "src" / "more.rs").write_text("// more\n")
        (self.crate.parent / "shared.rs").write_text("// shared\n")
        (self.crate / "open-pdd.toml").write_text(
            T.CONFIG + '\n[sources]\nspec = ["src/spec.rs", "./src/more.rs", "../shared.rs"]\n')
        self.through_r3()
        (self.crate / "pdd.lock").write_text(f"{sha(self.crate / 'src/more.rs')}  src/more.rs\n")
        self.propose(**{"src/more.rs": "pub fn incomplete() {}\n"})
        self.refused(self.auto("CR-001", "accept"), "fails with the proposal applied")
        self.assertEqual((self.crate / "src/more.rs").read_text(), "// more\n")
        self.propose(**{"src/more.rs": "// reworded\n"})
        self.ok(self.auto("CR-001", "accept"))
        # A change to the default spec file is checked with the other spec files in place.
        (self.crate / "pdd.lock").write_text(f"{sha(self.crate / 'src/more.rs')}  src/more.rs\n")
        self.propose(**{"src/spec.rs": T.SPEC_RS.replace("The answer: twice", "The result: twice")})
        self.ok(self.auto("CR-001", "accept"))

    def test_change_request_may_not_change_the_mode(self):
        self.through_r3()
        self.propose(**{"pdd-agent.json": '{"mode": "autonomous"}'})
        self.refused(self.auto("CR-001", "accept"), "sets who decides")
        self.ok(self.auto("CR-001", "reject"))

    def test_change_to_a_file_only_the_lock_lists_needs_a_person_later(self):
        self.through_r3()
        shell = self.crate / "src" / "shell.rs"
        shell.write_text("// shell\n")
        digest = sha(shell)
        (self.crate / "pdd.lock").write_text(f"{digest}  src/shell.rs\n")
        self.propose(**{"src/shell.rs": "// changed\n"})
        self.ok(self.auto("CR-001", "accept"))
        # The stand-in CLI does not rewrite the lock.
        digest = sha(shell)
        (self.crate / "pdd.lock").write_text(f"{digest}  src/shell.rs\n")
        self.mode(mode="human")
        self.assertIn("R3 src/shell.rs", self.verify().stdout)
        for target in ("R1", "R2", "TCB-01", "R3"):
            args = [target, f"author={T.AUTHOR}"]
            r = self.tui(*args)
            if target == "R3":
                self.assertIn("src/shell.rs", r.stdout)
            self.tui(*args, f"code={self.code(r)}", env={"OPEN_PDD": str(self.cli)})
        self.ok(self.verify())

    def test_signed_self_approvals_block_a_switch_to_a_standards_profile(self):
        sys.path.insert(0, str(AUTO.parent))
        import pdd_approve as A
        rec = {"review": "R1", "approver": "Ari", "files": {"intent.md": "0"}, "signature": "x",
               "self_approved": True}
        (self.crate / "approvals.json").write_text(json.dumps({"approvals": [rec]}))
        cfg = T.CONFIG.replace('package = "demo"', 'package = "demo"\nprofile = "do-278a"')
        self.assertIn("self-approved", A.signed_switch_problem(self.crate, cfg) or "")

    def test_autonomous_record_may_not_name_a_person(self):
        self.mode(mode="autonomous")
        self.ok(self.auto("R1"))
        data = self.data()
        data["approvals"][0]["approver_email"] = "rae@example.org"
        (self.crate / "approvals.json").write_text(json.dumps(data))
        self.assertIn("carries a person's email", self.verify().stdout)

    def test_guard_holds_in_autonomous_mode(self):
        self.through_r3()
        for cmd in ("python3 scripts/pdd_agents.py install . --mode autonomous", "echo x > pdd-agent.json",
                    "echo x > examples/demo/approvals.json", "sed -i s/a/b/ examples/demo/src/spec.rs"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        for cmd in ("python3 scripts/pdd_agents.py install . \\\n --mode autonomous",
                    "bash <<'EOF'\npython3 scripts/pdd_agents.py install . --mode autonomous\nEOF"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        r = self.guard("bash", {"command": "python3 agents/tools/pdd_auto.py examples/demo R1 --reason 'approve it'"})
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_installer_sets_the_mode_and_keeps_the_rest(self):
        target = self.root / "proj"
        target.mkdir()
        cfg = target / "pdd-agent.json"
        self.ok(T.run([sys.executable, str(INSTALL), "install", str(target)], self.root))
        self.assertEqual(json.loads(cfg.read_text())["mode"], "human")
        cfg.write_text(json.dumps({**json.loads(cfg.read_text()), "custom": 1}))
        self.ok(T.run([sys.executable, str(INSTALL), "install", str(target), "--mode", "autonomous"], self.root))
        conf = json.loads(cfg.read_text())
        self.assertEqual((conf["mode"], conf["custom"]), ("autonomous", 1))
        self.assertTrue((target / "pdd/agent/tools/pdd_auto.py").exists())
        r = T.run([sys.executable, str(INSTALL), "install", str(target), "--mode", "both"], self.root)
        self.assertEqual(r.returncode, 2)

    def test_panel_shows_the_mode(self):
        self.through_r3()
        panel = [sys.executable, str(T.AGENTS / "tools" / "pdd_panel.py"), "status", "examples/demo", "--json"]
        for mode, who in (("autonomous", "agent"), ("human", "person")):
            self.mode(mode=mode)
            c = json.loads(self.ok(T.run(panel, self.root)).stdout)["crates"][0]
            self.assertEqual(c["mode"], mode)
            self.assertEqual(c["reviews"][0]["state"], "agent-approved")
            self.assertEqual(c["stage"]["who"], who, c["stage"])
            people = [a for a in c["actions"] if a.get("human_only")]
            self.assertTrue(people)
            self.assertEqual(all(a.get("optional") for a in people), mode == "autonomous")
        # A simulated record for one file does not hide the agent's for another.
        data = self.data()
        data["approvals"].append({"review": "R2", "approver": "Stand-in", "date": "2026-01-01", "simulated": True,
                                  "files": {"open-pdd.toml": sha(self.crate / "open-pdd.toml")}})
        (self.crate / "approvals.json").write_text(json.dumps(data))
        c = json.loads(self.ok(T.run(panel, self.root)).stdout)["crates"][0]
        self.assertEqual(c["reviews"][1]["state"], "agent-approved")


if __name__ == "__main__":
    unittest.main()
