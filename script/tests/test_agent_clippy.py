import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Stands in for Clippy: rejects the word "wrong", once for the crate and once for its tests, reports the
# word "unwrap" as the code rules are reported, and needs the environment of the job "Clippy".
FAKE_CARGO = """#!/usr/bin/env python3
import json, os, pathlib, sys

if os.environ.get("RUSTUP_TOOLCHAIN") or os.environ.get("CARGO_UNSTABLE_FEATURE_UNIFICATION"):
    sys.exit(1)
if not pathlib.Path("target/build").is_file():
    sys.exit("error: everything has to be built")
pathlib.Path("target/arguments").write_text("\\n".join(sys.argv[sys.argv.index("--") + 1 :]) + "\\n")


def say(level, code, message, file, line):
    span = {"file_name": file, "line_start": line, "line_end": line, "column_start": 1, "is_primary": True}
    rendered = f"{level}: {message}\\n --> {file}:{line}\\n\\n"
    diagnostic = {"level": level, "code": code and {"code": code}, "message": message, "spans": [span], "rendered": rendered}
    # Without spaces, as cargo writes it.
    print(json.dumps({"reason": "compiler-message", "message": diagnostic}, separators=(",", ":")))


say("warning", None, "only a warning", "src/old.rs", 1)
failed = False
for file in sorted(map(str, pathlib.Path("src").glob("*.rs"))):
    text = pathlib.Path(file).read_text()
    if "unwrap" in text:
        say("warning", "clippy::unwrap_used", "called `unwrap`", file, 1)
    if "loud" in text:
        # Thousands of different errors, far more than a pipe holds.
        for number in range(1, 4001):
            say("error", None, f"слово 🔥 {number}", file, number)
        failed = True
    elif "wrong" in text:
        for _ in range(2):
            say("error", None, "do not write that", file, 1)
        failed = True
if failed:
    sys.stdout.flush()
    print("error: could not compile", file=sys.stderr)
    sys.exit(101)
"""

# Stands in for cargo-fixit: keeps what it is shown, and corrects nothing.
FAKE_FIXIT = """#!/usr/bin/env bash
"$CARGO" clippy --message-format=json > target/shown
"""


class AgentClippyTest(unittest.TestCase):
    def repository(self):
        """A repository with a file that Clippy accepts, and a run of the script on what is in it now."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, tools, build, work = (root / name for name in ("repository", "tools", "build", "work"))
        for path in (repository / "src", repository / "script", tools, build / "target", work):
            path.mkdir(parents=True)
        (tools / "cargo").write_text(FAKE_CARGO)
        (tools / "cargo").chmod(0o755)
        fixit = build / "cargo-fixit/bin/cargo-fixit"
        fixit.parent.mkdir(parents=True)
        fixit.write_text(FAKE_FIXIT)
        fixit.chmod(0o755)
        shutil.copy2(SCRIPT_DIRECTORY / "check-code-rules", repository / "script")
        for folder in ("bin", "src"):
            path = Path("tooling/fast-lints") / folder
            shutil.copytree(SCRIPT_DIRECTORY.parent / path, repository / path)
        (repository / "tooling/fast-lints/package.json").write_text('{"type": "module"}')
        (build / "target/build").write_text("")
        (repository / ".gitignore").write_text("target\n")
        (repository / "src/old.rs").write_text("right\n")
        (repository / "script/ci-source-times").write_text("#!/usr/bin/env bash\n")
        (repository / "script/ci-source-times").chmod(0o755)

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        environment = dict(
            os.environ,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            RUSTUP_TOOLCHAIN="nightly",
            CARGO_UNSTABLE_FEATURE_UNIFICATION="true",
            AGENT_TASK_BASE="HEAD",
        )

        def clippy():
            git("add", "--all")
            result = subprocess.run(
                [str(SCRIPT_DIRECTORY / "agent-clippy"), str(build), str(work)],
                cwd=repository,
                env=environment,
                capture_output=True,
                text=True,
                # A cut by bytes can end in the middle of a letter.
                errors="replace",
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout

        return repository, clippy

    def test_it_says_each_error_of_the_current_code_once(self):
        repository, clippy = self.repository()
        self.assertEqual(clippy(), "")
        (repository / "src/new.rs").write_text("wrong 🙂 неверно\n")
        said = clippy()
        self.assertEqual(said.count("error: do not write that"), 1, said)
        self.assertIn("src/new.rs", said)
        self.assertNotIn("only a warning", said)
        self.assertNotIn("could not compile", said)
        (repository / "src/new.rs").rename(repository / "src/moved.rs")
        self.assertIn("src/moved.rs", clippy())
        (repository / "src/moved.rs").unlink()
        self.assertEqual(clippy(), "", "the file is gone")

    def test_a_code_rule_is_an_error_with_the_arguments_of_the_job_and_is_not_corrected(self):
        repository, clippy = self.repository()
        (repository / "src/new.rs").write_text("unwrap 🙂 неверно\n")
        said = clippy()
        self.assertIn("error: src/new.rs:1: unwrap_used", said)
        self.assertNotIn("the compiler ended", said)
        copy = repository.parent / "build/code"
        arguments = subprocess.run(
            ["bash", "script/check-code-rules", "--arguments"], cwd=copy, capture_output=True, text=True, check=True
        ).stdout
        self.assertEqual((copy / "target/arguments").read_text(), arguments)
        shown = (copy / "target/shown").read_text()
        self.assertIn("only a warning", shown)
        self.assertNotIn("unwrap_used", shown)

    def test_very_many_errors_are_cut(self):
        repository, clippy = self.repository()
        (repository / "src/new.rs").write_text("wrong loud\n")
        said = clippy()
        self.assertTrue(said.startswith("Clippy says:\nerror: слово 🔥 1\n"), said[:200])
        # The replaced half of a letter can take two bytes more.
        self.assertAlmostEqual(len(said.removeprefix("Clippy says:\n").encode()), 16000, delta=2)


if __name__ == "__main__":
    unittest.main()
