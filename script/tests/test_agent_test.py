"""What script/agent-test tells a session about a run of its tests."""

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Stands in for script/local-ci-tests: prints what cargo would, with its exit code.
FAKE_TESTS = """#!/usr/bin/env bash
cat "$FAKE_LOG"
exit "$FAKE_EXIT"
"""

# The expression of the pipeline itself, so that the two don't drift apart.
ERRORS = re.search(r"AGENT_TASK_ERRORS='(.*)'", (SCRIPT_DIRECTORY / "agent-task").read_text())[1]

NOTHING_RAN = """    Finished `test` profile [unoptimized] target(s) in 3.21s
    Starting 0 tests across 1 binary (12 tests skipped)
error: no tests to run
(hint: use `--no-tests` to customize)
"""


def compiler_error(code, message, place):
    return f"error{code}: {message}\n   --> {place}\n    |\n12  |         self.reopen_all();\n    |              ^^^^\n\n"


BROKEN_BUILD = (
    "   Compiling editor v0.1.0\n"
    + compiler_error("[E0599]", "no method named `reopen_all` found 🙂", "crates/editor/src/editor.rs:12:9")
    + compiler_error("[E0425]", "cannot find value `меню`", "crates/editor/src/menu.rs:40:5")
    + "warning: unused variable: `a`\n  --> crates/editor/src/items.rs:7:13\n\n"
    # The library and its tests are compiled separately and say the same.
    + compiler_error("[E0425]", "cannot find value `меню`", "crates/editor/src/menu.rs:40:5")
    + "error: could not compile `editor` (lib) due to 2 previous errors; 1 warning emitted\n"
)

RED_TESTS = """    Starting 2 tests across 1 binary
        FAIL [   0.005s] (1/2) editor tests::closes_menu
  stderr ───
    thread 'tests::closes_menu' (7) panicked at crates/editor/src/menu.rs:6:9:
    меню 🙂 stays open
    note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
        FAIL [   0.004s] (2/2) editor tests::keeps_text
  stderr ───
    thread 'tests::keeps_text' (8) panicked at crates/editor/src/items.rs:21:5:
    assertion `left == right` failed
      left: 1
     right: 2
error: test run failed
"""


class AgentTestTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.repository, self.work = root / "repository", root / "work"
        (self.repository / "script").mkdir(parents=True)
        (self.work / "runs").mkdir(parents=True)
        for name in ("agent-test", "agent-test.toml", "agent-when-green"):
            shutil.copy(SCRIPT_DIRECTORY / name, self.repository / "script" / name)
        (self.repository / "script/local-ci-tests").write_text(FAKE_TESTS)
        (self.repository / "script/local-ci-tests").chmod(0o755)
        self.log = root / "fake.log"
        self.linter = root / "linter"
        self.linter.write_text("#!/usr/bin/env bash\necho 'crates/editor/src/editor.rs is too long'\n")
        self.linter.chmod(0o755)
        identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
        for arguments in (["init", "--quiet"], ["add", "."], ["commit", "--quiet", "--message", "Start"]):
            subprocess.run(["git", *identity, *arguments], cwd=self.repository, check=True)

    def run_tests(self, log, exit_code, name="closes_menu", **settings):
        self.log.write_text(log)
        # A session of the pipeline runs this test with the settings of its own job.
        inherited = {k: v for k, v in os.environ.items() if not k.startswith("AGENT_TASK_") and k != "ITERATIONS"}
        environment = dict(
            inherited,
            AGENT_TASK_WORK=str(self.work),
            AGENT_TASK_SINCE="HEAD",
            AGENT_TASK_ERRORS=ERRORS,
            AGENT_TASK_TOO_LONG="",
            FAKE_LOG=str(self.log),
            FAKE_EXIT=str(exit_code),
            **settings,
        )
        return subprocess.run(
            ["bash", "script/agent-test", "-p", "editor", name],
            cwd=self.repository,
            env=environment,
            capture_output=True,
            text=True,
        )

    def test_names_that_match_no_test_are_no_red_run(self):
        red, in_a_row = self.work / "runs/red", self.work / "runs/in-a-row"
        result = self.run_tests(NOTHING_RAN, 4, name="clses_menu")
        self.assertEqual(result.returncode, 4, result.stderr)
        self.assertFalse(red.exists(), result.stdout)
        self.assertIn("No test matches these names", result.stdout)
        self.assertIn("says nothing about the code", result.stdout)
        self.assertNotIn("error: no tests to run", result.stdout)
        self.assertIn("Exit code 4.", result.stdout.splitlines()[-1])
        # A typo neither repairs the tests that were red before it nor counts as another red run.
        self.run_tests(RED_TESTS, 100)
        before = red.read_text(), in_a_row.read_text()
        self.run_tests(NOTHING_RAN, 4, name="clses_mneu")
        self.assertEqual((red.read_text(), in_a_row.read_text()), before)

    def test_the_first_red_run_of_a_task_is_counted_once_for_each_test(self):
        in_a_row = self.work / "runs/in-a-row"
        self.run_tests(NOTHING_RAN, 4, name="clses_menu")
        self.assertEqual(in_a_row.read_text(), "", "no test ran")
        self.run_tests(RED_TESTS, 100)
        counted = sorted(in_a_row.read_text().splitlines())
        self.assertEqual(counted, ["tests::closes_menu 1", "tests::keeps_text 1"])

    def test_a_build_that_fails_stays_a_red_run(self):
        result = self.run_tests(BROKEN_BUILD, 101)
        self.assertEqual(result.returncode, 101, result.stderr)
        self.assertIn("E0599", (self.work / "runs/red").read_text())
        self.assertNotIn("No test matches", result.stdout)

    def test_the_last_lines_name_every_error_of_the_build(self):
        result = self.run_tests(BROKEN_BUILD, 101, AGENT_TASK_CHECKS=str(self.linter))
        end = result.stdout.splitlines()[-12:]
        for line in (
            "- crates/editor/src/editor.rs:12:9: error[E0599]: no method named `reopen_all` found 🙂",
            "- crates/editor/src/menu.rs:40:5: error[E0425]: cannot find value `меню`",
            "- crates/editor/src/items.rs:7:13: warning: unused variable: `a`",
        ):
            self.assertIn(line, end, result.stdout)
        text = "\n".join(end)
        self.assertIn("3 errors", text, "one that is said twice counts once")
        self.assertIn("all of them before the next build", text)
        self.assertIn("linters", text, "their findings stand above the index")
        self.assertTrue(end[-1].startswith("Exit code 101."), end[-1])

    def test_only_the_first_eight_errors_of_a_build_are_listed(self):
        log = "".join(compiler_error("", f"mistake {n}", f"crates/editor/src/a.rs:{n}:1") for n in range(1, 12))
        result = self.run_tests(log, 101)
        end = result.stdout.splitlines()[-12:]
        self.assertIn("11 errors", "\n".join(end), result.stdout)
        self.assertIn("- crates/editor/src/a.rs:8:1: error: mistake 8", end)
        self.assertNotIn("- crates/editor/src/a.rs:9:1: error: mistake 9", end)
        self.assertIn("- 3 more, in the log.", end)

    def test_the_last_lines_name_every_failed_test_and_where_it_panicked(self):
        result = self.run_tests(RED_TESTS, 100)
        end = result.stdout.splitlines()[-12:]
        for line in (
            "- tests::closes_menu: panicked at crates/editor/src/menu.rs:6:9: меню 🙂 stays open",
            "- tests::keeps_text: panicked at crates/editor/src/items.rs:21:5: assertion `left == right` failed",
        ):
            self.assertIn(line, end, result.stdout)
        self.assertIn("all of them before the next build", "\n".join(end))
        self.assertTrue(end[-1].startswith("Exit code 100."), end[-1])

    def test_a_green_run_has_no_index(self):
        result = self.run_tests("        PASS [   0.005s] (1/1) editor tests::closes_menu\n", 0)
        self.assertNotIn("before the next build", result.stdout, result.stderr)
        self.assertTrue(result.stdout.splitlines()[-1].startswith("Exit code 0."))


if __name__ == "__main__":
    unittest.main()
