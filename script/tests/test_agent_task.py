import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-task"

# Stands in for Claude Code: does what the stage named in the prompt would do.
FAKE_CLAUDE = """#!/usr/bin/env bash
set -eu
while [ "$#" -gt 0 ]; do
  case "$1" in
    -p) prompt="$2"; shift ;;
    --model) model="$2"; shift ;;
    --effort) effort="$2"; shift ;;
    --session-id) session="new"; echo "$2" > "$FAKE_SESSION-$2"; shift ;;
    --resume) session="continued"; test -e "$FAKE_SESSION-$2"; shift ;;
    --output-format) output="$2"; shift ;;
    --verbose) verbose=yes ;;
    --dangerously-skip-permissions) unattended=yes ;;
  esac
  shift
done
stage="$(sed -n 's/^Stage: //p' <<< "$prompt" | head -n 1)"
echo "$stage" >> "$FAKE_STAGES"
echo "$model" >> "$FAKE_MODELS"
echo "$stage=$effort" >> "$FAKE_EFFORTS"
echo "$stage=$session" >> "$FAKE_SESSION"
# Real Claude Code shows its steps, uses its tools and reaches its model only with all of these.
if [ "${output:-} ${verbose:-} ${unattended:-}" != "stream-json yes yes" ] ||
  [ "${ANTHROPIC_AUTH_TOKEN:-}" != "the key" ] || [ -z "${ANTHROPIC_BASE_URL:-}" ]; then
  echo "Claude Code can't work with this call" >&2
  exit 1
fi
# The nightly has no formatter, and the linters that run when a session ends start it.
if [ -n "${RUSTUP_TOOLCHAIN:-}" ]; then
  echo "'rustfmt' is not installed for the toolchain" >&2
  exit 1
fi
if [ "$stage" = "${FAKE_FAILING_STAGE:-}" ]; then
  if [ "$(grep -c "^$stage$" "$FAKE_STAGES")" -le "$FAKE_FAILURES" ]; then exit 1; fi
fi
if [ "$stage" = "${FAKE_HANGING_STAGE:-}" ]; then sleep 300; fi
case "$stage" in
  test)
    echo "a test" > new_test
    # A test command that can read the key never passes.
    echo 'test -z "${ANTHROPIC_AUTH_TOKEN:-}" && grep -q fixed code' > "$AGENT_TASK_WORK/test-command"
    # A test for another system doesn't run here, until the writer is told what came out.
    if [ -n "${FAKE_SKIPPED_TEST:-}" ] && ! grep -q "running 0 tests" <<< "$prompt"; then
      echo 'echo "running 0 tests"' > "$AGENT_TASK_WORK/test-command"
    fi
    ;;
  code) echo "$FAKE_CODE" > code ;;
  # Only who sees what the linters said can follow them.
  lint) if grep -q "a finding of the linters" <<< "$prompt"; then echo clean > lint; fi ;;
  fix)
    echo "the answer of the fix" >> "$AGENT_TASK_WORK/reviews.md"
    # Only a fix that was told what the review found gets the code right.
    if grep -qE "the finding|The test fails" <<< "$prompt"; then echo "$FAKE_FIX" > code; fi
    ;;
  review)
    # A review that isn't told about the earlier ones can't take them into account.
    if grep -qF "$AGENT_TASK_WORK/reviews.md" <<< "$prompt"; then
      cp "$AGENT_TASK_WORK/reviews.md" "$FAKE_SEEN_REVIEWS"
    fi
    read -ra reviews <<< "$FAKE_REVIEWS"
    printf '%s\nthe finding\n' "${reviews[$(grep -c review "$FAKE_STAGES") - 1]}" > "$AGENT_TASK_WORK/review.md"
    ;;
esac
# What "--output-format stream-json" prints, cut to what a reader needs.
printf '{"type":"assistant","message":{"content":[{"type":"text","text":"working on %s"},{"type":"tool_use","name":"Bash","input":{"command":"ls crates"}}]}}\\n' "$stage"
"""

# Stands in for cargo: a formatter that belongs to the toolchain of the repository, not to the
# one that the job sets for the tests.
FAKE_CARGO = """#!/usr/bin/env bash
if [ "$*" = "fmt --all" ] && [ -z "${RUSTUP_TOOLCHAIN:-}" ]; then echo formatted > format; fi
"""


class AgentTaskTest(unittest.TestCase):
    def run_task(self, code="broken", written="fixed", reviews="PASS", test_first="true", **settings):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, work, tools = root / "repository", root / "work", root / "tools"
        for path in (repository, work, tools):
            path.mkdir()
        (tools / "claude").write_text(FAKE_CLAUDE)
        (tools / "claude").chmod(0o755)
        (tools / "cargo").write_text(FAKE_CARGO)
        (tools / "cargo").chmod(0o755)
        (repository / "code").write_text(code + "\n")
        # As the workflow writes it for an issue, after an empty line for a task without one.
        (root / "task.md").write_text("\n# Fix the code.\nMore about it.\n")

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", "code")
        git("commit", "--quiet", "--message", "Start")
        # A worker of the pipeline runs this test with its own effort set.
        inherited = {k: v for k, v in os.environ.items() if k not in ("EFFORT", "REVIEW_EFFORT")}
        environment = dict(
            inherited,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_STAGES=str(root / "stages"),
            FAKE_CODE=written,
            FAKE_FIX="fixed",
            FAKE_MODELS=str(root / "models"),
            MODEL="test/model",
            ANTHROPIC_AUTH_TOKEN="the key",
            ANTHROPIC_BASE_URL="https://model.invalid",
            FAKE_REVIEWS=reviews,
            FAKE_SEEN_REVIEWS=str(root / "seen-reviews"),
            TEST_FIRST=test_first,
            RETRY_SECONDS="0",
            RUSTUP_TOOLCHAIN="nightly",
            FAKE_EFFORTS=str(root / "efforts"),
            FAKE_SESSION=str(root / "session"),
            **settings,
        )
        result = subprocess.run(
            [str(SCRIPT), str(root / "task.md"), str(work)],
            cwd=repository,
            env=environment,
            capture_output=True,
            text=True,
        )
        stages = (root / "stages").read_text().split()
        models = (root / "models").read_text().split()
        self.assertEqual(models, ["test/model"] * len(stages), result.stderr)
        efforts = root / "efforts"
        self.efforts = efforts.read_text().split() if efforts.exists() else []
        sessions = root / "session"
        self.sessions = sessions.read_text().split() if sessions.exists() else []
        seen = root / "seen-reviews"
        self.seen_reviews = seen.read_text() if seen.exists() else ""
        patch = work / "agent-task.patch"
        return result, stages, patch.read_text() if patch.exists() else ""

    def test_the_code_is_reviewed_until_it_passes(self):
        cases = [
            ("passes at once", {}, True, "test code review"),
            ("is fixed after a rejection", {"reviews": "FAIL PASS"}, True, "test code review fix review"),
            (
                "goes on after several rejections",
                {"reviews": "FAIL FAIL FAIL FAIL PASS"},
                True,
                "test code review fix review fix review fix review fix review",
            ),
            (
                "is given up after eight rejections",
                {"reviews": "FAIL " * 8},
                False,
                "test code review" + " fix review" * 7,
            ),
            (
                "asks for no review of what a test already rejects",
                {"written": "broken", "reviews": "PASS"},
                True,
                "test code fix review",
            ),
            ("needs no new test for a follow-up", {"test_first": "false"}, True, "code review"),
        ]
        for name, arguments, passes, expected in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(**arguments)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)
                self.assertIn("\n+fixed\n", patch)

    def test_the_linters_run_before_the_review(self):
        needs_lint = 'test -z "${ANTHROPIC_AUTH_TOKEN:-}" && { test -f lint || { echo "a finding of the linters"; false; }; }'
        cases = [
            ("they find nothing", "true", "PASS", True, "test code review"),
            ("what they find is fixed", needs_lint, "PASS", True, "test code lint review"),
            (
                "what can't be fixed rejects the change",
                "false",
                " ".join(["PASS"] * 8),
                False,
                " fix ".join(["test code lint lint review"] + ["lint lint review"] * 7),
            ),
        ]
        for name, checks, reviews, passes, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(reviews=reviews, CHECKS=checks)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)

    def test_a_review_knows_what_earlier_ones_found_and_what_came_of_it(self):
        result, _, _ = self.run_task(reviews="FAIL FAIL PASS")
        seen = [line for line in self.seen_reviews.splitlines() if line.startswith("the ")]
        self.assertEqual(seen, ["the finding", "the answer of the fix"] * 2, result.stderr)

    def test_the_linters_run_before_the_review(self):
        # They get no key, and are content after the first fix.
        needs_fix = (
            'test -z "${ANTHROPIC_AUTH_TOKEN:-}" && { grep -q "^fix$" "$FAKE_STAGES" || '
            "{ echo 'the finding of the linters'; false; }; }"
        )
        cases = [
            ("they find nothing", "true", True, "test code review"),
            ("what they find is fixed without a review", needs_fix, True, "test code fix review"),
            ("what can't be fixed rejects the change", "false", False, "test code" + " fix" * 7),
        ]
        for name, checks, passes, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(CHECKS=checks)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)

    def test_a_linter_and_a_test_that_fail_are_fixed_together(self):
        result, stages, _ = self.run_task(written="broken", CHECKS="echo the finding; grep -q fixed code")
        self.assertEqual(stages, "test code fix review".split(), result.stderr)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_call_that_fails_is_made_once_more(self):
        cases = [
            ("once", "1", True, "test code code review"),
            ("twice", "2", False, "test code code"),
        ]
        for name, failures, passes, expected in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(FAKE_FAILING_STAGE="code", FAKE_FAILURES=failures)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)
                # What was done before the service failed isn't lost.
                self.assertIn("\n+a test\n", patch)

    def test_work_that_runs_out_of_time_is_saved(self):
        result, stages, patch = self.run_task(FAKE_HANGING_STAGE="review", TIME_LIMIT="5")
        self.assertEqual(stages, "test code review".split(), result.stderr)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("\n+fixed\n", patch)

    def test_every_stage_runs_at_the_effort_chosen_for_it(self):
        cases = [
            ("by default", {}, "test=xhigh code=xhigh review=xhigh fix=xhigh review=xhigh"),
            (
                "as chosen",
                {"EFFORT": "low", "REVIEW_EFFORT": "medium"},
                "test=low code=low review=medium fix=low review=medium",
            ),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(reviews="FAIL PASS", **settings)
                self.assertEqual(self.efforts, expected.split(), result.stderr)

    def test_only_the_stages_that_write_continue_a_session(self):
        cases = [
            ("all go on", {}, "test=new code=continued review=new fix=continued review=new"),
            (
                "a new one after a failure",
                {"FAKE_FAILING_STAGE": "code", "FAKE_FAILURES": "1"},
                "test=new code=continued code=new review=new fix=continued review=new",
            ),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(reviews="FAIL PASS", **settings)
                self.assertEqual(self.sessions, expected.split(), result.stderr)

    def test_the_log_shows_what_the_model_does(self):
        result, _, _ = self.run_task()
        for line in ("=== review", "working on code", 'Bash {"command":"ls crates"}'):
            self.assertIn(line, result.stdout)

    def test_the_test_is_a_commit_before_the_code(self):
        result, _, patch = self.run_task()
        self.assertEqual(result.returncode, 0, result.stderr)
        # The commits end up in main, so they are named after the task.
        test = patch.index("Subject: [PATCH 1/2] Test: Fix the code.\n")
        self.assertLess(test, patch.index("Subject: [PATCH 2/2] Fix the code.\n"))

    def test_the_result_is_formatted(self):
        result, _, patch = self.run_task()
        self.assertIn("\n+formatted\n", patch, result.stderr)

    def test_a_test_that_passes_without_the_change_is_written_once_more(self):
        cases = [
            ("the second one fails", {"FAKE_SKIPPED_TEST": "yes"}, True, "test test code review"),
            ("the second one passes too", {"code": "fixed"}, False, "test test"),
        ]
        for name, arguments, passes, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(**arguments)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)


if __name__ == "__main__":
    unittest.main()
