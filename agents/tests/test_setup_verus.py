"""scripts/setup-verus.sh stops before downloading when a tool or disk space is missing."""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts" / "setup-verus.sh"
# What the script needs besides the tools it checks for.
BASE_TOOLS = ("bash", "uname", "dirname", "cat", "df", "awk", "grep", "mkdir", "mktemp", "env")


@unittest.skipUnless(os.uname().sysname == "Linux" and os.uname().machine == "x86_64",
                     "setup-verus.sh supports x86_64 Linux only")
class SetupVerusPreflight(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="pdd-verus-"))
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        for tool in BASE_TOOLS:
            found = shutil.which(tool)
            self.assertIsNotNone(found, tool)
            (self.bin / tool).symlink_to(found)
        self.install = self.tmp / "verus"

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def fake(self, *tools):
        for tool in tools:
            f = self.bin / tool
            f.write_text("#!/bin/sh\nexit 0\n")
            f.chmod(0o755)

    def run_script(self, **env):
        full = {"PATH": str(self.bin), "HOME": str(self.tmp), **env}
        return subprocess.run([str(self.bin / "bash"), str(SCRIPT), str(self.install)], env=full,
                              capture_output=True, text=True, timeout=60)

    def test_missing_tools_are_all_named_before_any_download(self):
        out = self.run_script()
        self.assertEqual(out.returncode, 1, out.stderr)
        for tool in ("rustup", "curl", "unzip", "sha256sum"):
            self.assertIn(tool, out.stderr)
        self.assertIn("https://rustup.rs", out.stderr)
        self.assertNotIn("downloading", out.stdout)
        self.assertFalse(self.install.exists())

    def test_too_little_space_stops_before_download(self):
        self.fake("rustup", "curl", "unzip", "sha256sum")
        out = self.run_script(SETUP_VERUS_MIN_FREE_MB=str(10 ** 12))
        self.assertEqual(out.returncode, 1, out.stderr)
        self.assertIn("for Verus and the Rust toolchain", out.stderr)
        self.assertNotIn("downloading", out.stdout)
        self.assertFalse(self.install.exists())

    def test_needs_on_one_filesystem_add_up(self):
        # Each need alone fits in the free space; together they do not.
        self.fake("rustup", "curl", "unzip", "sha256sum")
        free = int(subprocess.run(["df", "-Pm", str(self.tmp)], capture_output=True, text=True,
                                  check=True).stdout.splitlines()[1].split()[3])
        out = self.run_script(SETUP_VERUS_MIN_FREE_MB=str(free * 6 // 10))
        self.assertEqual(out.returncode, 1, out.stderr)
        self.assertIn(f"about {2 * (free * 6 // 10)} MB is needed there", out.stderr)
        self.assertFalse(self.install.exists())

    def test_override_is_decimal_and_validated(self):
        self.fake("rustup", "curl", "unzip", "sha256sum")
        free = int(subprocess.run(["df", "-Pm", str(self.tmp)], capture_output=True, text=True,
                                  check=True).stdout.splitlines()[1].split()[3])
        out = self.run_script(SETUP_VERUS_MIN_FREE_MB="0" + str(free + 1))  # leading zero: still decimal
        self.assertIn(f"about {2 * (free + 1)} MB is needed there", out.stderr)
        out = self.run_script(SETUP_VERUS_MIN_FREE_MB="lots")
        self.assertEqual(out.returncode, 1)
        self.assertIn("must be a whole number of MB", out.stderr)
        self.assertFalse(self.install.exists())


if __name__ == "__main__":
    unittest.main()
