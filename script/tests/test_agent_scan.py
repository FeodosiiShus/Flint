import os
import random
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# A synthetic canary: no real key is near these tests.
KEY = "sk-canary-0123456789-abcdefghijklmnopqrstuvwxyz"
PROVIDERS = {
    "OPENCODE_API_KEY": KEY,
    "COMMAND_CODE_KEY": "sk-command-canary-0123456789-abcdefghij",
    "AI_GATEWAY_API_KEY": "sk-vercel-canary-0123456789-abcdefghij",
}
WORKFLOW = SCRIPT_DIRECTORY.parent / ".github/workflows/agent-task-round.yml"


def step(name):
    """The text of a step of the workflow of a round."""
    steps = re.split(r"^      - name: ", WORKFLOW.read_text(), flags=re.MULTILINE)
    return next(text for text in steps if text.startswith(name + "\n"))


def binary_patch(folder, before, after):
    """What "git format-patch --binary" says about a file that changes from before to after."""
    def git(*arguments):
        command = ["git", "-c", "user.name=t", "-c", "user.email=t@localhost", *arguments]
        return subprocess.run(command, cwd=folder, check=True, capture_output=True).stdout

    git("init", "--quiet")
    (folder / "data").write_bytes(before)
    git("add", "data")
    git("commit", "--quiet", "--message", "before")
    (folder / "data").write_bytes(after)
    git("commit", "--quiet", "--all", "--message", "Привет 🙂")
    return git("format-patch", "--binary", "--stdout", "HEAD~1")


class AgentScanTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.work = self.root / "agent-task"
        (self.work / "runs").mkdir(parents=True)
        (self.work / "runs/1.log").write_text("Привет 🙂 sk-canary-01234 is too short to be a part\n")

    def scan(self, keys=None):
        """Runs the step of the workflow that the upload of the work folder depends on."""
        (self.root / "pipeline").mkdir(exist_ok=True)
        if not (self.root / "pipeline/script").exists():
            (self.root / "pipeline/script").symlink_to(SCRIPT_DIRECTORY)
        script = textwrap.dedent(step("Search what is uploaded for the key of the model").split("        run: |\n")[1])
        summary = self.root / "summary"
        environment = {name: value for name, value in os.environ.items() if name not in PROVIDERS}
        environment |= {"RUNNER_TEMP": str(self.root), "GITHUB_STEP_SUMMARY": str(summary)}
        environment |= keys if keys is not None else {"OPENCODE_API_KEY": KEY}
        ran = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script], env=environment, capture_output=True, text=True, timeout=60)
        self.summary = summary.read_text() if summary.exists() else ""
        upload = self.root / "upload"
        self.copied = sorted(str(path.relative_to(upload)) for path in upload.rglob("*") if path.is_file())
        return ran

    def test_a_clean_work_folder_is_copied_as_it_is(self):
        (self.work / "history.md").write_text("### Review: PASS\n")
        (self.work / "agent-task.patch").write_bytes(binary_patch(self.root / "agent-task", b"\0" * 40, b"\0\1" * 40))
        for extra in (self.work / ".git", self.work / "data"):
            subprocess.run(["rm", "-rf", str(extra)], check=True)
        ran = self.scan()
        self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
        self.assertEqual(self.copied, ["agent-task.patch", "history.md", "runs/1.log"])
        self.assertEqual((self.root / "upload/agent-task.patch").read_bytes(), (self.work / "agent-task.patch").read_bytes())
        self.assertEqual(self.summary, "### Review: PASS\n")

    def test_what_has_the_key_or_cannot_be_searched_blocks_the_upload(self):
        noise = random.Random(7).randbytes(4000)
        repository = self.root / "repository"

        def patch(before, after):
            repository.mkdir()
            return binary_patch(repository, before, after)

        cases = [
            ("the key in a log", lambda path: path.write_text(f"Bearer {KEY}\n"), KEY),
            ("a part of it, where the log was cut", lambda path: path.write_text(f"… {KEY[-20:]}\n"), KEY),
            ("a line break after the key of the secret", lambda path: path.write_text(KEY), KEY + "\n"),
            ("a new binary file in the patch", lambda path: path.write_bytes(patch(b"\0", b"\0" + KEY.encode())), KEY),
            ("a change of a binary file in the patch", lambda path: path.write_bytes(patch(b"\0" + noise, b"\0" + noise + KEY.encode())), KEY),
            ("a removed binary file, which the patch still holds", lambda path: path.write_bytes(patch(b"\0" + KEY.encode(), b"\0")), KEY),
            ("a patch that can't be read", lambda path: path.write_text("GIT binary patch\nliteral 9\nz????\n\n"), KEY),
            ("a link to a file elsewhere", lambda path: path.symlink_to("/etc/hosts"), KEY),
            ("a pipe", lambda path: os.mkfifo(path), KEY),
        ]
        for name, write, key in cases:
            with self.subTest(name):
                path = self.work / ("contaminated.patch" if "patch" in name else "contaminated.log")
                subprocess.run(["rm", "-rf", str(repository)], check=True)
                write(path)
                (self.work / "history.md").write_text("### Review: PASS\n")
                ran = self.scan({"OPENCODE_API_KEY": key})
                said = ran.stdout + ran.stderr
                self.assertNotEqual(ran.returncode, 0, said)
                self.assertIn(path.name, said)
                self.assertNotIn(KEY[-20:], said)
                self.assertNotIn(KEY[:20], said)
                self.assertEqual((self.copied, self.summary), ([], ""))
                path.unlink()

    def test_a_name_with_the_key_is_not_repeated(self):
        (self.work / KEY).write_text("")
        ran = self.scan()
        self.assertNotEqual(ran.returncode, 0)
        self.assertNotIn(KEY[:20], ran.stdout + ran.stderr)

    def test_without_a_key_to_search_for_nothing_passes(self):
        cases = [
            ("missing", {}),
            ("blank", {"OPENCODE_API_KEY": " \n", "COMMAND_CODE_KEY": "", "AI_GATEWAY_API_KEY": "  "}),
            ("too short to say anything", {"OPENCODE_API_KEY": "a"}),
        ]
        for name, keys in cases:
            with self.subTest(name):
                ran = self.scan(keys)
                self.assertNotEqual(ran.returncode, 0)
                self.assertIn("there is no key to search for", ran.stdout)
                self.assertEqual(self.copied, [])

    def test_each_provider_key_blocks_the_upload(self):
        for name, canary in PROVIDERS.items():
            with self.subTest(name):
                path = self.work / "contaminated.log"
                path.write_text(f"Bearer {canary}\n")
                ran = self.scan({name: canary})
                said = ran.stdout + ran.stderr
                self.assertNotEqual(ran.returncode, 0, said)
                self.assertIn(path.name, said)
                self.assertNotIn(canary[:20], said)
                self.assertNotIn(canary[-20:], said)
                self.assertEqual((self.copied, self.summary), ([], ""))
                path.unlink()

    def test_absent_and_blank_provider_keys_are_skipped(self):
        ran = self.scan({"OPENCODE_API_KEY": KEY, "COMMAND_CODE_KEY": "", "AI_GATEWAY_API_KEY": " \n"})
        self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
        self.assertEqual(self.copied, ["runs/1.log"])

    def test_only_a_searched_copy_is_uploaded(self):
        upload = step("Upload the patch")
        self.assertIn("if: ${{ !cancelled() && steps.scan.outcome == 'success' }}\n", upload)
        self.assertIn("path: ${{ runner.temp }}/upload\n", upload)
        self.assertIn("\n        id: scan\n", step("Search what is uploaded for the key of the model"))


if __name__ == "__main__":
    unittest.main()
