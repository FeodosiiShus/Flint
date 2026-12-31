import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Stands in for script/local-ci-tests, and prints what cargo-nextest 0.9.155 does with the options of the script.
FAKE_TESTS = """#!/usr/bin/env bash
# With this it would ask for the names of the tests.
if [ -n "${AGENT_TASK_WORK:-}" ]; then exit 1; fi
if [[ "$*" == *" --no-run" ]]; then exit "$(cat "$FAKE_CALLS.build" 2> /dev/null || echo 0)"; fi
echo "$*" >> "$FAKE_CALLS"
if [[ "$*" == *" -E not "* ]]; then exit; fi
cat <<'END'
   Compiling editor v0.1.0
    Starting 5 tests across 1 binary
  TRY 2 FAIL [   0.004s] (1/5) editor movement::a_word
  stdout ───

    test movement::a_word ... FAILED

  stderr ───

    thread 'movement::a_word' (22195) panicked at src/lib.rs:4:35:
    assertion `left == right` failed: слово 🔥
      left: 1
     right: 2

  Cancelling due to signal: 1 test still running
────────────
     Summary [  13.452s] 4/5 tests run: 3 passed (1 flaky), 1 failed, 0 skipped
  TRY 2 FAIL [   0.004s] (1/5) editor movement::a_word
error: test run failed
END
exit 100
"""


class AgentSuiteTest(unittest.TestCase):
    def run_suite(self, *changed, builds=(0,), **settings):
        """Runs the suite once for each of the builds, which are the exit codes of cargo."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository = root / "repository"
        (repository / "script").mkdir(parents=True)
        (repository / "script/local-ci-tests").write_text(FAKE_TESTS)
        (repository / "script/local-ci-tests").chmod(0o755)
        for crate in ("editor", "project", "zed"):
            (repository / "crates" / crate).mkdir(parents=True)
            (repository / "crates" / crate / "Cargo.toml").write_text("")

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        for name in changed:
            (repository / name).parent.mkdir(parents=True, exist_ok=True)
            (repository / name).write_text("changed\n")
        git("add", ".")
        calls = root / "calls"
        environment = dict(
            os.environ,
            AGENT_TASK_WORK=str(root),
            FAKE_CALLS=str(calls),
            AGENT_TASK_SINCE="HEAD",
            **settings,
        )
        for build in builds:
            (root / "calls.build").write_text(str(build))
            result = subprocess.run(
                [str(SCRIPT_DIRECTORY / "agent-suite"), str(root)],
                cwd=repository,
                env=environment,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout, calls.read_text().splitlines() if calls.exists() else []

    def test_what_is_near_the_change_runs_first_and_then_the_rest_of_its_crates(self):
        said, calls = self.run_suite(
            "crates/editor/src/movement.rs", "crates/editor/src/display_map/block_map.rs", "crates/project/src/project.rs"
        )
        near = "test(/^(display_map|movement|project)::/)"
        self.assertEqual([call.partition(" -E ")[2] for call in calls], [near, f"not {near}"])
        for call in calls:
            self.assertTrue(call.startswith("nextest "), call)
            self.assertIn(" -p editor -p project ", call)
        self.assertEqual(said.count("movement::a_word"), 2, "once as failed and once where it panicked")
        self.assertIn("слово 🔥", said)

    def test_after_a_fix_only_what_failed_runs_again(self):
        _, calls = self.run_suite("crates/editor/src/movement.rs", builds=(0, 0))
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[-1].endswith(" -E test(/^(movement)::/) or test(=movement::a_word)"), calls[-1])

    def test_a_fix_that_does_not_compile_leaves_the_list_of_what_failed(self):
        _, calls = self.run_suite("crates/editor/src/movement.rs", builds=(0, 100, 0))
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[-1].endswith(" or test(=movement::a_word)"), calls[-1])

    def test_the_tests_get_their_time_after_a_long_build(self):
        said, _ = self.run_suite("crates/editor/src/movement.rs", SUITE_LIMIT="0")
        self.assertIn("movement::a_word", said)

    def test_a_change_of_no_crate_or_only_of_the_app_runs_nothing(self):
        for changed in (["docs/agents.md"], ["crates/zed/src/zed.rs"]):
            with self.subTest(changed):
                self.assertEqual(self.run_suite(*changed), ("", []))


if __name__ == "__main__":
    unittest.main()
