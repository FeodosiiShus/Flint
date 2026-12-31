import hashlib
import os
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent.parent
TAG = "v1.2.3"
COMMIT = "0123456789abcdef0123456789abcdef01234567"
TESTED = b"the disk image that the build tested"
CHECKSUM = hashlib.sha256(TESTED).hexdigest()

COMMANDS = {
    "gh": 'echo "gh $*" >> "$CALLS"\n'
    'case "$1 $2" in\n'
    '"api repos/"*) printf "%s" "$DIGEST" ;;\n'
    '"release download")\n'
    '  while [ "$1" != --dir ]; do shift; done\n'
    '  cp "$PUBLISHED" "$2/Flint-aarch64.dmg" ;;\n'
    "*) exit 1 ;;\n"
    "esac",
    "hdiutil": 'echo "hdiutil $1" >> "$CALLS"\n'
    'if [ "$1" = attach ]; then\n'
    '  while [ "$1" != -mountpoint ]; do shift; done\n'
    '  echo "$2" > "$CALLS.mount"\n'
    '  mkdir -p "$2/Flint.app/Contents/MacOS"\n'
    '  cp "$PROGRAM" "$2/Flint.app/Contents/MacOS/flint"\n'
    "fi",
}
SMOKE_TEST = (
    'echo "test-mac-app $(cat "$1")" >> "$CALLS"\n'
    'mkdir -p "$2"\n'
    'echo picture > "$2/window.png"\n'
    '[ ! -e "$FAIL" ]'
)


def write_script(path, body):
    path.write_text(f"#!/usr/bin/env bash\nset -eu\n{body}\n", encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class VerifyMacReleaseTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        commands = root / "bin"
        self.script = root / "script" / "verify-mac-release"
        for path in (commands, self.script.parent):
            path.mkdir()
        shutil.copy2(SCRIPT_DIRECTORY / "verify-mac-release", self.script)
        write_script(self.script.parent / "test-mac-app", SMOKE_TEST)
        for name, body in COMMANDS.items():
            write_script(commands / name, body)
        self.calls = root / "calls"
        self.published = root / "published.dmg"
        self.program = root / "program"
        self.output = root / "screenshots"
        self.published.write_bytes(TESTED)
        self.program.write_bytes(b"\x00version 1.2.3\x00" + COMMIT.encode() + b"\x00")
        self.environment = {
            **os.environ,
            "PATH": f"{commands}:{os.environ['PATH']}",
            "CALLS": str(self.calls),
            "PUBLISHED": str(self.published),
            "PROGRAM": str(self.program),
            "DIGEST": f"sha256:{CHECKSUM}",
            "FAIL": str(root / "fail"),
        }

    def verify(self, tag=TAG, commit=COMMIT, checksum=CHECKSUM):
        self.calls.write_text("")
        return subprocess.run(
            [str(self.script), tag, commit, checksum, str(self.output)],
            env=self.environment,
            capture_output=True,
            text=True,
        )

    def assert_cleaned_up(self):
        calls = self.calls.read_text().splitlines()
        self.assertEqual(calls.count("hdiutil attach"), calls.count("hdiutil detach"), calls)
        mount = Path(f"{self.calls}.mount")
        if mount.exists():
            self.assertFalse(Path(mount.read_text().strip()).parent.exists())

    def test_a_matching_download_of_the_tag_is_started(self):
        completed = self.verify()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        calls = self.calls.read_text().splitlines()
        download = [call for call in calls if call.startswith("gh release")]
        self.assertEqual(len(download), 1, calls)
        self.assertIn(f"download {TAG} --pattern Flint-aarch64.dmg", download[0])
        self.assertIn(f"test-mac-app {TESTED.decode()}", calls)
        self.assertTrue((self.output / "window.png").exists())
        self.assert_cleaned_up()

    def test_a_wrong_release_fails_and_names_its_tag(self):
        other = hashlib.sha256(b"another build").hexdigest()
        cases = {
            "different digest": ({"DIGEST": f"sha256:{other}"}, {}, "digest"),
            "missing digest": ({"DIGEST": ""}, {}, "no digest"),
            "checksum of another build": ({}, {"checksum": other}, "tested"),
            "no checksum from the build": ({}, {"checksum": ""}, "checksum"),
            "stale program": ({}, {"commit": "f" * 40}, "was not built from"),
        }
        for name, (environment, arguments, reason) in cases.items():
            with self.subTest(name):
                original = dict(self.environment)
                self.environment.update(environment)
                completed = self.verify(**arguments)
                self.environment = original
                self.assertNotEqual(completed.returncode, 0)
                self.assertIn(reason, completed.stderr)
                self.assertIn(TAG, completed.stderr)
                self.assertNotIn("test-mac-app", self.calls.read_text())
                self.assert_cleaned_up()

    def test_a_failed_smoke_test_fails_and_keeps_the_screenshots(self):
        Path(self.environment["FAIL"]).touch()
        completed = self.verify()
        self.assertNotEqual(completed.returncode, 0)
        self.assertIn(TAG, completed.stderr)
        self.assertTrue((self.output / "window.png").exists())
        self.assert_cleaned_up()

    def test_it_only_reads_from_github(self):
        self.verify()
        for call in self.calls.read_text().splitlines():
            if call.startswith("gh "):
                self.assertRegex(call, r"^gh (api repos/\S+/releases/tags/v1\.2\.3 --jq |release download )")


if __name__ == "__main__":
    unittest.main()
