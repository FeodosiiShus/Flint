import os
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent.parent
DMG = "target/aarch64-apple-darwin/release/Flint-aarch64.dmg"

STUBS = {
    "local-ci-tests": 'echo "tests $*" >> "$CALLS"\n[ ! -e "$FAIL/tests" ]',
    "bundle-mac": 'echo "build${CARGO_TARGET_DIR:-}${RUSTC:-}" >> "$CALLS"\n[ ! -e "$FAIL/build" ]\n'
    "programs=target/aarch64-apple-darwin/release/dmg/Flint.app/Contents/MacOS\n"
    'mkdir -p "$programs"\n'
    '[ -e "$FAIL/stale" ] || git rev-parse HEAD > "$programs/flint"\n'
    f'echo "app of build $(grep -c build "$CALLS")" > {DMG}',
    "test-mac-app": 'echo "app $(cat "$1")" >> "$CALLS"\n[ ! -e "$FAIL/app" ]',
    "publish-mac-release": 'if [ "$1" = --check ]; then exit 0; fi\n'
    'echo "publish $(cat "$2")" >> "$CALLS"\n[ ! -e "$FAIL/publish" ]',
}
COMMANDS = {
    "uname": 'if [ "$1" = -m ]; then echo arm64; else echo Darwin; fi',
    "rustup": "true",
    "xcrun": "true",
    "gh": "true",
}


def write_script(path, body):
    path.write_text(f"#!/usr/bin/env bash\nset -eu\n{body}\n", encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class PublishMacTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        self.checkout = root / "checkout"
        self.calls = root / "calls"
        self.failures = root / "failures"
        commands = root / "bin"
        for path in (self.checkout / "script", self.failures, commands, root / "home"):
            path.mkdir(parents=True)
        self.calls.touch()
        shutil.copy2(SCRIPT_DIRECTORY / "publish-mac", self.checkout / "script" / "publish-mac")
        for name, body in STUBS.items():
            write_script(self.checkout / "script" / name, body)
        for name, body in COMMANDS.items():
            write_script(commands / name, body)
        (self.checkout / ".gitignore").write_text("target\n")
        self.environment = {
            **os.environ,
            "PATH": f"{commands}:{os.environ['PATH']}",
            "HOME": str(root / "home"),
            "CALLS": str(self.calls),
            "FAIL": str(self.failures),
            "FLINT_PUBLISH_WORKTREE": str(root / "publish"),
            "GIT_CONFIG_GLOBAL": "/dev/null",
        }
        origin = root / "origin.git"
        self.git("init", "--quiet", "--bare", "--initial-branch=main", str(origin), directory=root)
        self.git("init", "--quiet", "--initial-branch=main")
        self.git("remote", "add", "origin", str(origin))
        self.push("First")

    def git(self, *arguments, directory=None):
        identity = ("-c", "user.name=Test", "-c", "user.email=test@example.com")
        subprocess.run(
            ["git", *identity, *arguments],
            cwd=directory or self.checkout,
            env=self.environment,
            check=True,
        )

    def push(self, message):
        self.git("add", "--all")
        self.git("commit", "--quiet", "--allow-empty", "--message", message)
        self.git("push", "--quiet", "origin", "HEAD:main")

    def publish(self, *arguments):
        completed = subprocess.run(
            [str(self.checkout / "script" / "publish-mac"), *arguments],
            cwd=self.checkout,
            env=self.environment,
            capture_output=True,
            text=True,
        )
        calls = self.calls.read_text().splitlines()
        self.calls.write_text("")
        return completed, calls

    def test_the_app_that_was_tested_is_the_one_that_is_published(self):
        completed, calls = self.publish()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(
            calls, ["tests --macos --all", "build", "app app of build 1", "publish app of build 1"]
        )

    def test_a_failed_test_publishes_nothing(self):
        for failure in ("tests", "app"):
            (self.failures / failure).touch()
            completed, calls = self.publish()
            self.assertNotEqual(completed.returncode, 0)
            self.assertFalse([call for call in calls if call.startswith("publish")], calls)
            (self.failures / failure).unlink()

    def test_an_app_of_another_commit_is_not_published(self):
        self.publish("--build-only")
        self.push("Second")
        (self.failures / "stale").touch()
        completed, calls = self.publish()
        self.assertNotEqual(completed.returncode, 0)
        self.assertIn("was not built from", completed.stderr)
        self.assertFalse([call for call in calls if call.startswith("publish")], calls)

    def test_cargo_settings_of_the_shell_do_not_reach_the_build(self):
        self.environment.update(CARGO_TARGET_DIR="/elsewhere", RUSTC="/other/rustc")
        completed, calls = self.publish()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertIn("build", calls)

    def test_publishing_again_after_a_failed_upload_does_not_build_again(self):
        (self.failures / "publish").touch()
        completed, _ = self.publish()
        self.assertNotEqual(completed.returncode, 0)
        (self.failures / "publish").unlink()
        completed, calls = self.publish()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(calls, ["publish app of build 1"])

    def test_a_build_made_without_publishing_is_published_later(self):
        completed, calls = self.publish("--build-only")
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(calls, ["tests --macos --all", "build", "app app of build 1"])
        _, calls = self.publish()
        self.assertEqual(calls, ["publish app of build 1"])

    def test_an_app_that_failed_its_test_is_not_reused(self):
        (self.failures / "app").touch()
        self.publish()
        (self.failures / "app").unlink()
        _, calls = self.publish()
        self.assertIn("build", calls)

    def test_a_new_commit_is_built_again(self):
        self.publish("--build-only")
        self.push("Second")
        _, calls = self.publish()
        self.assertIn("build", calls)

    def test_a_changed_disk_image_is_built_again(self):
        self.publish("--build-only")
        disk_image = Path(self.environment["FLINT_PUBLISH_WORKTREE"]) / DMG
        disk_image.write_text("something else")
        _, calls = self.publish()
        self.assertIn("build", calls)
        self.assertNotIn("publish something else", calls)


if __name__ == "__main__":
    unittest.main()
