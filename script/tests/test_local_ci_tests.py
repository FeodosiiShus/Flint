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
            "script/agent-test.toml",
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
        for call in calls:
            self.assertIn("agent-test.toml --profile agent", call, "a test that hangs is stopped alone")
        # The other tests of the crate must not start with a build of their own.
        subprocess.run(
            ["script/local-ci-tests", "nextest", "-p", "markdown", "-E", "all()"],
            cwd=repository, env={name: value for name, value in environment.items() if name != "AGENT_TASK_WORK"},
        )
        calls = (tools / "compiler.calls").read_text().splitlines()
        whole_crate = re.sub(r"--color never .* --profile agent ", "", calls[-2]).replace("-- a b", "-E all()")
        self.assertEqual(calls.pop(), whole_crate)
        (tools / "compiler.calls").write_text("\n".join(calls) + "\n")
        git("commit", "--quiet", "--all", "--message", "The same code")
        self.assertEqual(len(run("a", "b")), 3, "a commit changes no code")
        environment["PENDING_TRACES"] = "1"
        self.assertEqual(len(run("a", "b", "--test-threads", "1", "--", "--nocapture")), 4, "the output shows more now")
        # cargo-nextest refuses the number of threads there.
        self.assertTrue((tools / "compiler.calls").read_text().endswith(" -- a b --nocapture\n"))
        for whole_crate in (["-p", "markdown"], ["-p", "markdown", "--", "--test-threads", "1"]):
            result = subprocess.run(
                ["script/local-ci-tests", *whole_crate], cwd=repository, env=environment, capture_output=True, text=True
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("Name the tests of this change", result.stderr)
        self.assertEqual(len((tools / "compiler.calls").read_text().splitlines()), 4)
        environment["FAKE_RESULT"] = (
            "        PASS [   9.900s] (1/3) markdown tests::quick\n"
            "        PASS [  12.300s] (2/3) markdown tests::slow\n"
            "     TIMEOUT [  30.004s] (3/3) markdown tests::hangs"
        )
        result = subprocess.run(
            ["script/local-ci-tests", "-p", "markdown", "--", "hangs"],
            cwd=repository, env=environment, capture_output=True, text=True,
        )
        self.assertIn("- tests::slow: 12.3", result.stdout)
        self.assertIn("- tests::hangs: 30.0", result.stdout)
        self.assertNotIn("- tests::quick", result.stdout)
        self.assertIn("test tests::hangs ... FAILED\n", (root / "work/runs/red").read_text())
        environment["FAKE_EXIT"] = "0"
        subprocess.run(["script/local-ci-tests", "-p", "markdown", "--", "green"], cwd=repository, env=environment, check=True)
        self.assertFalse((root / "work/runs/red").exists(), "the last run was green")

        environment["FAKE_RESULT"] = "        PASS [   0.005s] (1/1) markdown tests::green"
        code.write_text("слово 🔥")
        subprocess.run(["script/local-ci-tests", "-p", "markdown", "--", "green"], cwd=repository, env=environment, check=True)
        environment.update(FAKE_RESULT="        FAIL [   0.005s] (1/1) markdown tests::green", FAKE_EXIT="101", AGENT_TASK_ERRORS="^error")
        code.write_text("broken")
        run("green")
        red = (root / "work/runs/red").read_text()
        self.assertIn("- tests::green: passed in this round with other code", red)
        since = re.search(r"git diff \w+", red).group().split()
        changed = subprocess.run(since, cwd=repository, check=True, capture_output=True, text=True).stdout
        self.assertIn("-слово 🔥\n", changed)
        self.assertIn("+broken\n", changed)

        # One session changed a hanging test 35 times, and waited 30 seconds for each.
        environment.update(FAKE_RESULT="     TIMEOUT [  30.004s] (1/1) markdown tests::new_one", AGENT_TASK_SINCE="HEAD")

        def answer(text, test="new_one"):
            code.write_text(text)
            return subprocess.run(
                ["script/local-ci-tests", "-p", "markdown", "--", test],
                cwd=repository, env=environment, capture_output=True, text=True,
            ).stdout

        told = []
        for attempt in range(5):
            told.append(answer(f"попытка {attempt} 🔥"))
            settings = (root / "work/runs/agent-test.toml").read_text()
            self.assertEqual('filter = "test(=tests::new_one)"' in settings, attempt > 0, "it has hung before")
        self.assertEqual(["tests::new_one: red 4 times in a row" in text for text in told], [False, False, False, True, False])
        self.assertIn("tests::new_one: red 5 times in a row", told[4])
        self.assertIn("stopped after 10 seconds", told[1])
        self.assertIn("red 5 times in a row", answer("попытка 4 🔥"), "the same result doesn't count twice")
        environment.update(FAKE_RESULT="        PASS [   0.005s] (1/1) markdown tests::new_one", FAKE_EXIT="0")
        answer("right")
        environment.update(FAKE_RESULT="        FAIL [   0.005s] (1/1) markdown tests::new_one", FAKE_EXIT="101")
        self.assertNotIn("in a row", answer("wrong again"), "it was green in between")
        # A test of main may need its time on a busy machine.
        code.write_text("fn old_one() {}")
        git("commit", "--quiet", "--all", "--message", "A test of main")
        environment["FAKE_RESULT"] = "     TIMEOUT [  30.004s] (1/1) markdown tests::old_one"
        for text in ("fn old_one() {1}", "fn old_one() {2}"):
            answer(text, "old_one")
        self.assertNotIn("old_one", (root / "work/runs/agent-test.toml").read_text())
        # A session shortened a wait of such a test, and the review rejected the whole change for it.
        environment["FAKE_RESULT"] = (
            "        PASS [  11.300s] (1/2) markdown tests::old_one\n"
            "        PASS [  12.300s] (2/2) markdown tests::new_one"
        )
        advice = answer("fn old_one() {3}", "one").partition("These tests are slow")[2]
        mine, _, others = advice.partition("already on main")
        self.assertIn("- tests::new_one: 12.3", mine)
        self.assertNotIn("old_one", mine)
        self.assertIn("- tests::old_one: 11.3", others)


if __name__ == "__main__":
    unittest.main()
