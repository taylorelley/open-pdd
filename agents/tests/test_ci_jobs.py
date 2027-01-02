"""Which CI jobs a change runs (.github/ci_jobs.py)."""
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / ".github"))
import ci_jobs as C  # noqa: E402

WORKFLOW = (ROOT / ".github/workflows/verify.yml").read_text()


class Rules(unittest.TestCase):
    def test_control_grant_runs_only_for_its_own_files(self):
        self.assertIn("control-grant", C.jobs_for(["examples/control-grant/core/src/verified.rs"]))
        self.assertIn("control-grant", C.jobs_for(["toolchain/quint/package-lock.json"]))
        for path in ("crates/open-pdd/src/main.rs", "toolchain/verus.env", "Cargo.lock", "README.md",
                     ".github/workflows/verify.yml", "examples/sector-handover/src/spec.rs", "new-file"):
            self.assertNotIn("control-grant", C.jobs_for([path]), path)

    def test_documents_run_nothing(self):
        self.assertEqual(C.jobs_for(["README.md", "docs/cli.md", "CHANGELOG.md", ".github/ISSUE_TEMPLATE/bug.yml"]), set())

    def test_unknown_and_shared_files_run_everything_else(self):
        for path in ("new-file", "crates/open-pdd/src/main.rs", "Cargo.toml", "pdd-agent.json", ".github/ci_jobs.py",
                     ".github/workflows/verify.yml", "examples/new-example/src/lib.rs", "docs.md", "README.md.sh",
                     "examples/sector-handover/Cargo.toml"):
            self.assertEqual(C.jobs_for([path]), C.SHARED, path)

    def test_one_example_runs_its_own_jobs(self):
        self.assertEqual(C.jobs_for(["README.md", "examples/c-ring-buffer/src/ring.c"]),
                         {"gates:c-ring-buffer", "c-gates", "agents"})

    def test_every_locked_file_reaches_change_control(self):
        for example in C.GATES:
            crate = ROOT / "examples" / example
            config = tomllib.loads((crate / "open-pdd.toml").read_text())
            locked = [*config["lock"]["files"], config["lock"]["file"], "approvals.json"]
            for name in locked:
                path = os.path.relpath((crate / name).resolve(), ROOT)
                self.assertIn(f"gates:{example}", C.jobs_for([path]), path)

    def test_every_example_has_a_job(self):
        self.assertEqual({p.name for p in (ROOT / "examples").iterdir() if p.is_dir()}, {*C.GATES, "control-grant"})

    def test_provers_wait_for_change_control(self):
        # `verify`, `kani` and `c-gates` need `gates`, and are skipped when it is.
        for path in subprocess.run(["git", "ls-files"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.split():
            jobs = C.jobs_for([path])
            for job, example in [("kani", "ring-buffer-kani"), ("c-gates", "c-ring-buffer"),
                                 *((f"verify:{e}", e) for e in C.VERUS)]:
                if job in jobs:
                    self.assertIn(f"gates:{example}", jobs, path)

    def test_the_workflow_uses_every_output(self):
        names = {name for name, _ in C.outputs(set())}
        self.assertEqual(names, set(re.findall(r"steps\.select\.outputs\.([\w-]+)", WORKFLOW)))
        self.assertEqual(names, set(re.findall(r"needs\.changes\.outputs\.([\w-]+)", WORKFLOW)))


class Events(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = pathlib.Path(tmp.name)
        self.git("init", "-q", "-b", "main")
        self.main = self.commit("README.md")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.git("checkout", "-q", "-b", "work")
        self.first = self.commit("examples/control-grant/verify.sh")
        self.second = self.commit("docs/cli.md")

    def git(self, *args):
        return subprocess.run(["git", "-c", "user.name=T", "-c", "user.email=t@example.com",
                               "-c", "commit.gpgsign=false", *args],
                              cwd=self.repo, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, name):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(name)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", name)
        return self.git("rev-parse", "HEAD")

    def select(self, event, **env):
        out = subprocess.run([sys.executable, str(ROOT / ".github/ci_jobs.py")], cwd=self.repo, check=True,
                             capture_output=True, text=True,
                             env={**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_REF_TYPE": "branch",
                                  "DEFAULT_BRANCH": "main", **env}).stdout
        return dict(line.split("=", 1) for line in out.splitlines())

    def test_a_push_counts_what_was_pushed(self):
        self.assertEqual(self.select("push", BEFORE=self.first)["control-grant"], "false")
        self.assertEqual(self.select("push", BEFORE=self.main)["control-grant"], "true")

    def test_a_new_or_rewritten_branch_counts_all_of_it(self):
        for before in ("0" * 40, "1" * 40, ""):
            self.assertEqual(self.select("push", BEFORE=before)["control-grant"], "true", before)

    def test_a_pull_request_counts_all_of_it(self):
        self.git("checkout", "-q", "main")
        self.commit("Cargo.lock")  # on the base branch only, so not part of the change
        self.git("merge", "-q", "--no-ff", "-m", "merge", "work")
        out = self.select("pull_request")
        self.assertEqual((out["control-grant"], out["agents"], out["gates"]), ("true", "true", "[]"))

    def test_a_moved_file_counts_in_both_places(self):
        self.git("mv", "examples/control-grant/verify.sh", "docs/verify.sh")
        self.git("commit", "-q", "-m", "move")
        self.assertEqual(self.select("push", BEFORE=self.second)["control-grant"], "true")

    def test_manual_runs_and_tags(self):
        self.assertEqual(self.select("workflow_dispatch")["control-grant"], "true")
        out = self.select("push", GITHUB_REF_TYPE="tag")
        self.assertEqual((out["control-grant"], out["kani"]), ("false", "true"))


if __name__ == "__main__":
    unittest.main()
