"""The spec helper on every prover's starter project, and what the installer sets up.

Run: python3 -m unittest discover -s agents/tests
"""

import pathlib
import subprocess
import sys
import tempfile
import unittest

AGENTS = pathlib.Path(__file__).resolve().parent.parent
ROOT = AGENTS.parent
STARTER = ROOT / "crates" / "open-pdd" / "starter"
SPEC = AGENTS / "tools" / "pdd_spec.py"
TEMPLATES = AGENTS / "workflow" / "templates"

CRATES = {
    "verus": ("verus", "rust", ["src/spec.rs", "src/spec_proofs.rs"], "src/verified.rs", "r"),
    "kani": ("kani", "rust", ["src/spec.rs"], "src/limiter.rs", "r"),
    "c": ("frama-c", "c", ["src/limiter.h"], "src/limiter.c", "\\\\result"),
}


def run(*args, cwd=ROOT):
    r = subprocess.run([sys.executable, *map(str, args)], cwd=cwd, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


class StarterTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def crate(self, name):
        prover, language, spec, core, result = CRATES[name]
        d = pathlib.Path(self.tmp.name) / name
        for f in (STARTER / name).rglob("*"):
            if f.is_file():
                out = d / f.relative_to(STARTER / name)
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_text(f.read_text())
        (d / "intent.md").write_text((STARTER / "intent.md").read_text().replace("__REQ04__", ""))
        (d / "open-pdd.toml").write_text(
            f'[project]\nname = "demo"\npackage = "demo"\n[backend]\nlanguage = "{language}"\nprover = "{prover}"\n'
            f'[sources]\nsrc = "src"\nspec = {spec}\ncore = ["{core}"]\n'
            f'[[contract]]\nfn = "next_value"\nreq = "REQ-01"\n'
            f'ensures = ["next_value_post(current, requested, max_step, {result})"]\n')
        return d

    def test_check_passes_for_every_prover(self):
        for name in CRATES:
            code, out = run(SPEC, "check", self.crate(name))
            self.assertEqual(code, 0, f"{name}: {out}")

    def test_decisions_ask_once_per_requirement_and_leave_proofs_out(self):
        for name in CRATES:
            code, out = run(SPEC, "decisions", self.crate(name))
            self.assertEqual(code, 0, f"{name}: {out}")
            for rid in ("REQ-01", "REQ-02", "REQ-03"):
                self.assertEqual(out.count(f"**Decision {rid}:**"), 1, f"{name} {rid}: {out}")
            self.assertIn("next_value_post", out)
            self.assertNotIn("assert(", out)
            # A definition is shown in full once, then by name.
            self.assertEqual(out.count("How far apart two values are"), 1, f"{name}: {out}")

    def test_an_uncommented_definition_is_reported(self):
        for name, comment in (("kani", "/// How far apart two values are.\n"),
                              ("c", "/* How far apart two values are. */\n")):
            d = self.crate(name)
            f = d / CRATES[name][2][0]
            f.write_text(f.read_text().replace(comment, ""))
            code, out = run(SPEC, "check", d)
            self.assertEqual(code, 1, f"{name}: {out}")
            self.assertIn("distance", out)

    def test_the_pack_fills_the_new_template(self):
        d = self.crate("verus")
        code, out = run(SPEC, "pack", d, TEMPLATES / "spec-review.md")
        self.assertEqual(code, 0, out)
        pack = (d / "spec-review.md").read_text()
        self.assertIn("**Decision REQ-02:**", pack)

    def test_the_spec_templates_pass_the_check_together(self):
        d = pathlib.Path(self.tmp.name) / "tpl"
        (d / "src").mkdir(parents=True)
        for f in ("spec.rs", "spec_proofs.rs"):
            (d / "src" / f).write_text((TEMPLATES / f).read_text())
        (d / "intent.md").write_text("# Intent\n\n### XXX-01\nText.\n\nEvidence: proved\n")
        (d / "open-pdd.toml").write_text((TEMPLATES / "open-pdd.toml").read_text())
        code, out = run(SPEC, "check", d)
        self.assertEqual(code, 0, out)


class InstallTests(unittest.TestCase):
    def test_install_brings_the_verus_setup_script_once(self):
        with tempfile.TemporaryDirectory() as t:
            code, out = run(ROOT / "scripts" / "pdd_agents.py", "install", t)
            self.assertEqual(code, 0, out)
            self.assertIn("open-pdd init --ci", out)
            script = pathlib.Path(t, "scripts/setup-verus.sh")
            self.assertTrue(script.stat().st_mode & 0o100)
            self.assertTrue(pathlib.Path(t, "toolchain/verus.env").is_file())
            self.assertTrue(pathlib.Path(t, "pdd/agent/workflow/provers.md").is_file())
            script.write_text("# ours\n")
            code, out = run(ROOT / "scripts" / "pdd_agents.py", "install", t)
            self.assertEqual((code, script.read_text()), (0, "# ours\n"), out)


if __name__ == "__main__":
    unittest.main()
