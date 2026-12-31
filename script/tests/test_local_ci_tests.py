import os
import re
import shutil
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
if [ "$2" = metadata ]; then
  echo '{"packages": [
    {"name": "markdown_preview", "dependencies": [{"name": "markdown", "path": "crates/markdown", "kind": null}]},
    {"name": "only_its_tests", "dependencies": [{"name": "markdown", "path": "crates/markdown", "kind": "dev"}]}]}'
  exit
fi
echo "$RUSTC" > "$FAKE_COMPILER"
echo "$*" >> "$FAKE_COMPILER.calls"
echo "Compiling a crate"
echo "error: a mistake"
echo "${FAKE_RESULT:-}"
# Cargo starts the tests with this.
runner="CARGO_TARGET_$(uname -m | tr '[:lower:]' '[:upper:]')_UNKNOWN_LINUX_GNU_RUNNER"
if [ -n "${FAKE_HANG:-}" ]; then ${!runner} sleep 60; exit; fi
exit "${FAKE_EXIT:-0}"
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

    def test_an_agent_task_runs_the_same_tests_of_the_same_code_once(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, tools = root / "repository", root / "tools"
        tools.mkdir()
        for name, content in (("rustup", FAKE_RUSTUP), ("cargo", FAKE_CARGO)):
            (tools / name).write_text(content)
            (tools / name).chmod(0o755)
        (tools / "checks").write_text('#!/usr/bin/env bash\necho "markdown.rs is too long"\n')
        (tools / "checks").chmod(0o755)
        source = SCRIPT_DIRECTORY.parent
        for name in (
            "script/local-ci-tests",
            "script/agent-test",
            "script/agent-when-green",
            "rust-toolchain.toml",
            "tooling/lints/rust-toolchain.toml",
        ):
            (repository / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(source / name, repository / name)
        code = repository / "crates/markdown/src/markdown.rs"
        code.parent.mkdir(parents=True)
        code.write_text("one")

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        environment = dict(
            os.environ,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_COMPILER=str(tools / "compiler"),
            FAKE_EXIT="101",
            AGENT_TASK_WORK=str(root / "work"),
            AGENT_TASK_BASE="HEAD",
            AGENT_TASK_ERRORS="^error",
            AGENT_TASK_CRATES="editor git_ui",
            AGENT_TASK_CHECKS=str(tools / "checks"),
            AGENT_TASK_SINCE="HEAD",
            AGENT_TASK_TOO_LONG="move something out",
        )

        def run(*tests):
            command = ["script/local-ci-tests", "-p", "markdown", "--", *tests]
            result = subprocess.run(
                command, cwd=repository, env=environment, capture_output=True, text=True
            )
            self.assertEqual(result.returncode, 101, result.stderr)
            # The answer is what matters, and the rest is in the file that it names.
            self.assertIn("error: a mistake", result.stdout)
            self.assertNotIn("Compiling", result.stdout)
            self.assertIn("markdown.rs is too long", result.stdout)
            self.assertIn("error: a mistake", (root / "work/runs/red").read_text())
            return (tools / "compiler.calls").read_text().splitlines()

        self.assertEqual(len(run("a", "b")), 1)
        self.assertEqual(len(run("a", "b")), 1, "nothing changed")
        self.assertEqual(len(run("c")), 2, "another test")
        code.write_text("two")
        calls = run("a", "b")
        self.assertEqual(len(calls), 3, "the code changed")
        # Only what the task changes is built incrementally: the rest comes from the build of CI.
        # The crates that the task names are part of that from the start.
        self.assertNotIn("package.markdown", calls[0])
        self.assertIn("profile.dev.package.git_ui.incremental=true", calls[0])
        self.assertIn("profile.dev.package.markdown.incremental=true", calls[2])
        # Cargo compiles these again as well after each change.
        self.assertIn("profile.dev.package.markdown_preview.incremental=true", calls[2])
        self.assertNotIn("only_its_tests", calls[2])
        # The other tests of the crate must not start with a build of their own.
        subprocess.run(
            ["script/local-ci-tests", "nextest", "-p", "markdown", "-E", "all()"],
            cwd=repository, env={name: value for name, value in environment.items() if name != "AGENT_TASK_WORK"},
        )
        calls = (tools / "compiler.calls").read_text().splitlines()
        self.assertEqual(calls.pop(), calls[-1].replace(" test ", " nextest run ").replace("-- a b", "-E all()"))
        (tools / "compiler.calls").write_text("\n".join(calls) + "\n")
        git("commit", "--quiet", "--all", "--message", "The same code")
        self.assertEqual(len(run("a", "b")), 3, "a commit changes no code")
        environment["PENDING_TRACES"] = "1"
        self.assertEqual(len(run("a", "b")), 4, "the output shows more now")
        for whole_crate in (["-p", "markdown"], ["-p", "markdown", "--", "--test-threads", "1"]):
            result = subprocess.run(
                ["script/local-ci-tests", *whole_crate], cwd=repository, env=environment, capture_output=True, text=True
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("Name the tests of this change", result.stderr)
        self.assertEqual(len((tools / "compiler.calls").read_text().splitlines()), 4)
        environment.update(FAKE_HANG="1", TEST_SECONDS="1", AGENT_TASK_ERRORS="^timeout: ")
        result = subprocess.run(
            ["script/local-ci-tests", "-p", "markdown", "--", "hangs"],
            cwd=repository, env=environment, capture_output=True, text=True, timeout=30,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("timeout: sending signal", result.stdout)
        environment.pop("FAKE_HANG")
        environment["FAKE_EXIT"] = "0"
        subprocess.run(["script/local-ci-tests", "-p", "markdown", "--", "green"], cwd=repository, env=environment, check=True)
        self.assertFalse((root / "work/runs/red").exists(), "the last run was green")

        environment["FAKE_RESULT"] = "test tests::green ... ok"
        code.write_text("слово 🔥")
        subprocess.run(["script/local-ci-tests", "-p", "markdown", "--", "green"], cwd=repository, env=environment, check=True)
        environment.update(FAKE_RESULT="test tests::green ... FAILED", FAKE_EXIT="101", AGENT_TASK_ERRORS="^error")
        code.write_text("broken")
        run("green")
        red = (root / "work/runs/red").read_text()
        self.assertIn("- tests::green: passed in this round with other code", red)
        since = re.search(r"git diff \w+", red).group().split()
        changed = subprocess.run(since, cwd=repository, check=True, capture_output=True, text=True).stdout
        self.assertIn("-слово 🔥\n", changed)
        self.assertIn("+broken\n", changed)


if __name__ == "__main__":
    unittest.main()
