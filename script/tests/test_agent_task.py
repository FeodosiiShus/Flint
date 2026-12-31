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
    -p) IFS= read -r line; prompt="$(jq --raw-output .message.content <<< "$line")" ;;
    --append-system-prompt-file) rules="$2"; shift ;;
    --settings) settings="$2"; shift ;;
    --input-format) input="$2"; shift ;;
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
echo "$prompt" > "$FAKE_STAGES.prompt"
cp "$rules" "$FAKE_STAGES.rules-$stage"
echo "$model" >> "$FAKE_MODELS"
echo "$stage=$effort" >> "$FAKE_EFFORTS"
echo "$stage=$session" >> "$FAKE_SESSION"
# Real Claude Code shows its steps, uses its tools and reaches its model only with all of these.
if [ "${input:-} ${output:-} ${verbose:-} ${unattended:-}" != "stream-json stream-json yes yes" ] || ! jq --exit-status .claudeMdExcludes <<< "$settings" > /dev/null ||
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
if [ "$stage" = "${FAKE_LISTENING_STAGE:-}" ]; then
  IFS= read -r line
  jq --raw-output .message.content <<< "$line" > "$FAKE_STAGES.message"
fi
case "$stage" in
  write)
    # The early build is stopped when the task ends, which is much sooner here.
    for _ in $(seq 500); do
      if [ -z "$AGENT_TASK_CRATES" ] || [ -s "$FAKE_BUILT" ]; then break; fi
      sleep 0.01
    done
    echo "$FAKE_CODE" > code
    echo ugly > new.rs
    if [ -n "${FAKE_CRATE:-}" ]; then echo "$FAKE_CODE" > "crates/$FAKE_CRATE/code"; fi
    ;;
  fix)
    echo "the answer of the fix" >> "$AGENT_TASK_WORK/answers.md"
    # Only a fix that was told what was found gets the code right.
    if grep -qE "the finding|the failed check" <<< "$prompt"; then echo fixed > code; fi
    if [ -n "${FAKE_CRATE:-}" ]; then
      if grep -q "isn't right yet" <<< "$prompt"; then echo fixed; else echo "${FAKE_FIX:-fixed}"; fi > "crates/$FAKE_CRATE/code"
    fi
    ;;
  review)
    git diff --cached > "$FAKE_REVIEWED"
    printf '%s\nthe finding\n' "$FAKE_REVIEW" > "$AGENT_TASK_WORK/review.md"
    ;;
esac
# What "--output-format stream-json" prints, cut to what a reader needs.
printf '{"type":"assistant","message":{"content":[{"type":"text","text":"working on %s"},{"type":"tool_use","name":"Bash","input":{"command":"ls crates"}}]}}\\n' "$stage"
"""

# Stands in for the formatter that belongs to the toolchain of the repository, not to the one that the
# job sets for the tests.
FAKE_RUSTFMT = """#!/usr/bin/env bash
if [ -n "${RUSTUP_TOOLCHAIN:-}" ]; then exit 1; fi
sed 's/ugly/formatted/'
"""

# Stands in for the linters that take seconds.
FAKE_LINTER = """#!/usr/bin/env bash
echo "a linter says something"
if [ -n "${FAKE_LINTER_FINDS:-}" ]; then echo "the finding"; exit 1; fi
"""


class AgentTaskTest(unittest.TestCase):
    def run_task(self, written="broken", review="PASS", task="# Fix the code.\nMore about it.", logs=None, message=None, **settings):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, work, tools = root / "repository", root / "work", root / "tools"
        for path in (repository, work, tools):
            path.mkdir()
        (tools / "claude").write_text(FAKE_CLAUDE)
        (tools / "claude").chmod(0o755)
        (tools / "rustfmt").write_text(FAKE_RUSTFMT)
        (tools / "rustfmt").chmod(0o755)
        for linter in ("loq", "bun"):
            (tools / linter).write_text(FAKE_LINTER)
            (tools / linter).chmod(0o755)
        for name, log in (logs or {}).items():
            (work / "checks").mkdir(exist_ok=True)
            (work / "checks" / f"{name}.log").write_text(log)
        if message:
            (work / "inbox").mkdir()
            (work / "inbox/1").write_text(message)
        (repository / "code").write_text("before\n")
        (repository / "AGENTS.md").write_text(
            "# Workflow\nhow to publish\n# Limits for code\nno panics\n# Commands\nrun Clippy\n"
        )
        (repository / "loq.toml").write_text('[[rules]]\npath = "crates/editor/editor.rs"\nmax_lines = 1\n')
        skill = repository / ".agents/skills/gpui-test"
        skill.mkdir(parents=True)
        (skill / "SKILL.md").write_text("---\nname: gpui-test\n---\nhow to test\n")
        # As the workflow writes it for an issue, after an empty line for a task without one.
        (root / "task.md").write_text(f"\n{task}\nthe failed check\n")
        for crate in ("agents_window", "editor", "git_ui"):
            (repository / "crates" / crate).mkdir(parents=True)
            (repository / "crates" / crate / "Cargo.toml").write_text("")
            (repository / "crates" / crate / "AGENTS.md").write_text(f"about {crate}\n")
            (repository / "crates" / crate / f"{crate}.rs").write_text("a line\n")
        (repository / "crates/AGENTS.md").write_text("about Rust\n")
        (repository / "script").mkdir()
        (repository / "script/local-ci-tests").write_text('#!/usr/bin/env bash\necho "$*" >> "$FAKE_BUILT"\n'
            # As a compiler: it stops at code that is broken.
            'if grep -q "does not compile" crates/*/code 2> /dev/null; then echo "error: the finding"; exit 101; fi\n')
        (repository / "script/local-ci-tests").chmod(0o755)

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        # A worker of the pipeline runs this test with its own effort set.
        inherited = {k: v for k, v in os.environ.items() if k not in ("EFFORT", "REVIEW_EFFORT", "MAIN", "FIX_CHECKS")}
        environment = dict(
            inherited,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_STAGES=str(root / "stages"),
            FAKE_CODE=written,
            FAKE_MODELS=str(root / "models"),
            MODEL="test/model",
            ANTHROPIC_AUTH_TOKEN="the key",
            ANTHROPIC_BASE_URL="https://model.invalid",
            FAKE_REVIEW=review,
            FAKE_REVIEWED=str(root / "reviewed"),
            RETRY_SECONDS="0",
            RUSTUP_TOOLCHAIN="nightly",
            FAKE_EFFORTS=str(root / "efforts"),
            FAKE_SESSION=str(root / "session"),
            FAKE_BUILT=str(root / "built"),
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
        self.prompt = (root / "stages.prompt").read_text()
        self.rules = {path.name.partition("-")[2]: path.read_text() for path in root.glob("stages.rules-*")}
        received = root / "stages.message"
        self.received = received.read_text() if received.exists() else ""
        models = (root / "models").read_text().split()
        self.assertEqual(models, ["test/model"] * len(stages), result.stderr)
        efforts = root / "efforts"
        self.efforts = efforts.read_text().split() if efforts.exists() else []
        sessions = root / "session"
        self.sessions = sessions.read_text().split() if sessions.exists() else []
        reviewed = root / "reviewed"
        self.reviewed = reviewed.read_text() if reviewed.exists() else ""
        built = root / "built"
        self.built = built.read_text().splitlines() if built.exists() else []
        patch = work / "agent-task.patch"
        return result, stages, patch.read_text() if patch.exists() else ""

    def test_one_review_and_one_fix_follow_the_code(self):
        cases = [
            ("the review finds nothing", {}, "write review", "broken"),
            ("the review finds something", {"review": "FAIL"}, "write review fix", "fixed"),
            ("a quick linter finds something twice", {"FAKE_LINTER_FINDS": "yes"}, "write review fix fix", "fixed"),
            ("CI found something", {"FIX_CHECKS": "true"}, "fix", "fixed"),
        ]
        for name, arguments, expected, code in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(**arguments)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"\n+{code}\n", patch)

    def test_the_crates_of_the_task_are_built_while_the_model_reads(self):
        cases = [
            ("a file is named", "Fix it\nin `crates/editor/src/editor.rs`", "--no-run -p editor"),
            ("two are", "Fix it\ncrates/editor/a crates/git_ui/b crates/git_ui/c", "--no-run -p git_ui -p editor"),
            ("the title begins with it", "# Agents window: a new card", "--no-run -p agents_window"),
            ("nobody knows", "# Fix the code: soon\ncrates/unknown/src", ""),
        ]
        for name, task, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(task=task)
                self.assertEqual(self.built, [expected] if expected else [], result.stderr)

    def test_a_change_that_does_not_compile_never_reaches_ci(self):
        broken = "does not compile"
        cases = [
            ("the code compiles", "written", None, "write review"),
            ("the first session left it broken", broken, None, "write review fix"),
            ("the fix left it broken", broken, broken, "write review fix fix"),
        ]
        for name, written, after_fix, expected in cases:
            with self.subTest(name):
                settings = {"FAKE_FIX": after_fix} if after_fix else {}
                result, stages, patch = self.run_task(written=written, FAKE_CRATE="editor", **settings)
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertNotIn(broken, patch)

    def test_the_logs_of_red_checks_are_told_once_and_in_short(self):
        noise = "Compiling something\n" * 20_000
        same = "^[[1m^[[91merror[E0425]^[[0m: cannot find `a`\n   --> crates/editor/src/a.rs:5:4\n"
        result, stages, _ = self.run_task(
            FIX_CHECKS="true",
            logs={
                "Clippy": f"{noise}{same}##[error]exit code 1\n{noise}",
                "Tests 1": f"{noise}{same}##[error]exit code 101\n",
                "Format": f"{noise}crates/editor/src/a.rs is too long\n##[error]exit code 1\n{noise}",
            },
        )
        self.assertEqual(stages, ["fix"], result.stderr)
        self.assertEqual(self.prompt.count("cannot find `a`"), 1, "both jobs fail for this")
        self.assertIn("error[E0425]: cannot find", self.prompt)
        self.assertIn("a.rs is too long", self.prompt)
        self.assertLess(len(self.prompt), 15_000)

    def test_a_prompt_can_be_longer_than_an_argument(self):
        result, stages, _ = self.run_task(task="# Fix the code.\n" + "a long log\n" * 20_000)
        self.assertEqual(stages, ["write", "review"], result.stderr)

    def test_a_session_starts_with_the_rules_it_needs_and_no_others(self):
        result, _, _ = self.run_task(task="Fix it\nin crates/editor/src/editor.rs")
        for stage, wanted in (
            ("write", ["no panics", "about Rust", "how to test", "about editor", "crates/editor/editor.rs 1 of 1\n"]),
            ("review", ["no panics", "about Rust"]),
        ):
            with self.subTest(stage):
                for text in wanted:
                    self.assertIn(text, self.rules[stage], result.stderr)
                for text in ("how to publish", "run Clippy", "name: gpui-test", "about git_ui"):
                    self.assertNotIn(text, self.rules[stage])

    def test_a_message_reaches_the_session_that_writes(self):
        message = "Прочти 🙂 this\nfirst"
        result, _, _ = self.run_task(message=message, FAKE_LISTENING_STAGE="write")
        self.assertEqual(self.received, f"{message}\n", result.stderr)

    def test_the_review_sees_new_files(self):
        result, _, _ = self.run_task()
        self.assertIn("\n+formatted\n", self.reviewed, result.stderr)

    def test_a_call_that_fails_is_made_once_more(self):
        cases = [
            ("once", "1", True, "write review fix fix"),
            ("twice", "2", False, "write review fix fix"),
        ]
        for name, failures, passes, expected in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(
                    review="FAIL", FAKE_FAILING_STAGE="fix", FAKE_FAILURES=failures
                )
                self.assertEqual(stages, expected.split(), result.stderr)
                self.assertEqual(result.returncode == 0, passes, result.stderr)
                # What was done before the service failed isn't lost.
                self.assertIn("\n+fixed\n" if passes else "\n+broken\n", patch)

    def test_a_stage_that_runs_out_of_time_hands_on_what_it_wrote(self):
        result, stages, patch = self.run_task(FAKE_HANGING_STAGE="review", REVIEW_LIMIT="2")
        self.assertEqual(stages, ["write", "review"], result.stderr)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("\n+broken\n", patch)

    def test_every_stage_runs_at_the_effort_chosen_for_it(self):
        cases = [
            ("by default", {}, "write=medium review=high fix=medium"),
            ("as chosen", {"EFFORT": "low", "REVIEW_EFFORT": "xhigh"}, "write=low review=xhigh fix=low"),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(review="FAIL", **settings)
                self.assertEqual(self.efforts, expected.split(), result.stderr)

    def test_only_the_stages_that_write_continue_a_session(self):
        cases = [
            ("all go on", {}, "write=new review=new fix=continued"),
            (
                "a new one after a failure",
                {"FAKE_FAILING_STAGE": "fix", "FAKE_FAILURES": "1"},
                "write=new review=new fix=continued fix=new",
            ),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(review="FAIL", **settings)
                self.assertEqual(self.sessions, expected.split(), result.stderr)

    def test_the_log_shows_what_the_model_does(self):
        result, _, _ = self.run_task()
        for line in ("=== review", "working on write", 'Bash {"command":"ls crates"}'):
            self.assertIn(line, result.stdout)

    def test_the_commit_is_formatted_and_named_after_the_task(self):
        result, _, patch = self.run_task()
        self.assertIn("Subject: [PATCH] Fix the code.\n", patch, result.stderr)
        self.assertIn("\n+formatted\n", patch)


if __name__ == "__main__":
    unittest.main()
