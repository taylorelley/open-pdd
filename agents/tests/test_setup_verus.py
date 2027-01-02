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


@unittest.skipUnless(os.uname().sysname == "Linux", "pretends to be macOS with a fake uname")
class SetupVerusOnMacOS(SetupVerusPreflight):
    """The same checks as macOS would run them: its uname, and shasum for sha256sum.

    Set BASH32 to a bash 3.2, the version macOS ships, to run the script with it.
    """

    def setUp(self):
        super().setUp()
        if os.environ.get("BASH32"):
            (self.bin / "bash").unlink()
            (self.bin / "bash").symlink_to(os.environ["BASH32"])
        (self.bin / "uname").unlink()
        self.stub("uname", 'case "$1" in -s) echo Darwin;; -m) echo arm64;; esac')

    def stub(self, tool, body):
        f = self.bin / tool
        f.write_text(f"#!{shutil.which('sh')}\n{body}\n")
        f.chmod(0o755)

    def test_the_macos_archive_is_checked_against_its_own_checksum(self):
        for tool in ("cut", "rm", "mv", "sed", "head", "chmod"):
            (self.bin / tool).symlink_to(shutil.which(tool))
        self.fake("rustup", "unzip")
        self.stub("curl", 'echo "$@" >> "$HOME/asked"; while [ $# -gt 0 ]; do [ "$1" = -o ] && : > "$2"; shift; done')
        self.stub("shasum", 'echo "0000  $3"')
        out = self.run_script(SETUP_VERUS_MIN_FREE_MB="1")
        self.assertNotEqual(out.returncode, 0)
        self.assertIn("SHA-256 mismatch", out.stderr)
        self.assertIn("arm64-macos.zip", (self.tmp / "asked").read_text())
        # Not the Linux checksum that verus.env pins.
        pins = (REPO / "toolchain" / "verus.env").read_text()
        want = next(l.split()[1] for l in out.stderr.splitlines() if l.strip().startswith("expected"))
        self.assertRegex(want, r"^[0-9a-f]{64}$")
        self.assertNotIn(want, pins)


if __name__ == "__main__":
    unittest.main()
