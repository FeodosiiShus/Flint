import os
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "local-ci-tests"

# Answers as rustup does: RUSTUP_TOOLCHAIN or --toolchain picks the toolchain, and without
# them rust-toolchain.toml of the repository does.
FAKE_RUSTUP = """#!/usr/bin/env bash
pinned="$(awk -F'"' '/^channel/ {print $2}' rust-toolchain.toml)"
nightly="$(awk -F'"' '/^channel/ {print $2}' tooling/lints/rust-toolchain.toml)"
case "$1 $2" in
  "toolchain list") printf '%s-host\\n%s-host\\n' "$pinned" "$nightly" ;;
  "which rustc") echo "/toolchains/${RUSTUP_TOOLCHAIN:-$pinned}/bin/rustc" ;;
  "which --toolchain") echo "/toolchains/$3/bin/rustc" ;;
esac
"""

FAKE_CARGO = """#!/usr/bin/env bash
echo "$RUSTC" > "$FAKE_COMPILER"
"""


class LocalCiTestsTest(unittest.TestCase):
    def test_the_compiler_stays_the_pinned_one_under_a_nightly_cargo(self):
        pinned = tomllib.loads((SCRIPT_DIRECTORY.parent / "rust-toolchain.toml").read_text())
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        tools = Path(folder.name)
        for name, content in (("rustup", FAKE_RUSTUP), ("cargo", FAKE_CARGO)):
            (tools / name).write_text(content)
            (tools / name).chmod(0o755)
        # "Set up Rust" leaves this in the environment of every later step of a job.
        environment = dict(
            os.environ,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_COMPILER=str(tools / "compiler"),
            RUSTUP_TOOLCHAIN="nightly-2000-01-01",
        )
        result = subprocess.run(
            [str(SCRIPT), "-p", "agents_window", "some_test"],
            env=environment,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            (tools / "compiler").read_text().strip(),
            f"/toolchains/{pinned['toolchain']['channel']}/bin/rustc",
        )
