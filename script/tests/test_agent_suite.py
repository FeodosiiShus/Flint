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
if [[ "$*" == *" --no-run" ]]; then exit "$(sed s/green/0/ "$FAKE_CALLS.build")"; fi
echo "$*" >> "$FAKE_CALLS"
if [[ "$*" == *" -E not "* ]]; then exit; fi
# A hundred tests that fail with long messages, far more than a pipe holds.
if [ -n "${FAKE_LOUD:-}" ]; then
    echo "        PASS [   0.004s] (1/101) editor movement::a_word"
    long="$(printf 'слово 🔥 %.0s' {1..200})"
    for number in {1..100}; do
        echo "  TRY 2 FAIL [   0.004s] (2/101) editor movement::loud_${number}"
        echo "    thread 'movement::loud_${number}' panicked at src/lib.rs:4:35:"
        echo "    ${long}"
    done
    exit 100
fi
if [ "$(cat "$FAKE_CALLS.build")" = green ]; then echo "        PASS [   0.004s] (1/5) editor movement::a_word"; exit; fi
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
    def run_suite(self, *changed, builds=(0,), before="", red_in_ci=None, **settings):
        """Runs the suite once for each of the builds, which are the exit codes of cargo or "green" for tests
        that pass. The file with the tests contains `before` on main, and the log of a job that failed in CI
        `red_in_ci`."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = self.root = Path(folder.name)
        repository = root / "repository"
        (repository / "script").mkdir(parents=True)
        (repository / "script/local-ci-tests").write_text(FAKE_TESTS)
        (repository / "script/local-ci-tests").chmod(0o755)
        for crate in ("editor", "project", "zed"):
            (repository / "crates" / crate).mkdir(parents=True)
            (repository / "crates" / crate / "Cargo.toml").write_text("")
        (repository / "crates/editor/tests.rs").write_text(before)
        if red_in_ci is not None:
            (root / "checks").mkdir()
            (root / "checks/Dylint.log").write_text(red_in_ci)

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        calls = root / "calls"
        environment = dict(
            os.environ,
            AGENT_TASK_WORK=str(root),
            FAKE_CALLS=str(calls),
            AGENT_TASK_SINCE="HEAD",
            **settings,
        )
        for number, build in enumerate(builds):
            (root / "calls.build").write_text(str(build))
            for name in changed:
                (repository / name).parent.mkdir(parents=True, exist_ok=True)
                (repository / name).write_text(f"changed {number}\n")
            git("add", ".")
            result = subprocess.run(
                [str(SCRIPT_DIRECTORY / "agent-suite"), str(root)],
                cwd=repository,
                env=environment,
                capture_output=True,
                text=True,
                # A cut by bytes can end in the middle of a letter.
                errors="replace",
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
        self.assertEqual(said.count("movement::a_word"), 3, "in the list, as failed and where it panicked")
        self.assertIn("слово 🔥", said)

    def test_a_very_long_list_of_failures_is_cut_and_what_passed_is_still_recorded(self):
        said, _ = self.run_suite("crates/editor/src/movement.rs", FAKE_LOUD="1")
        self.assertIn("- movement::loud_100: ", said)
        quoted = said[said.index("  TRY 2 ") :]
        self.assertIn("слово 🔥", quoted)
        # The replaced half of a letter can take two bytes more.
        self.assertAlmostEqual(len(quoted.encode()), 12000, delta=2)
        self.assertRegex((self.root / "suite-passed").read_text(), r"^movement::a_word [0-9a-f]{40}\n")

    def test_after_a_fix_only_what_failed_runs_again(self):
        _, calls = self.run_suite("crates/editor/src/movement.rs", builds=(0, 0))
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[-1].endswith(" -E test(/^(movement)::/) or test(=movement::a_word)"), calls[-1])

    def test_a_fix_that_does_not_compile_leaves_the_list_of_what_failed(self):
        _, calls = self.run_suite("crates/editor/src/movement.rs", builds=(0, 100, 0))
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[-1].endswith(" or test(=movement::a_word)"), calls[-1])

    def test_a_red_test_comes_with_the_code_that_it_passed_with(self):
        old = "fn a_word() {}"
        cases = {
            "it passed before the last fix": (dict(builds=("green", 0), before=old), "passed in this round with other code"),
            "CI found only something else": (dict(before=old, red_in_ci="unused"), "wasn't red in CI when"),
            "it was red in CI as well": (dict(before=old, red_in_ci="FAIL movement::a_word"), "passes on main"),
            "it is on main": (dict(before=old), "passes on main"),
            "it is new": (dict(red_in_ci="unused"), "hasn't passed here yet"),
        }
        for case, (settings, expected) in cases.items():
            with self.subTest(case):
                said, _ = self.run_suite("crates/editor/src/movement.rs", **settings)
                self.assertIn(f"- movement::a_word: {expected}", said)

    def test_the_tests_get_their_time_after_a_long_build(self):
        said, _ = self.run_suite("crates/editor/src/movement.rs", SUITE_LIMIT="0")
        self.assertIn("movement::a_word", said)

    def test_a_change_of_no_crate_or_only_of_the_app_runs_nothing(self):
        for changed in (["docs/agents.md"], ["crates/zed/src/zed.rs"]):
            with self.subTest(changed):
                self.assertEqual(self.run_suite(*changed), ("", []))


if __name__ == "__main__":
    unittest.main()
