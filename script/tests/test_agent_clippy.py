import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Stands in for Clippy: rejects the word "wrong", once for the crate and once for its tests, and needs
# the environment of the job "Clippy", not the one of the tests.
FAKE_CARGO = """#!/usr/bin/env bash
test -z "${RUSTUP_TOOLCHAIN:-}${CARGO_UNSTABLE_FEATURE_UNIFICATION:-}"
test -f target/build || { echo "error: everything has to be built"; exit 1; }
echo "warning: only a warning"
echo
if ! grep -rn wrong src; then exit; fi
# Thousands of different errors, far more than a pipe holds.
if grep -rq loud src; then
    for number in {1..4000}; do printf 'error: слово 🔥 %s\\n --> src/new.rs:%s\\n\\n' "$number" "$number"; done
    exit 101
fi
for _ in 1 2; do printf 'error: do not write that\\n --> %s\\n\\n' "$(grep -rln wrong src)"; done
echo "error: could not compile"
exit 101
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

    def test_very_many_errors_are_cut(self):
        repository, clippy = self.repository()
        (repository / "src/new.rs").write_text("wrong loud\n")
        said = clippy()
        self.assertTrue(said.startswith("Clippy says:\nerror: слово 🔥 1\n"), said[:200])
        # The replaced half of a letter can take two bytes more.
        self.assertAlmostEqual(len(said.removeprefix("Clippy says:\n").encode()), 16000, delta=2)


if __name__ == "__main__":
    unittest.main()
