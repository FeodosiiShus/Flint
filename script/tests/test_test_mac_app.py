import json
import os
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent.parent
UI_SCRIPT = SCRIPT_DIRECTORY / "ui-scripts" / "surfaces.json"
CAPTURES = [
    step["capture"]["name"]
    for step in json.loads(UI_SCRIPT.read_text(encoding="utf-8"))["steps"]
    if "capture" in step
]

COMMANDS = {
    "hdiutil": 'if [ "$1" = attach ]; then\n'
    '  while [ "$1" != -mountpoint ]; do shift; done\n'
    '  mkdir -p "$2"\n'
    '  cp -R "$APP" "$2/Flint.app"\n'
    "fi",
    "ditto": 'cp -R "$1" "$2"',
    "codesign": "true",
}
SAVE_SCREENSHOTS = "\n".join(
    f'touch "$FLINT_UI_SCRIPT_OUTPUT/{capture}.png"' for capture in CAPTURES
)
WRITE_LOG = 'mkdir -p "$HOME/Library/Logs/Flint"\necho "from the log" > "$HOME/Library/Logs/Flint/Flint.log"'


def write_script(path, body):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(f"#!/usr/bin/env bash\nset -eu\n{body}\n", encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class TestMacAppTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        self.script = root / "script" / "test-mac-app"
        self.programs = root / "Flint.app" / "Contents" / "MacOS"
        self.output = root / "output"
        self.log = root / "home" / "Library" / "Logs" / "Flint" / "Flint.log"
        self.disk_image = root / "Flint-aarch64.dmg"
        self.disk_image.touch()
        shutil.copytree(SCRIPT_DIRECTORY / "ui-scripts", self.script.parent / "ui-scripts")
        shutil.copy2(SCRIPT_DIRECTORY / "test-mac-app", self.script)
        write_script(self.script.parent / "verify-macos-document-icon", "true")
        for name, body in COMMANDS.items():
            write_script(root / "bin" / name, body)
        for name in ("git", "cli"):
            write_script(self.programs / name, "true")
        self.environment = {
            **os.environ,
            "PATH": f"{root / 'bin'}:{os.environ['PATH']}",
            "HOME": str(root / "home"),
            "APP": str(root / "Flint.app"),
        }

    def run_with_app(self, body):
        write_script(self.programs / "flint", body)
        return subprocess.run(
            [str(self.script), str(self.disk_image), str(self.output)],
            env=self.environment,
            capture_output=True,
            text=True,
        )

    def test_an_app_that_saves_all_screenshots_passes(self):
        completed = self.run_with_app(f"{WRITE_LOG}\n{SAVE_SCREENSHOTS}")
        self.assertEqual(completed.returncode, 0, completed.stderr)

    def test_a_failure_shows_the_log_of_the_app_and_keeps_it(self):
        failures = {
            "crash": f"{WRITE_LOG}\nexit 1",
            "failed step": f'{WRITE_LOG}\n{SAVE_SCREENSHOTS}\necho broken > "$FLINT_UI_SCRIPT_OUTPUT/error.txt"',
            "no screenshots": WRITE_LOG,
        }
        for name, body in failures.items():
            with self.subTest(name):
                completed = self.run_with_app(body)
                self.assertEqual(completed.returncode, 1)
                self.assertIn("from the log", completed.stderr)
                self.assertEqual((self.output / "Flint.log").read_text(), "from the log\n")

    def test_the_log_of_an_earlier_run_is_not_shown(self):
        self.log.parent.mkdir(parents=True)
        self.log.write_text("from another day\n")
        os.utime(self.log, (0, 0))
        completed = self.run_with_app("echo cannot start >&2\nexit 1")
        self.assertEqual(completed.returncode, 1)
        self.assertIn("cannot start", completed.stderr)
        self.assertNotIn("from another day", completed.stderr)
        self.assertFalse((self.output / "Flint.log").exists())


if __name__ == "__main__":
    unittest.main()
