import hashlib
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
    "verify-mac-release": 'echo "verify $1 $2 $3" >> "$CALLS"\n[ ! -e "$FAIL/verify" ]',
    "publish-mac-release": 'if [ "$1" = --check ]; then echo "Next release: v9.9.9"; exit 0; fi\n'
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

    def verification(self):
        commit = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=self.checkout, capture_output=True, text=True, check=True
        ).stdout.strip()
        checksum = hashlib.sha256(b"app of build 1\n").hexdigest()
        return f"verify v9.9.9 {commit} {checksum}"

    def test_the_app_that_was_tested_is_the_one_that_is_published(self):
        completed, calls = self.publish()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(
            calls,
            ["tests --macos --all", "build", "app app of build 1", "publish app of build 1", self.verification()],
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
        self.assertEqual(calls, ["publish app of build 1", self.verification()])

    def test_a_published_file_that_fails_verification_fails_the_publication(self):
        (self.failures / "verify").touch()
        completed, _ = self.publish()
        self.assertNotEqual(completed.returncode, 0)
        self.assertIn(f"script/{self.verification().replace('verify', 'verify-mac-release', 1)}", completed.stderr)

    def test_a_build_made_without_publishing_is_published_later(self):
        completed, calls = self.publish("--build-only")
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(calls, ["tests --macos --all", "build", "app app of build 1"])
        _, calls = self.publish()
        self.assertEqual(calls, ["publish app of build 1", self.verification()])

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


class PublishMacReleaseTest(unittest.TestCase):
    """The release script with a GitHub that may already have the tag of this version."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        commands = root / "bin"
        self.checkout = root / "checkout"
        for path in (commands, self.checkout / "script", self.checkout / "crates" / "zed"):
            path.mkdir(parents=True)
        shutil.copy2(SCRIPT_DIRECTORY / "publish-mac-release", self.checkout / "script")
        (self.checkout / "crates" / "zed" / "Cargo.toml").write_text('version = "1.2.3"\n')
        write_script(
            commands / "gh",
            'echo "$*" >> "$CALLS"\n'
            'case "$*" in\n'
            '*matching-refs*) printf "%s" "$TAGGED" ;;\n'
            '*releases/tags/*) printf "%s" "$DIGEST" ;;\n'
            "esac",
        )
        self.disk_image = root / "Flint-aarch64.dmg"
        self.disk_image.write_bytes(b"disk image")
        self.calls = root / "calls"
        self.outputs = root / "outputs"
        self.environment = {
            **os.environ,
            "PATH": f"{commands}:{os.environ['PATH']}",
            "CALLS": str(self.calls),
            "GITHUB_OUTPUT": str(self.outputs),
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "TAGGED": "",
            "DIGEST": "",
        }
        identity = ("-c", "user.name=Test", "-c", "user.email=test@example.com")
        for arguments in (("init", "--quiet"), ("add", "--all"), ("commit", "--quiet", "--message", "First")):
            subprocess.run(["git", *identity, *arguments], cwd=self.checkout, env=self.environment, check=True)
        self.commit = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=self.checkout, capture_output=True, text=True, check=True
        ).stdout.strip()

    def release(self, *arguments):
        self.calls.write_text("")
        self.outputs.write_text("")
        completed = subprocess.run(
            [str(self.checkout / "script" / "publish-mac-release"), *arguments],
            env=self.environment,
            capture_output=True,
            text=True,
        )
        created = [call for call in self.calls.read_text().splitlines() if call.startswith("release create")]
        return completed, created, self.outputs.read_text()

    def test_a_new_release_passes_its_tag_on(self):
        completed, created, outputs = self.release(self.commit, str(self.disk_image))
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(len(created), 1)
        self.assertEqual(outputs, "tag=v1.2.3\n")

    def test_a_release_that_is_already_there_is_passed_on_to_verification(self):
        self.environment["TAGGED"] = self.commit
        self.environment["DIGEST"] = f"sha256:{hashlib.sha256(b'disk image').hexdigest()}"
        completed, created, outputs = self.release(self.commit, str(self.disk_image))
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertEqual(created, [])
        self.assertEqual(outputs, "tag=v1.2.3\n")

    def test_another_release_of_the_same_version_is_refused(self):
        ours = f"sha256:{hashlib.sha256(b'disk image').hexdigest()}"
        cases = {
            "other file": (self.commit, "sha256:" + "0" * 64),
            "no digest": (self.commit, ""),
            "other commit": ("f" * 40, ours),
        }
        for name, (tagged, digest) in cases.items():
            with self.subTest(name):
                self.environment.update(TAGGED=tagged, DIGEST=digest)
                completed, created, outputs = self.release(self.commit, str(self.disk_image))
                self.assertNotEqual(completed.returncode, 0)
                self.assertIn("already published", completed.stderr)
                self.assertEqual((created, outputs), ([], ""))
        completed, _, _ = self.release("--check", self.commit)
        self.assertNotEqual(completed.returncode, 0)


if __name__ == "__main__":
    unittest.main()
