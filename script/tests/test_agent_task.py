import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-task"

# Stands in for OpenCode: does what the stage named in the prompt would do.
FAKE_OPENCODE = """#!/usr/bin/env bash
set -eu
prompt="${@: -1}"
stage="$(sed -n 's/^Stage: //p' <<< "$prompt" | head -n 1)"
echo "$stage" >> "$FAKE_STAGES"
while [ "$#" -gt 1 ]; do
  if [ "$1" = "--model" ]; then echo "$2" >> "$FAKE_MODELS"; fi
  if [ "$1" = "--variant" ]; then echo "$stage=$2" >> "$FAKE_EFFORTS"; fi
  shift
done
if [ "$stage" = "${FAKE_FAILING_STAGE:-}" ]; then
  if [ "$(grep -c "^$stage$" "$FAKE_STAGES")" -le "$FAKE_FAILURES" ]; then exit 1; fi
fi
case "$stage" in
  test)
    echo "a test" > new_test
    echo "grep -q fixed code" > "$AGENT_TASK_WORK/test-command"
    ;;
  code) echo "$FAKE_CODE" > code ;;
  fix)
    # Only a fix that was told what the review found gets the code right.
    if grep -q "the finding" <<< "$prompt"; then echo "$FAKE_FIX" > code; fi
    ;;
  review)
    read -ra reviews <<< "$FAKE_REVIEWS"
    printf '%s\nthe finding\n' "${reviews[$(grep -c review "$FAKE_STAGES") - 1]}" > "$AGENT_TASK_WORK/review.md"
    ;;
esac
"""


class AgentTaskTest(unittest.TestCase):
    def run_task(self, code="broken", written="fixed", reviews="PASS", test_first="true", **settings):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, work, tools = root / "repository", root / "work", root / "tools"
        for path in (repository, work, tools):
            path.mkdir()
        (tools / "opencode").write_text(FAKE_OPENCODE)
        (tools / "opencode").chmod(0o755)
        (repository / "code").write_text(code + "\n")
        (root / "task.md").write_text("Fix the code.\n")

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
            FAKE_REVIEWS=reviews,
            TEST_FIRST=test_first,
            RETRY_SECONDS="0",
            FAKE_EFFORTS=str(root / "efforts"),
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
        patch = work / "agent-task.patch"
        return result, stages, patch.read_text() if patch.exists() else ""

    def test_the_code_is_reviewed_until_it_passes(self):
        cases = [
            ("passes at once", {}, True, "test code review"),
            ("is fixed after a rejection", {"reviews": "FAIL PASS"}, True, "test code review fix review"),
            (
                "is given up after three rejections",
                {"reviews": "FAIL FAIL FAIL"},
                False,
                "test code review fix review fix review",
            ),
            (
                "tests again after a fix",
                {"written": "broken", "reviews": "PASS PASS"},
                True,
                "test code review fix review",
            ),
            (
                "tells the fix what the review found",
                {"written": "broken", "reviews": "FAIL PASS"},
                True,
                "test code review fix review",
            ),
            ("needs no new test for a follow-up", {"test_first": "false"}, True, "code review"),
        ]
        for name, arguments, passes, expected in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(**arguments)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)
                self.assertIn("\n+fixed\n", patch)

    def test_a_call_that_fails_is_made_once_more(self):
        cases = [
            ("once", "1", True, "test code code review"),
            ("twice", "2", False, "test code code"),
        ]
        for name, failures, passes, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(FAKE_FAILING_STAGE="code", FAKE_FAILURES=failures)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)

    def test_every_stage_runs_at_the_effort_chosen_for_it(self):
        cases = [
            ("by default", {}, "test=high code=high review=max fix=high review=max"),
            (
                "as chosen",
                {"EFFORT": "low", "REVIEW_EFFORT": "xhigh"},
                "test=low code=low review=xhigh fix=low review=xhigh",
            ),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(reviews="FAIL PASS", **settings)
                self.assertEqual(self.efforts, expected.split(), result.stderr)

    def test_the_test_is_a_commit_before_the_code(self):
        result, _, patch = self.run_task()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertLess(patch.index("[PATCH 1/2] Test"), patch.index("[PATCH 2/2] Change"))

    def test_a_test_that_passes_without_the_change_stops_the_run(self):
        result, stages, _ = self.run_task(code="fixed")
        self.assertEqual(stages, ["test"], result.stderr)
        self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
