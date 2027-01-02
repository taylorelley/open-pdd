"""Tests for the TUI panels' agent-neutral core (pdd_panel.py) and the panel adapters.

Run: python3 -m unittest discover -s agents/tests

The Claude Code mod has its own UI tests (hooks/panel.test.tsx), run with
`claude plugin test .claude/skills/pdd-panel` where Claude Code is installed.
The OpenCode plugin was checked by hand in OpenCode 1.19.6 and 2.5.1
(docs/agents.md section 3.4); here its source is checked for the rules that
keep approval a person's act.
"""

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest
from unittest import mock

from test_agent_tools import AGENTS, APPROVE, AUTHOR, CHANGE, CR_MD, INTENT, REVIEWER, Base, run

PANEL = AGENTS / "tools" / "pdd_panel.py"
ROOT = AGENTS.parent


sys.path.insert(0, str(PANEL.parent))
import pdd_panel  # noqa: E402


class PanelTests(Base):
    def status(self, *args):
        r = run([sys.executable, str(PANEL), "status", "examples/demo", "--json", *args], self.root)
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout)["crates"][0]

    def test_stage_follows_the_workflow(self):
        c = self.status()
        self.assertEqual(c["stage"]["id"], "R1")
        self.assertEqual(c["stage"]["who"], "person")
        self.assertEqual([r["state"] for r in c["reviews"]], ["pending", "pending", "not started"])
        self.assertEqual(c["requirements"], [{"id": "DEM-01", "title": "Double the input if it is at most 100, "
                                              "otherwise reject it.", "evidence": "missing"}])
        ids = [a["id"] for a in c["actions"]]
        self.assertIn("approve:R1", ids)
        approve = next(a for a in c["actions"] if a["id"] == "approve:R1")
        self.assertEqual((approve["human_only"], approve["tui"]), (True, ["examples/demo", "R1"]))

        (self.crate / "intent.md").write_text(INTENT + "\n## 4. Open questions\n\n1. How big?\n")
        self.assertEqual(self.status()["stage"]["id"], "1")
        (self.crate / "intent.md").write_text(INTENT)

        self.assertEqual(self.approve("R1").returncode, 0)
        c = self.status()
        self.assertEqual(c["reviews"][0]["state"], "approved")
        self.assertEqual(c["reviews"][0]["files"][0]["approver"], "Rae Reviewer")
        self.assertEqual(c["stage"]["id"], "2a")
        (self.crate / "spec-review.md").write_text("# review\n")
        self.assertEqual(self.status()["stage"]["id"], "R2")

        # An approved file that changes blocks the crate.
        (self.crate / "intent.md").write_text(INTENT + "\nlate edit\n")
        c = self.status()
        self.assertEqual((c["stage"]["id"], c["stage"]["blocked"]), ("blocked", True))
        self.assertTrue(any("changed since its R1 approval" in p for p in c["problems"]))

    def test_a_protocol_design_is_a_stage_only_when_the_intent_needs_one(self):
        for says, stage in (("not needed, because one part", "2a"), ("needed, because two parts act together", "1d")):
            (self.crate / "intent.md").write_text(INTENT + f"\nProtocol design: {says}.\n")
            self.assertEqual(self.approve("R1").returncode, 0)
            self.assertEqual(self.status()["stage"]["id"], stage)
            (self.crate / "approvals.json").unlink()
        self.assertEqual(self.approve("R1").returncode, 0)
        (self.crate / "design.qnt").write_text("module m {}\n")
        with (self.crate / "open-pdd.toml").open("a") as f:
            f.write('\n[[design.check]]\nfile = "design.qnt"\nmain = "m"\nmethod = "tlc"\ninvariants = ["safe"]\n')
        c = self.status()
        self.assertEqual(c["stage"]["id"], "2a")
        # R2 covers the design with the spec.
        self.assertEqual(self.approve("R2").returncode, 0)
        r2 = next(r for r in self.status()["reviews"] if r["review"] == "R2")
        self.assertIn("design.qnt", str(r2["files"]))

    def test_every_stage_says_what_to_type(self):
        r = run([sys.executable, str(PANEL), "status", "examples/demo"], self.root)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("requirements \u25cf", r.stdout)
        self.assertIn("Next: Read the", r.stdout)
        self.assertIn('/pdd-approve examples/demo R1 author="Name <email>"', r.stdout)
        self.assertNotIn("recorded, but the crate has moved past", r.stdout)
        # A project without the agent tools is told the command it has.
        st = {"id": "R1", "who": "person", "next": ""}
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ, OPEN_PDD_EMBEDDED="1"):
            self.assertEqual(pdd_panel.command(st, "a", pathlib.Path(d), True, []), "open-pdd lock a")

    def test_results_of_open_pdd_check_count_until_a_file_changes(self):
        cfg = tomllib.loads((self.crate / "open-pdd.toml").read_text())
        d = pdd_panel.results_dir(self.crate, cfg)
        d.mkdir(parents=True, exist_ok=True)
        (d / "test.json").write_text(json.dumps({"gate": "test", "status": "pass", "summary": "4 passed"}))
        later = time.time() + 5
        os.utime(d / "test.json", (later, later))
        self.assertEqual(pdd_panel.gate_status(pdd_panel.gate_results(self.crate, cfg), "test"), "passed")
        os.utime(self.crate / "intent.md", (later + 5, later + 5))
        self.assertIsNone(pdd_panel.gate_status(pdd_panel.gate_results(self.crate, cfg), "test"))

    def kept(self, gate, at):
        """A panel's kept result of `gate`, from a run at `at`."""
        cfg = tomllib.loads((self.crate / "open-pdd.toml").read_text())
        d = pdd_panel.results_dir(self.crate, cfg)
        d.mkdir(parents=True, exist_ok=True)
        pdd_panel.merge_cache(self.crate, cfg, d, {
            "ran_at": pdd_panel.datetime.datetime.fromtimestamp(at).astimezone().isoformat(timespec="seconds"),
            "gates": [{"gate": gate, "status": "passed", "started": at, "ended": at}]})
        return cfg, d

    def test_a_panel_run_of_one_gate_does_not_hide_a_check_of_another(self):
        now = time.time()
        cfg, d = self.kept("verify", now + 5)
        (d / "verify.json").write_text(json.dumps({"gate": "verify", "status": "fail", "summary": "newer"}))
        os.utime(d / "verify.json", (now + 10, now + 10))
        self.kept("spec", now + 15)
        got = pdd_panel.gate_results(self.crate, cfg)
        self.assertEqual(pdd_panel.gate_status(got, "verify"), "FAILED")
        self.assertEqual(pdd_panel.gate_status(got, "spec"), "passed")

    def test_a_kept_panel_result_counts_until_a_file_changes(self):
        now = time.time()
        cfg, _ = self.kept("verify", now + 5)
        self.assertEqual(pdd_panel.gate_status(pdd_panel.gate_results(self.crate, cfg), "verify"), "passed")
        os.utime(self.crate / "src" / "spec.rs", (now + 10, now + 10))
        self.assertIsNone(pdd_panel.gate_results(self.crate, cfg))
        self.assertIn("passed", pdd_panel.show(self.crate, self.root, "gate:verify"))  # still there to read

    def test_waiting_reviews_stay_waiting_when_a_change_request_opens(self):
        (self.crate / "trusted.md").write_text("# Register\n")
        (self.crate / "pdd.lock").write_text("".join(
            f"{pdd_panel.sha256(self.crate / f)}  {f}\n" for f in ("intent.md", "src/spec.rs", "trusted.md")))
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        c = self.status()
        self.assertEqual(c["stage"]["id"], "decision")
        self.assertEqual([m for _, m in pdd_panel.steps(c)[:3]], [pdd_panel.WAITS] * 3)

    def test_an_approved_file_that_is_gone_does_not_count_as_approved(self):
        self.assertEqual(self.approve("R1").returncode, 0)
        (self.crate / "intent.md").unlink()
        c = self.status()
        self.assertEqual(c["reviews"][0]["state"], "changed")
        self.assertNotEqual(c["stage"]["id"], "2a")

    def test_crate_paths_from_the_status_work_from_a_subfolder(self):
        sub = self.root / "examples"
        r = run([sys.executable, str(PANEL), "show", "examples/demo", "DEM-01", "--root", str(self.root)], sub)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Double the input", r.stdout)

    def test_stage_from_gate_results(self):
        sys.path.insert(0, str(AGENTS / "tools"))
        revs = [{"review": r, "state": "approved", "files": []} for r in ("R1", "R2", "R3")]
        lock = {"present": True, "files": []}
        for f in ("intent.md", "src/spec.rs", "spec-review.md", "trusted.md", "src/verified.rs", "mutants.json"):
            (self.crate / f).parent.mkdir(parents=True, exist_ok=True)
            (self.crate / f).write_text("### DEM-01\nx\n" if f == "intent.md" else "x\n")
        cfg = {}

        def stage(gates, receipt="current"):
            with mock.patch.object(pdd_panel.approvals, "stage_reached", return_value=True):
                return pdd_panel.stage(self.crate, cfg, revs, [], lock, {"gates": gates},
                                       {"present": True, "state": receipt})["id"]
        ok = [{"gate": g, "status": "passed"} for g in ("verify", "test", "mutate", "approvals")]
        self.assertEqual(stage(ok), "done")
        # An unchecked receipt is not reported as current.
        self.assertEqual(stage(ok, "unchecked"), "done*")
        # A failing gate the table has no row for still stops completion.
        self.assertEqual(stage(ok[:3] + [{"gate": "approvals", "status": "FAILED"}]), "gates")
        # A mutant caught only by a private check waits for a person.
        flagged = dict(ok[2], findings=[{"severity": "warning", "location": "mutants.json",
                                         "message": "M01 rejected, but ... A private invariant, assertion"}])
        self.assertEqual(stage([ok[0], ok[1], flagged, ok[3]]), "6m")

    def test_change_requests_and_proposals(self):
        self.approve("R1")
        (self.crate / "change-requests").mkdir()
        (self.crate / "change-requests" / "CR-001.md").write_text(CR_MD)
        draft = self.root / "draft-intent.md"
        draft.write_text(INTENT.replace("at most 100", "at most 200"))
        r = run([sys.executable, str(CHANGE), "propose", "examples/demo", "CR-001", f"intent.md={draft}",
                 "--author", AUTHOR], self.root, env={"CLAUDECODE": "1"})
        self.assertEqual(r.returncode, 0, r.stderr)
        c = self.status()
        self.assertEqual(c["stage"]["id"], "decision")
        cr = c["change_requests"][0]
        self.assertEqual((cr["id"], cr["open"], cr["proposal"], cr["files"], cr["stale"]),
                         ("CR-001", True, True, ["intent.md"], []))
        ids = [a["id"] for a in c["actions"]]
        self.assertIn("accept:CR-001", ids)
        self.assertIn("reject:CR-001", ids)
        shown = run([sys.executable, str(PANEL), "show", "examples/demo", "CR-001"], self.root).stdout
        self.assertIn("raise the limit", shown)
        self.assertIn("+Double the input if it is at most 200", shown)
        # A proposal drafted against an older file cannot be accepted, only rejected.
        (self.crate / "intent.md").write_text(INTENT + "\nother\n")
        c = self.status()
        self.assertEqual(c["change_requests"][0]["stale"], ["intent.md"])
        ids = [a["id"] for a in c["actions"]]
        self.assertNotIn("accept:CR-001", ids)
        self.assertIn("reject:CR-001", ids)

    def test_register_and_show(self):
        (self.crate / "trusted.md").write_text(
            "# Register\n\n### TCB-01\n- **What:** the shell.\n- **Covers requirement:** DEM-01\n"
            "- **Sign-off:** _pending_\n\n### TCB-02\n- **What:** the verifier.\n- **Sign-off:** Pat, 2026-12-01\n")
        c = self.status()
        self.assertEqual([(e["id"], e["pending"]) for e in c["register"]], [("TCB-01", True), ("TCB-02", False)])
        self.assertIn("signoff:TCB-01", [a["id"] for a in c["actions"]])
        self.assertNotIn("signoff:TCB-02", [a["id"] for a in c["actions"]])
        shown = run([sys.executable, str(PANEL), "show", "examples/demo", "TCB-01"], self.root).stdout
        self.assertIn("the shell", shown)
        self.assertNotIn("the verifier", shown)
        self.assertIn("Double the input", run([sys.executable, str(PANEL), "show", "examples/demo", "DEM-01"],
                                              self.root).stdout)

    def test_run_keeps_results_out_of_the_crate_and_merges_them(self):
        res_dir = self.crate / "pdd" / "results"
        # A runner that stands in for pdd_gates.py would need the CLI; the spec and
        # approvals gates are ours and need nothing else.
        r = run([sys.executable, str(PANEL), "run", "examples/demo", "spec"], self.root)
        self.assertIn('"gate": "spec"', r.stdout, r.stderr)
        cache = json.loads((res_dir / "panel-gates.json").read_text())
        self.assertEqual([g["gate"] for g in cache["gates"]], ["spec"])
        run([sys.executable, str(PANEL), "run", "examples/demo", "approvals"], self.root)
        cache = json.loads((res_dir / "panel-gates.json").read_text())
        self.assertEqual([g["gate"] for g in cache["gates"]], ["spec", "approvals"])
        self.assertIn("earlier", cache["gates"][0])
        self.assertEqual(self.status()["gates"]["gates"][1]["gate"], "approvals")
        bad = run([sys.executable, str(PANEL), "run", "examples/demo", "nonsense"], self.root)
        self.assertEqual(bad.returncode, 1)

    def test_tui_json_may_be_jsonc(self):
        sys.path.insert(0, str(ROOT / "scripts"))
        import pdd_agents
        p = self.root / "tui.json"
        p.write_text('{\n  // mine\n  "theme": "x", /* note */\n'
                     '  "plugin": [["other", {"k": 1, "s": "keep,} and ,] // here"}],],\n}\n')
        data = json.loads(pdd_agents.merge_tui_json(p))
        self.assertEqual(data["theme"], "x")
        self.assertEqual(data["plugin"][0], ["other", {"k": 1, "s": "keep,} and ,] // here"}])
        self.assertIn(pdd_agents.PANEL_SPEC, data["plugin"])

    def test_gate_output_belongs_to_the_run_that_wrote_it(self):
        (self.crate / "trusted.md").write_text("# Register\n")
        (self.crate / "src" / "verified.rs").write_text("// core\n")
        out = self.crate / "pdd" / "results" / "test-output.txt"
        # A stand-in CLI: the first run writes its output, the second cannot start the tests.
        fake = self.root / "fake-open-pdd"
        fake.write_text(
            "#!/usr/bin/env python3\nimport json, pathlib, sys\n"
            f"out = pathlib.Path({str(out)!r}); flag = out.parent / 'second'\n"
            "ok = not flag.exists()\n"
            "if ok:\n    out.parent.mkdir(parents=True, exist_ok=True); out.write_text('first run OK'); flag.write_text('')\n"
            "print(json.dumps({'gates': [{'gate': 'test', 'status': 'pass' if ok else 'fail', "
            "'summary': 'ran' if ok else 'could not start', 'findings': []}]}))\n"
            "sys.exit(0 if ok else 1)\n")
        fake.chmod(0o755)
        env = {"OPEN_PDD": str(fake)}
        gates_py = AGENTS / "tools" / "pdd_gates.py"
        first = json.loads(run([sys.executable, str(gates_py), "examples/demo", "test", "--json"], self.root,
                               env=env).stdout)
        self.assertEqual(first["gates"][0]["output"], "first run OK")
        second = json.loads(run([sys.executable, str(gates_py), "examples/demo", "test", "--json"], self.root,
                                env=env).stdout)
        self.assertEqual((second["gates"][0]["status"], second["gates"][0]["output"]), ("FAILED", ""))

    def test_statusline_reads_claude_codes_json(self):
        info = json.dumps({"workspace": {"current_dir": str(self.crate)}})
        r = run([sys.executable, str(PANEL), "statusline"], self.root, stdin=info)
        self.assertTrue(r.stdout.startswith("open-pdd examples/demo: Waiting on review R1"), r.stdout)

    def test_the_core_records_nothing(self):
        before = sorted(p.relative_to(self.root).as_posix() for p in self.root.rglob("*") if ".git" not in p.parts)
        for args in (["status", "--json"], ["show", "examples/demo", "R1"], ["crates"]):
            run([sys.executable, str(PANEL), *args], self.root)
        after = sorted(p.relative_to(self.root).as_posix() for p in self.root.rglob("*") if ".git" not in p.parts)
        self.assertEqual(before, after)
        src = PANEL.read_text()
        # Only read-only helpers of pdd_approve are used; nothing that records.
        used = set(re.findall(r"approvals\.(\w+)", src))
        self.assertFalse(used & {"cmd_tui", "cmd_approve", "save", "new_record", "sign", "tui_review",
                                  "tui_signoff", "tui_change_request", "run_lock"}, used)
        self.assertNotRegex(src, r"[\x27\"]code=")

    def test_panel_via_is_recorded_only_for_the_known_panels(self):
        prev = self.tui("R1", f"author={AUTHOR}", env={"PDD_APPROVE_VIA": "panel:claude-code"})
        ok = self.tui("R1", f"author={AUTHOR}", f"code={self.code(prev)}", env={"PDD_APPROVE_VIA": "panel:claude-code"})
        self.assertIn("RESULT: RECORDED", ok.stdout, ok.stdout)
        rec = json.loads((self.crate / "approvals.json").read_text())["approvals"][0]
        self.assertEqual(rec["via"], "panel:claude-code")
        # Anything else falls back to the usual detection.
        r = subprocess.run([sys.executable, "-c", "import os, pdd_approve; print(pdd_approve.via_label())"],
                           cwd=AGENTS / "tools", capture_output=True, text=True,
                           env={"PATH": "/usr/bin:/bin", "PDD_APPROVE_VIA": "tui:something-else"})
        self.assertEqual(r.stdout.strip(), "shell")


class PanelAdapterTests(Base):
    def render(self, target):
        sys.path.insert(0, str(ROOT / "scripts"))
        import pdd_agents
        return pdd_agents, pdd_agents.render(target)

    def test_installer_renders_both_panels(self):
        pdd_agents, files = self.render(ROOT)
        for f in (".claude/skills/pdd-panel/.claude-plugin/plugin.json", ".claude/skills/pdd-panel/hooks/hooks.json",
                  ".claude/skills/pdd-panel/hooks/register.tsx", ".claude/skills/pdd-panel/hooks/logic.ts",
                  ".claude/skills/pdd-panel/types/index.d.ts", ".opencode/plugins/pdd-panel/tui.tsx",
                  ".opencode/plugins/pdd-panel/logic.ts", ".opencode/tui.json"):
            self.assertIn(f, files)
        self.assertEqual(files[".claude/skills/pdd-panel/hooks/logic.ts"], files[".opencode/plugins/pdd-panel/logic.ts"])
        self.assertIn("const TOOLS = 'agents/tools'", files[".claude/skills/pdd-panel/hooks/register.tsx"])
        _, other = self.render(self.root)
        self.assertIn("const TOOLS = 'pdd/agent/tools'", other[".claude/skills/pdd-panel/hooks/register.tsx"])
        self.assertIn('const TOOLS = "pdd/agent/tools"', other[".opencode/plugins/pdd-panel/tui.tsx"])
        # OpenCode 1.x: the panel joins any plugins already listed in tui.json.
        tj = self.root / ".opencode" / "tui.json"
        tj.parent.mkdir()
        tj.write_text(json.dumps({"theme": "x", "plugin": ["./mine.tsx"]}))
        merged = json.loads(pdd_agents.merge_tui_json(tj))
        self.assertEqual((merged["theme"], merged["plugin"]), ("x", ["./mine.tsx", "./plugins/pdd-panel/tui.tsx"]))
        tj.write_text(json.dumps(merged))
        self.assertEqual(json.loads(pdd_agents.merge_tui_json(tj))["plugin"], merged["plugin"])

    def test_installed_panels_are_protected_from_agent_edits(self):
        pdd_agents, files = self.render(self.root)
        cfg = json.loads(files["pdd-agent.json"])
        (self.root / "pdd-agent.json").write_text(json.dumps(cfg))
        for path in (".claude/skills/pdd-panel/hooks/register.tsx", ".opencode/plugins/pdd-panel/tui.tsx",
                     ".opencode/plugins/pdd-panel/logic.ts", ".opencode/tui.json"):
            r = self.guard("edit", {"filePath": str(self.root / path), "oldString": "a", "newString": "b"})
            self.assertEqual(r.returncode, 2, f"{path}: {r.stdout} {r.stderr}")

    def test_panels_offer_the_model_no_way_to_record(self):
        mod = (AGENTS / "adapters" / "claude-code" / "pdd-panel" / "hooks" / "register.tsx").read_text()
        # No tool, agent, skill or prompt the model could reach.
        for call in ("$.tool.register", "$.agent", "$.prompt.submit", "$.command.run", "consent"):
            self.assertNotIn(call, mod)
        # The recording run uses the code its own preview printed, from a Button press.
        self.assertIn("approveArgs(flow, record ? flow.code", mod)
        self.assertRegex(mod, r"key=\"record\"[^\n]*onPress=\{\(\) => approveStep\(\$, true\)\}")
        oc = (AGENTS / "adapters" / "opencode" / "pdd-panel" / "tui.tsx").read_text()
        # OpenCode records only after the person types the preview's code.
        self.assertIn('if (typed === undefined || typed.trim() !== code) return', oc)
        self.assertEqual(oc.count('["tui", ...approveArgs(flow, code)]'), 1)
        # No server-side plugin part (tools the model could call), only the TUI.
        self.assertNotIn("tool:", oc)
        self.assertNotIn("server", re.sub(r"//.*", "", oc).split("export default")[1])

    def test_shared_logic(self):
        node = shutil.which("node")
        if not node:
            self.skipTest("node not installed")
        script = """
          const m = await import(process.argv[1]);
          const flow = { tui: ['c', 'R1'], author: ' A <a@x> ', approver: '', note: 'n', sign: '' };
          const out = {
            preview: m.approveArgs(flow),
            record: m.approveArgs(flow, 'abc1234567'),
            code: m.previewCode('x\\nrun the same command again with code=abc1234567\\n\\nRESULT: NOTHING RECORDED (preview)\\n'),
            refused: m.previewCode('Refused: no.\\n\\nRESULT: NOTHING RECORDED\\n'),
            result: m.resultOf('...\\nRESULT: RECORDED\\n'),
            // An example code= in the text under review is not the confirmation code.
            example: m.previewCode('Example: code=deadbeef00\\nrun the same command again with code=abc1234567\\n\\nRESULT: NOTHING RECORDED (preview)\\n'),
            // Signing diagnostics on stderr follow the RESULT line.
            signed: m.resultOf('...\\nRESULT: RECORDED\\n\\nSigning file approvals.json\\n'),
            fence: m.fenced('a ``` b'),
          };
          console.log(JSON.stringify(out));
        """
        logic = AGENTS / "adapters" / "panel-logic.ts"
        r = subprocess.run([node, "--experimental-strip-types", "--no-warnings", "--input-type=module", "-e", script,
                            str(logic)], capture_output=True, text=True)
        if r.returncode != 0 and "strip-types" in r.stderr:
            self.skipTest("this node cannot strip TypeScript types")
        self.assertEqual(r.returncode, 0, r.stderr)
        out = json.loads(r.stdout)
        self.assertEqual(out["preview"], ["c", "R1", "author=A <a@x>", "note=n"])
        self.assertEqual(out["record"], ["c", "R1", "author=A <a@x>", "note=n", "code=abc1234567"])
        self.assertEqual((out["code"], out["refused"], out["result"]), ("abc1234567", None, "RECORDED"))
        self.assertEqual((out["example"], out["signed"]), ("abc1234567", "RECORDED"))
        self.assertTrue(out["fence"].startswith("````\n"))


if __name__ == "__main__":
    unittest.main()
