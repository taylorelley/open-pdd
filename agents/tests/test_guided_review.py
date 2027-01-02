"""The guided review (open-pdd review), in a real terminal on a temporary crate.

Run: python3 -m unittest discover -s agents/tests
"""

import hashlib
import json
import os
import pathlib
import pty
import re
import select
import subprocess
import sys
import time
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import test_agent_tools as T  # noqa: E402

REVIEW = T.AGENTS / "tools" / "pdd_review.py"
REGISTER = ("# Register\n\nWhat is trusted.\n\n### TCB-01\n\nThe shell reads the input.\n\n- **Sign-off:** _pending_\n")
PROMPT = re.compile(r"(\]|as Name <email>:|Name <email>, or `me`:|Enter for [^\n]*:|What is wrong\?|for none\):) $")


class GuidedReview(T.Base):
    def setUp(self):
        super().setUp()
        self.cli = self.root / "fake-open-pdd"
        self.cli.write_text(f"#!{sys.executable}\nimport pathlib, sys\n"
                            "pathlib.Path(sys.argv[2], 'locked').write_text('x')\n")
        self.cli.chmod(0o755)
        (self.crate / "trusted.md").write_text(REGISTER)
        for k, v in (("user.name", "Rae Reviewer"), ("user.email", "rae@example.com")):
            subprocess.run(["git", "config", k, v], cwd=self.root, check=True)

    def env(self, **more):
        e = {k: v for k, v in os.environ.items()
             if k not in ("CLAUDECODE", "OPENCODE", "OPENCODE_BIN_PATH", "AI_AGENT") and not k.startswith("GIT_CONFIG")}
        e.update({"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "PDD_SIGNING_KEY": "",
                  "NO_COLOR": "1", "OPEN_PDD": str(self.cli)}, **more)
        return e

    def session(self, answer, **env):
        """Run it in a pseudo-terminal; `answer` maps what is on screen to what the person types."""
        main, side = pty.openpty()
        p = subprocess.Popen([sys.executable, str(REVIEW), "examples/demo"], cwd=self.root, env=self.env(**env),
                             stdin=side, stdout=side, stderr=side, start_new_session=True)
        os.close(side)
        seen, fresh, end = "", "", time.time() + 30
        try:
            while time.time() < end:
                if not select.select([main], [], [], 0.1)[0]:
                    if p.poll() is not None:
                        break
                    if PROMPT.search(fresh):
                        reply = answer(fresh)
                        fresh = ""
                        os.write(main, (reply + "\n").encode())
                    continue
                try:
                    got = os.read(main, 65536).decode(errors="replace").replace("\r\n", "\n")
                except OSError:
                    break
                seen, fresh = seen + got, fresh + got
        finally:
            if p.poll() is None:
                try:
                    p.wait(2)
                except subprocess.TimeoutExpired:
                    p.kill()
                    self.fail("the review did not end:\n" + seen)
            os.close(main)
        return p.returncode, seen

    @staticmethod
    def yes(screen):
        return "me" if "or `me`" in screen else "skip" if "s = skip" in screen else "y"

    def records(self):
        p = self.crate / "approvals.json"
        return json.loads(p.read_text()) if p.exists() else {}

    def test_a_first_review_from_start_to_locked(self):
        code, out = self.session(self.yes)
        self.assertEqual(code, 0, out)
        self.assertIn("DEM-01   requirement 1 of 1", out)
        self.assertIn("Double the input if it is at most 100", out)
        self.assertIn("if a <= 100", out)  # the formal text beside it
        self.assertIn("The shell reads the input.", out)
        d = self.records()
        self.assertEqual([r["review"] for r in d["approvals"]], ["R1", "R2", "R3"])
        self.assertEqual({r["via"] for r in d["approvals"]}, {"guided-review"})
        self.assertTrue(all(r.get("self_approved") for r in d["approvals"]))
        self.assertEqual(d["signoffs"][0]["entry"], "TCB-01")
        self.assertIn("Rae Reviewer", (self.crate / "trusted.md").read_text())
        self.assertTrue((self.crate / "locked").exists())
        r = T.run([sys.executable, str(T.APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_a_no_records_nothing_and_says_why(self):
        def answer(screen):
            if "What is wrong?" in screen:
                return "100 should be rejected"
            return "n" if "DEM-01   requirement" in screen else self.yes(screen)
        _, out = self.session(answer)
        self.assertIn("- DEM-01: 100 should be rejected", out)
        self.assertEqual(self.records(), {})
        self.assertIn("_pending_", (self.crate / "trusted.md").read_text())

    def test_stopping_and_empty_answers_record_nothing(self):
        asked = []

        def answer(screen):
            asked.append(screen)
            return "me" if "or `me`" in screen else "" if len(asked) == 2 else "q"
        _, out = self.session(answer)
        self.assertEqual(len(asked), 3, out)  # the empty answer was asked again
        self.assertIn("Nothing was recorded", out)
        self.assertEqual(self.records(), {})

    def test_a_file_changed_while_reading_stops_it(self):
        def answer(screen):
            if "Record it?" in screen:
                p = self.crate / "src" / "spec.rs"
                p.write_text(p.read_text().replace("<= 100", "<= 101"))
            return self.yes(screen)
        code, out = self.session(answer)
        self.assertEqual(code, 1, out)
        self.assertIn("src/spec.rs changed while you were reading", " ".join(out.split()))
        self.assertEqual(self.records(), {})
        self.assertIn("_pending_", (self.crate / "trusted.md").read_text())

    def test_where_people_must_differ_the_author_cannot_be_the_approver(self):
        self.require_independence()
        asked = []

        def answer(screen):
            if "or `me`" in screen:
                asked.append(1)
                return "me" if len(asked) == 1 else T.AUTHOR
            return self.yes(screen)
        code, out = self.session(answer)
        self.assertEqual((code, len(asked)), (0, 2), out)
        # Reviews are separate there, and each is recorded as it ends.
        self.assertEqual([r["review"] for r in self.records()["approvals"]], ["R1", "R2", "R3"])
        self.assertFalse(any(r.get("self_approved") for r in self.records()["approvals"]))

    def test_the_author_is_remembered_and_shown(self):
        self.session(self.yes)
        known = subprocess.run(["git", "config", "pdd.author"], cwd=self.root, capture_output=True, text=True).stdout
        self.assertEqual(known.strip(), "Rae Reviewer <rae@example.com>")
        out = self.tui("R1", "again").stdout
        self.assertIn("Author: Rae Reviewer <rae@example.com>", out)
        self.assertIn("the one you gave last time", out)

    # ---------------------------------------------- change requests

    def propose(self, new, file="trusted.md", was=None):
        """An open change request whose proposal makes `file` read `new`."""
        folder = self.crate / "change-requests"
        folder.mkdir(exist_ok=True)
        (folder / "CR-001.md").write_text(T.CR_MD)
        now = (self.crate / file).read_bytes()
        (folder / "CR-001.proposal.json").write_text(json.dumps({"author": T.AUTHOR, "files": {
            file: {"base_sha256": hashlib.sha256(now).hexdigest(), "content": new}}}))

    def reviewed(self):
        code, out = self.session(self.yes)
        self.assertEqual(code, 0, out)

    @staticmethod
    def accept(screen):
        return "a" if "Decide CR-001?" in screen else "" if "for none):" in screen else GuidedReview.yes(screen)

    def test_a_proposal_swapped_while_reading_is_not_accepted(self):
        for when in ("Decide CR-001?", "A note for the record", "Record: CR-001"):
            with self.subTest(when):
                self.tearDown()
                self.setUp()
                self.reviewed()
                intent = (self.crate / "intent.md").read_text()
                self.propose(intent + "\nwhat was shown\n", "intent.md")

                def answer(screen):
                    if when in screen:
                        self.propose(intent + "\nwhat was swapped in\n", "intent.md")
                    return self.accept(screen)
                _, out = self.session(answer)
                self.assertIn("what was shown", out)
                self.assertIn("changed while you were reading", " ".join(out.split()))
                self.assertEqual((self.crate / "intent.md").read_text(), intent)
                self.assertNotIn("decisions", self.records())

    def test_accepting_a_new_register_entry_asks_to_sign_it_off(self):
        self.reviewed()
        before = (self.crate / "trusted.md").read_text()
        self.propose(before + "\n### TCB-02\n\nThe clock is right.\n\n- **Sign-off:** _pending_\n")

        def refuse(screen):
            return "why" if "What is wrong?" in screen else "n" if "TCB-02   new" in screen else self.accept(screen)
        _, out = self.session(refuse)
        self.assertIn("CR-001, TCB-02: why", out)
        self.assertEqual((self.crate / "trusted.md").read_text(), before)
        _, out = self.session(self.accept)
        self.assertEqual([s["entry"] for s in self.records()["signoffs"]], ["TCB-01", "TCB-02"], out)
        self.assertEqual(self.records()["decisions"][0]["decision"], "accepted")

    # ---------------------------------------------- who and what

    def test_it_asks_who_you_are_when_git_knows_only_half(self):
        subprocess.run(["git", "config", "--unset", "user.email"], cwd=self.root, check=True)
        asked = []

        def answer(screen):
            if "Your name and email" in screen:
                asked.append(1)
                return "Rae" if len(asked) == 1 else "Rae Reviewer <rae@example.com>"
            return self.yes(screen)
        code, out = self.session(answer)
        self.assertEqual((code, len(asked)), (0, 2), out)
        self.assertEqual(len(self.records()["approvals"]), 3)

    def test_a_locked_register_with_an_unsigned_entry_gets_all_three_reviews(self):
        self.cli.write_text(f"#!{sys.executable}\n" + """import hashlib, pathlib, sys
c = pathlib.Path(sys.argv[2])
(c / "pdd.lock").write_text("".join(f"{hashlib.sha256((c / f).read_bytes()).hexdigest()}  {f}\\n"
                                    for f in ("intent.md", "src/spec.rs", "open-pdd.toml", "trusted.md")))
""")
        subprocess.run([self.cli, "--config", self.crate], check=True)
        code, out = self.session(self.yes)
        self.assertEqual(code, 0, out)
        self.assertEqual({r["review"] for r in self.records()["approvals"]}, {"R1", "R2", "R3"}, out)
        self.assertEqual(self.records()["signoffs"][0]["entry"], "TCB-01")
        r = T.run([sys.executable, str(T.APPROVE), "verify", "examples/demo"], self.root)
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_code_review_covers_only_files_that_were_shown(self):
        self.reviewed()
        (self.crate / "src" / "shell.rs").write_text("fn a() {}\n")

        def add(name, when):
            def answer(screen):
                if when in screen:
                    (self.crate / "src" / name).write_text(f"// only in {name}\n")
                return "y" if "s = skip" in screen else self.accept(screen)
            return answer
        _, out = self.session(add("late.rs", "Record code review"))
        self.assertIn("src/late.rs changed while you were reading", " ".join(out.split()))
        self.assertNotIn("code_reviews", self.records())
        # One added before the reading starts is read with the others.
        _, out = self.session(add("early.rs", "Review them now?"))
        self.assertIn("// only in early.rs", out)
        self.assertEqual(sorted(self.records()["code_reviews"][0]["files"]),
                         ["src/early.rs", "src/late.rs", "src/shell.rs"], out)

    def test_an_agent_or_a_script_cannot_start_it(self):
        for env in ({"CLAUDECODE": "1"}, {"OPENCODE": "1"}, {"AI_AGENT": "x"}):
            code, out = self.session(self.yes, **env)
            self.assertEqual(code, 2, out)
            self.assertIn("for people", out)
        r = subprocess.run([sys.executable, str(REVIEW), "examples/demo"], cwd=self.root, env=self.env(),
                           input="y\n" * 50, capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)
        self.assertIn("needs a terminal", r.stderr)
        self.assertEqual(self.records(), {})

    def test_the_guard_refuses_it_to_agents(self):
        for cmd in ("open-pdd review", "open-pdd review examples/demo", "target/debug/open-pdd --config x review",
                    "cargo run -q -p open-pdd -- -c x review", "python3 agents/tools/pdd_review.py x",
                    "cd x && ./pdd_review.py .", "python3 -c 'import pdd_review'", "git config pdd.author 'A <a@b.c>'",
                    "open-pdd agents install . --mode autonomous",
                    "cd x; PATH=y:$PATH open-pdd review", "bash -c 'open-pdd review x'", "script -qc 'open-pdd review' /dev/null",
                    "env -u CLAUDECODE ./target/debug/open-pdd review x", "echo hi\nopen-pdd review"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 2, cmd)
        for cmd in ("cat agents/tools/pdd_review.py", "grep -n foo agents/tools/pdd_review.py", "open-pdd status",
                    "open-pdd agents check", "ls open-pdd && echo review", "git commit -m 'Add `open-pdd review`'",
                    "git commit -m 'Explain that open-pdd review needs a terminal'"):
            self.assertEqual(self.guard("bash", {"command": cmd}).returncode, 0, cmd)


if __name__ == "__main__":
    unittest.main()
