import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-task"

# What a stand-in for anything but Claude Code does first: it says that it ran, and whether it got the key.
WITNESS = """#!/usr/bin/env bash
if [ -n "${FAKE_STARTED:-}" ]; then
  basename "$0" >> "$FAKE_STARTED"
  if env | grep -qE "the key|opencode-secret-value|commandcode-secret-value|vercel-secret-value"; then basename "$0" >> "$FAKE_LEAKS"; fi
fi
"""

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
    --add-dir) echo "$2" >> "$FAKE_STAGES.added"; shift ;;
    "Read(//proc/**)") proc=closed ;;
    --allowedTools) unattended=yes ;;
  esac
  shift
done
stage="$(sed -n 's/^Stage: //p' <<< "$prompt" | head -n 1)"
echo "$stage" >> "$FAKE_STAGES"
part="$(sed -n 's/^You do only the part "\\(.*\\)"\\..*/\\1/p' <<< "$prompt" | head -n 1)"
echo "$prompt" > "$FAKE_STAGES.prompt-$stage$part"
cat "$rules" > "$FAKE_STAGES.rules-$stage"
echo "$model" >> "$FAKE_MODELS"
echo "$stage=$model=${CLAUDE_CODE_SUBAGENT_MODEL:-}=${ANTHROPIC_DEFAULT_SONNET_MODEL:-}" >> "$FAKE_MODELS.of"
echo "$stage=$effort" >> "$FAKE_EFFORTS"
echo "$stage=$session" >> "$FAKE_SESSION"
# Real Claude Code shows its steps, uses its tools and reaches its model only with all of these.
if [ "${input:-} ${output:-} ${verbose:-} ${unattended:-}" != "stream-json stream-json yes yes" ] || ! jq --exit-status .claudeMdExcludes <<< "$settings" > /dev/null ||
  [ "${ANTHROPIC_AUTH_TOKEN:-}" != "the key" ] || [ -z "${ANTHROPIC_BASE_URL:-}" ] ||
  [ "${CLAUDE_CODE_SUBPROCESS_ENV_SCRUB:-} ${proc:-}" != "1 closed" ]; then
  echo "Claude Code can't work with this call" >&2
  exit 1
fi
# As the scrub of the real one does for what it starts.
unset ANTHROPIC_AUTH_TOKEN
# The nightly has no formatter, and the linters that run when a session ends start it.
if [ -n "${RUSTUP_TOOLCHAIN:-}" ]; then
  echo "'rustfmt' is not installed for the toolchain" >&2
  exit 1
fi
if [ "$stage" = "${FAKE_FAILING_STAGE:-}" ]; then
  if [ "$(grep -c "^$stage$" "$FAKE_STAGES")" -le "$FAKE_FAILURES" ]; then
    # What Claude Code says when a request to the model's service failed.
    if [ -n "${FAKE_API_STATUS:-}" ]; then
      printf '{"type":"result","subtype":"success","is_error":true,"api_error_status":%s,"result":"%s"}\n' "$FAKE_API_STATUS" "${FAKE_API_SAYS:-}"
    fi
    exit 1
  fi
fi
if [ "$stage" = "${FAKE_HANGING_STAGE:-}" ]; then
  if [ -n "${FAKE_LEAVES_RED:-}" ]; then
    mkdir -p "$AGENT_TASK_WORK/runs"
    echo "test a_red_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
  fi
  # It is stopped in the middle of its work.
  echo "$FAKE_CODE" > code
  sleep 300
fi
if [ "$stage" = "${FAKE_LISTENING_STAGE:-}" ]; then
  if [ -n "${FAKE_LEAVES_RED:-}" ]; then
    echo "$FAKE_CODE" > code
    mkdir -p "$AGENT_TASK_WORK/runs"
    echo "test a_red_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
  fi
  if IFS= read -r -t 4 line; then jq --raw-output .message.content <<< "$line" > "$FAKE_STAGES.message"; fi
  rm -f "$AGENT_TASK_WORK/runs/red"
fi
case "$stage" in
  write)
    if [ -n "${FAKE_WRITES:-}" ]; then
      eval "$FAKE_WRITES"
      if [ -n "${FAKE_REMINDED:-}" ]; then
        echo '{"type":"result"}'
        if IFS= read -r -t 30 line; then
          jq --raw-output .message.content <<< "$line" >> "$FAKE_STAGES.message"
          eval "$FAKE_REMINDED"
        fi
      fi
    else
    # The early build is stopped when the task ends, which is much sooner here.
    for _ in $(seq 500); do
      if [ -z "$AGENT_TASK_CRATES" ] || [ -s "$FAKE_BUILT" ]; then break; fi
      sleep 0.01
    done
    echo "$FAKE_CODE" > code
    echo ugly > new.rs
    if [ -n "${FAKE_CRATE:-}" ]; then echo "$FAKE_CODE" > "crates/$FAKE_CRATE/code"; fi
    if [ -n "${FAKE_CAUSE:-}" ]; then echo "$FAKE_CAUSE" > "$AGENT_TASK_WORK/cause.md"; fi
    if [ -n "${FAKE_STOPS:-}" ]; then echo "$FAKE_STOPS" > "$AGENT_TASK_WORK/stopped.md"; fi
    if [ -n "${FAKE_RUN:-}" ]; then mkdir -p "$AGENT_TASK_WORK/runs"; echo "$FAKE_RUN" > "$AGENT_TASK_WORK/runs/1.log"; fi
    if [ -n "${FAKE_CODE_FILE:-}" ]; then echo "$FAKE_CODE" > "$FAKE_CODE_FILE"; fi
    fi
    ;;
  fix)
    if [ -n "${FAKE_FIXES:-}" ]; then
      eval "$FAKE_FIXES"
    else
    echo "the answer of the fix" > "$AGENT_TASK_WORK/answers.md"
    if [ -n "${FAKE_CAUSE_OF_THE_FIX:-}" ]; then echo "$FAKE_CAUSE_OF_THE_FIX" > "$AGENT_TASK_WORK/cause.md"; fi
    # Only a fix that was told what was found gets the code right.
    if grep -qE "the finding|cannot find" <<< "$prompt"; then echo fixed > code; fi
    # Each fix changes something, whether that is right or not.
    grep -c "^fix$" "$FAKE_STAGES" > attempt
    eval "${FAKE_FIX_ALSO:-}"
    if [ "$(grep -c "^fix$" "$FAKE_STAGES")" -le "${FAKE_WORSE:-0}" ]; then
      echo "an_old_test $(git write-tree)" > "$AGENT_TASK_WORK/suite-passed"
      echo worse > code
      echo worse > worse.rs
      git add --all
      if [ -n "${FAKE_SOMETIMES:-}" ]; then echo "an_old_test $(git write-tree)" >> "$AGENT_TASK_WORK/suite-passed"; fi
      mkdir -p "$AGENT_TASK_WORK/runs"
      echo "test an_old_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
      echo "worse" > "$AGENT_TASK_WORK/summary.md"
    fi
    if [ -n "${FAKE_CRATE:-}" ]; then
      if [ "$(grep -c "^fix$" "$FAKE_STAGES")" = 1 ]; then echo "${FAKE_FIX:-fixed}"; else echo fixed; fi > "crates/$FAKE_CRATE/code"
    fi
    fi
    ;;
  review)
    git diff --cached > "$FAKE_REVIEWED"
    # A reviewer takes longer than a small build.
    for _ in $(seq 500); do
      if [ -z "${FAKE_CRATE:-}" ] || [ "$FAKE_CODE" = "builds for minutes" ] || [ -s "$AGENT_TASK_WORK/suite.log" ]; then break; fi
      sleep 0.01
    done
    # CI says something about the candidate that came with this review.
    number="$(ls "$AGENT_TASK_WORK/candidate" 2> /dev/null | sort -n | tail -n 1)"
    if [ -n "$number" ]; then
      mkdir -p "$AGENT_TASK_WORK/ci/$number"
      said="$(cut -d " " -f "$number" <<< "$FAKE_CI")"
      if [ "$said" = failure ]; then
        job="$AGENT_TASK_WORK/ci/$number/${FAKE_CI_JOB:-Checks - Tests}"
        echo "${FAKE_CI_LOG:-error: the finding of CI}" > "$job.log"
        echo "https://example.invalid/job/7" > "$job.url"
      fi
      if [ "$said" = lint ]; then echo "error: the finding of CI" > "$AGENT_TASK_WORK/ci/$number/Checks - Clippy for macOS.log"; said=failure; fi
      if [ "$said" != late ]; then echo "$said" > "$AGENT_TASK_WORK/ci/$number/result"; fi
    fi
    # A reviewer that tries something out.
    # In a new file that takes its place: the other reviewer's git may have the old one mapped into memory.
    echo "tried out" > "tried-$part"
    cp "tried-$part" "code-$part"
    mv "code-$part" code
    said="PASS"
    if [ "$part" = "${FAKE_FINDER:-task}" ]; then said="$FAKE_REVIEW"; fi
    if [ "$part" != "${FAKE_SILENT:-}" ] || [ "$(grep -c "^review$" "$FAKE_STAGES")" -gt "${FAKE_SILENCES:-0}" ]; then
      printf '%s\nthe finding of %s\n' "$said" "$part" > "$AGENT_TASK_WORK/review-$part.md"
      proof="${FAKE_PROOF-no bug}"
      if [ "$part" = fixes ]; then proof="${FAKE_PROOF_OF_THE_FIX-$proof}"; fi
      # "@" stands for the id of the first test that qualifies, which the reviewer reads in what it is given.
      id="$(sed -n 's/.*(proof \\([0-9a-f]*\\)): qualifies.*/\\1/p' <<< "$prompt" | head -n 1)"
      proof="${proof//@/${id:-00000000}}"
      if [ "$proof" != "" ]; then echo "Proof: $proof" >> "$AGENT_TASK_WORK/review-$part.md"; fi
    fi
    if [ -n "${FAKE_REVIEWS:-}" ]; then eval "$FAKE_REVIEWS"; fi
    ;;
esac
if [ -n "${FAKE_ANSWER:-}" ] && [ "${part:-}" = "${FAKE_SILENT:-}" ]; then jq --null-input --compact-output '{type: "result", result: env.FAKE_ANSWER}'; fi
# It ends although its tests are red, and goes on when it is told so.
while [ "$stage" != review ] && [ "${FAKE_RED:-0}" -gt 0 ]; do
  mkdir -p "$AGENT_TASK_WORK/runs"
  echo "test a_red_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
  echo '{"type":"result"}'
  if ! IFS= read -r line; then break; fi
  jq --raw-output .message.content <<< "$line" >> "$FAKE_STAGES.message"
  FAKE_RED=$((FAKE_RED - 1))
  rm "$AGENT_TASK_WORK/runs/red"
done
# What "--output-format stream-json" prints, cut to what a reader needs.
printf '{"type":"assistant","message":{"content":[{"type":"text","text":"working on %s"},{"type":"tool_use","name":"Bash","input":{"command":"ls crates"}}]}}\\n' "$stage"
"""

# Stands in for the formatter that belongs to the toolchain of the repository, not to the one that the
# job sets for the tests.
# Stands in for omp in RPC mode, which script/agent-omp starts: the stand-in for Claude Code does the stage, and
# this says in the events of omp what that one prints. It notes what it was started with, and whether it got the key.
FAKE_OMP = r'''#!/usr/bin/env python3
import json
import os
import subprocess
import sys
import threading
from pathlib import Path

flags = sys.argv[1:]


def value(flag):
    return flags[flags.index(flag) + 1]


with open(os.environ["FAKE_OMP"], "a") as record:
    record.write(json.dumps({
        "model": value("--model"),
        "effort": value("--thinking"),
        "tools": value("--tools"),
        "key": any(secret in text for secret in ("the-key", "the key", "opencode-secret-value", "commandcode-secret-value", "vercel-secret-value") for text in os.environ.values()),
        "models": (Path(os.environ["PI_CODING_AGENT_DIR"]) / "models.yml").read_text(),
        "token": os.environ.get("AGENT_OMP_TOKEN", ""),
        "endpoints_env": os.environ.get("AGENT_OMP_ENDPOINTS"),
        "hide": os.environ.get("AGENT_OMP_HIDE", ""),
    }) + "\n")
call = ["claude", "-p", "--model", value("--model").removeprefix("opencode-go/"), "--effort", value("--thinking"),
        "--append-system-prompt-file", value("--append-system-prompt"), "--settings", '{"claudeMdExcludes": []}',
        "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--allowedTools", "Bash", "Read(//proc/**)"]
for flag in ("--session-id", "--resume"):
    if flag in flags:
        call += [flag, value(flag)]
its_own = {"ANTHROPIC_AUTH_TOKEN": "the key", "ANTHROPIC_BASE_URL": "https://model.invalid", "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB": "1"}
stage = subprocess.Popen(call, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=os.environ | its_own)


def say(**event):
    print(json.dumps(event), flush=True)


def answer(text):
    say(type="message_end", message={"role": "assistant", "content": [{"type": "text", "text": text}], "stopReason": "stop"})
    say(type="agent_end", messages=[], isTerminal=True)


def pass_on():
    for line in sys.stdin:
        command = json.loads(line)
        told = {"type": "user", "message": {"role": "user", "content": command["message"]}}
        try:
            stage.stdin.write(json.dumps(told) + "\n")
            stage.stdin.flush()
        except (BrokenPipeError, ValueError):
            pass
    try:
        stage.stdin.close()
    except BrokenPipeError:
        pass


say(type="ready", protocolVersion=1)
listener = threading.Thread(target=pass_on)
listener.start()
for line in stage.stdout:
    printed = json.loads(line)
    if printed["type"] == "result":
        answer(printed.get("result", ""))
    elif printed["type"] == "assistant":
        for part in printed["message"]["content"]:
            if part["type"] == "tool_use":
                say(type="tool_execution_start", toolName=part["name"], args=part["input"])
            else:
                say(type="message_end", message={"role": "assistant", "content": [part], "stopReason": "toolUse"})
failed = stage.wait()
if failed:
    os._exit(failed)
# The stage is done, and omp goes on listening until nothing more is said to it.
answer("")
listener.join()
'''

# Stands in for nginx, which script/agent-adapter starts: it keeps its configuration, and runs until it is stopped.
FAKE_NGINX = '''#!/usr/bin/env bash
printf '\\n=== nginx %s\\n' "$2" >> "$FAKE_NGINX"
cat "$4" >> "$FAKE_NGINX"
sleep 300 > /dev/null 2>&1 &
child="$!"
echo "$child" > "$2/nginx.pid"
echo "$child" >> "$FAKE_NGINX.pid"
'''

# Stands in for bubblewrap: the program runs without a namespace.
FAKE_BWRAP = '''#!/usr/bin/env bash
while [ "$1" != "--" ]; do shift; done
shift
exec "$@"
'''

FAKE_RUSTFMT = WITNESS + """if [ -n "${RUSTUP_TOOLCHAIN:-}" ]; then exit 1; fi
sed 's/ugly/formatted/'
"""

# Stands in for the linters that take seconds.
FAKE_LINTER = WITNESS + """echo "a linter says something"
if [ -n "${FAKE_LINTER_FINDS:-}" ] || grep -qs "too long" code; then echo "the finding of the linter"; exit 1; fi
"""

# Stands in for lizard: a line "fn name" with "/* complexity a:u8 b:u8 */" says what is counted of the function.
FAKE_LIZARD = """#!/usr/bin/env python3
import re, sys
for number, line in enumerate(open(sys.argv[-1], errors="replace"), 1):
    if found := re.search(r"fn (\\w+).*?/\\* (\\d+)((?: \\w+:u8)*) \\*/", line):
        parameters = " , ".join(part.replace(":", " : ") for part in found[3].split())
        print(f'1,{found[2]},1,0,1,"x","{sys.argv[-1]}","{found[1]}","{found[1]} {parameters}",{number},{number}')
"""

# Stands in for Clippy and for cargo-fixit, which corrects the clone and not the name.
FAKE_CARGO = WITNESS + """says() { printf '\\033[1;31merror%s\\n  --> code:1\\n\\n' "$1" >&2; failed=101; }
case "$1" in
  clippy)
    echo "$*" >> "$FAKE_STAGES.clippy"
    if grep -q "a clone" code; then says "\\033[0m: redundant clone"; fi
    if grep -q "a bad name" code; then says "\\033[0m: the finding about the name"; fi
    if grep -q "a hole" code; then says "[E0425]\\033[0m: cannot find the hole"; fi
    exit "${failed:-0}"
    ;;
  install)
    while [ "$1" != --root ]; do shift; done
    mkdir -p "$2/bin"
    printf '#!/usr/bin/env bash\\n"$CARGO" clippy --fixit || true\\nsed -i "s/a clone/%s/" code\\n' "${FAKE_CORRECTION:-меню 🙂}" > "$2/bin/cargo-fixit"
    chmod +x "$2/bin/cargo-fixit"
    ;;
esac
"""

# Stands in for script/local-ci-tests.
FAKE_TESTS = WITNESS + """if [ "$1" != nextest ]; then
  echo "$*" >> "$FAKE_BUILT"
  # As a compiler: it stops at code that is broken.
  if grep -q "does not compile" crates/*/code 2> /dev/null; then echo "error: the finding"; exit 101; fi
  exit
fi
if grep -qs "builds for minutes" crates/*/code; then exec sleep 300; fi
if [[ "$*" == *" --no-run" ]]; then exit; fi
# The runs of script/agent-proof on the code of main and on that of the change.
if [ -n "${FAKE_BUG:-}" ] && [[ "$*" == *" -E "* ]]; then
  if grep -qF "$FAKE_BUG" crates/editor/editor.rs; then
    echo "    PASS [   0.005s] (1/1) editor tests::regression"
    exit
  fi
  echo "    FAIL [   0.005s] (1/1) editor tests::regression"
  echo "    thread panicked at editor.rs:6:9:"
  echo "    меню 🙂 stays open"
  exit 100
fi
# What a session is told about the tests that it runs itself.
if [ -n "${FAKE_SAYS:-}" ]; then
  printf '%b\n' "$FAKE_SAYS"
  if [[ "$FAKE_SAYS" == *PASS* ]]; then exit; fi
  exit 100
fi
echo "    Starting 5 tests across 1 binary"
if grep -q "breaks an old test" crates/*/code; then echo "  TRY 2 FAIL [   0.004s] (1/5) editor an_old_test"; exit 100; fi
"""


# What a session does to a bug: "code" writes the file with the test in it, "run" runs that test and
# answers with what cargo-nextest would print.
STEPS = """
code() {
  printf 'fn open() {%s}\\n#[cfg(test)]\\nmod tests {\\n    #[test]\\n    fn regression() {\\n        %s\\n    }\\n}\\n' "$1" "$2" > crates/editor/editor.rs
}
run() {
  FAKE_SAYS="$1" bash script/agent-test -p editor regression > /dev/null 2>&1 || true
}
echo "editor.rs:1 leaves the menu open 🙂" > "$AGENT_TASK_WORK/cause.md"
"""
RED = "    FAIL [   0.005s] (1/1) editor tests::regression\\n    thread panicked at editor.rs:6:9:\\n    меню 🙂 stays open"
GREEN = "    PASS [   0.005s] (1/1) editor tests::regression"
ASSERTION = "assert!(menu_is_closed());"
SHOWN = "shown @"


def bug(before_the_fix, after_the_fix=GREEN, without="", assertion_of_the_fix=ASSERTION):
    """The steps of a writer: the test, a run, the fix, a run."""
    return (f"code '{without}' '{ASSERTION}'; run $'{before_the_fix}'\n"
            f"code 'close();' '{assertion_of_the_fix}'; run $'{after_the_fix}'\n")


# Two reviewers at once look at a whole change, and one at a fix.
WHOLE = "review review"


class AgentTaskTest(unittest.TestCase):
    def assert_stages(self, stages, expected, result, note=""):
        """The stages are the ones that ran. If not, the output says why: which sessions there were, and why one ran
        once more, which the errors don't."""
        headings = [line for line in result.stdout.splitlines() if re.match(r"(\[[\w-]+\] )?=== ", line)]
        self.assertEqual(stages, expected, "\n".join([note, *headings, result.stderr[-2000:]]))

    def run_task(self, written="broken", review="PASS", task="# Fix the code.\nMore about it.", logs=None, message=None, left=None, branch=None, start=None, **settings):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, work, tools = root / "repository", root / "work", root / "tools"
        for path in (repository, work, tools):
            path.mkdir()
        for name, stand_in in (("claude", FAKE_CLAUDE), ("omp", FAKE_OMP), ("nginx", FAKE_NGINX), ("bwrap", FAKE_BWRAP)):
            (tools / name).write_text(stand_in)
            (tools / name).chmod(0o755)
        (tools / "rustfmt").write_text(FAKE_RUSTFMT)
        (tools / "rustfmt").chmod(0o755)
        (tools / "lizard").write_text(FAKE_LIZARD)
        (tools / "lizard").chmod(0o755)
        for linter in ("loq", "bun"):
            (tools / linter).write_text(FAKE_LINTER)
            (tools / linter).chmod(0o755)
        for name, log in (logs or {}).items():
            (work / "checks").mkdir(exist_ok=True)
            (work / "checks" / f"{name}.log").write_text(log)
        for name, text in (left or {}).items():
            (work / name).parent.mkdir(exist_ok=True)
            (work / name).write_text(text)
        if message:
            (work / "inbox").mkdir()
            (work / "inbox/1").write_text(message)
        (repository / "code").write_text("before\n")
        (repository / "AGENTS.md").write_text(
            "# Workflow\nhow to publish\n# Limits for code\nno panics\n# Commands\nrun Clippy\n"
        )
        (repository / "loq.toml").write_text('[[rules]]\npath = "crates/editor/editor.rs"\nmax_lines = 1\n')
        lints = repository / "tooling/lints"
        lints.mkdir(parents=True)
        (lints / "README.md").write_text("## Lints\n| `our_lint` | a mistake |\n## Run\n| All | cargo dylint |\n")
        skill = repository / ".agents/skills/gpui-test"
        skill.mkdir(parents=True)
        (skill / "SKILL.md").write_text("---\nname: gpui-test\n---\nhow to test\n")
        # As the workflow writes it for an issue, after an empty line for a task without one.
        (root / "task.md").write_text(f"\n{task}\n")
        for crate in ("agents_window", "editor", "git_ui"):
            (repository / "crates" / crate).mkdir(parents=True)
            (repository / "crates" / crate / "Cargo.toml").write_text(f'[package]\nname = "{crate}"\n\n[lib]\npath = "{crate}.rs"\n')
            (repository / "crates" / crate / "AGENTS.md").write_text(f"about {crate}\n")
            (repository / "crates" / crate / f"{crate}.rs").write_text("fn open() {}\n")
        fields = ", ".join(f"field_{number}: u32" for number in range(11))
        (repository / "crates/agents_window/agents_window.rs").write_text(f"fn open() {{}}\npub struct Panel {{ {fields} }}\n")
        (repository / "crates/AGENTS.md").write_text("about Rust\n")
        (repository / "script").mkdir()
        (repository / "script/local-ci-tests").write_text(FAKE_TESTS)
        (repository / "script/local-ci-tests").chmod(0o755)
        (repository / "script/ci-source-times").write_text(WITNESS)
        (repository / "script/ci-source-times").chmod(0o755)
        # What runs the tests of a session, so that its runs are recorded as they are.
        for name in ("agent-test", "agent-test.toml", "agent-when-green"):
            shutil.copy(SCRIPT_DIRECTORY / name, repository / "script" / name)
        (tools / "cargo").write_text(FAKE_CARGO)
        (tools / "cargo").chmod(0o755)
        # Git starts hooks and filters, and the script starts git all the time.
        if "WITNESS_GIT" in settings:
            (tools / "git").write_text(WITNESS + f'exec {shutil.which("git")} "$@"\n')
            (tools / "git").chmod(0o755)
        if settings.get("DYLINT_BUILD") == "no folder":
            settings["DYLINT_BUILD"] = str(root / "dylint")
        elif "DYLINT_BUILD" in settings:
            (root / "dylint/target").mkdir(parents=True)
            settings["DYLINT_BUILD"] = str(root / "dylint")
            for tool in ("cargo-dylint", "dylint-link"):
                (tools / tool).write_text("#!/bin/sh\n")
                (tools / tool).chmod(0o755)
        if "CLIPPY_BUILD" in settings:
            (root / "clippy/target").mkdir(parents=True)
            settings["CLIPPY_BUILD"] = str(root / "clippy")
            # script/agent-clippy runs the script of the job "Clippy" that the repository has.
            linters = SCRIPT_DIRECTORY.parent / "tooling/fast-lints"
            shutil.copy(SCRIPT_DIRECTORY / "check-code-rules", repository / "script/check-code-rules")
            shutil.copytree(linters / "src", repository / "tooling/fast-lints/src")
            (repository / "tooling/fast-lints/bin").mkdir()
            for name in ("new-violations.js", "rule-arguments.js"):
                shutil.copy(linters / "bin" / name, repository / "tooling/fast-lints/bin" / name)
            (repository / "tooling/fast-lints/package.json").write_text('{"type": "module"}')

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            # main is the same commit in every round of a task.
            date = {"GIT_AUTHOR_DATE": "2027-01-01T00:00:00Z", "GIT_COMMITTER_DATE": "2027-01-01T00:00:00Z"}
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True, env=os.environ | date)

        for name, text in (start or {}).items():
            (repository / name).parent.mkdir(parents=True, exist_ok=True)
            (repository / name).write_text(text)
            if text.startswith("#!"):
                (repository / name).chmod(0o755)
        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        if branch:
            for name, text in branch.items():
                (repository / name).write_text(text)
            git("commit", "--quiet", "--all", "--message", "The round before")
            settings.setdefault("MAIN", "HEAD~1")
        if "FAKE_CI" in settings:
            commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=repository, check=True, capture_output=True, text=True)
            (work / "start").write_text(commit.stdout)
        # A session of the pipeline runs this test with the settings of its own job.
        its_own = ("AGENT_FACTORY_PYTHON", "AGENT_OMP_ENDPOINTS", "AGENT_OMP_HIDE", "AGENT_OMP_HOME", "AGENT_OMP_TOKEN",
                   "AI_GATEWAY_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLIPPY_BUILD", "COMMAND_CODE_KEY",
                   "DYLINT_BUILD", "EFFORT", "GO_ON", "HARNESS", "MAIN", "MODEL", "MOST_FIXES", "OPENAI_API_KEY",
                   "OPENCODE_API_KEY", "REVIEW_EFFORT", "REVIEW_MODEL")
        # The loop is the same with both programs, so its tests take the one that needs nothing beside it.
        settings.setdefault("HARNESS", "claude")
        settings.setdefault("ANTHROPIC_AUTH_TOKEN", "the key")
        settings.setdefault("MODEL", "test/model")
        settings.setdefault("AGENT_FACTORY_PYTHON", sys.executable)
        settings.setdefault("OPENCODE_API_KEY", "opencode-secret-value")
        inherited = {k: v for k, v in os.environ.items() if k not in its_own}
        environment = dict(
            inherited,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_STAGES=str(root / "stages"),
            FAKE_CODE=written,
            FAKE_MODELS=str(root / "models"),
            ANTHROPIC_BASE_URL="https://model.invalid",
            FAKE_REVIEW=review,
            FAKE_REVIEWED=str(root / "reviewed"),
            RETRY_SECONDS="0",
            RUSTUP_TOOLCHAIN="nightly",
            FAKE_EFFORTS=str(root / "efforts"),
            FAKE_SESSION=str(root / "session"),
            FAKE_BUILT=str(root / "built"),
            FAKE_STARTED=str(root / "started"),
            FAKE_LEAKS=str(root / "leaks"),
            FAKE_OMP=str(root / "omp"),
            FAKE_NGINX=str(root / "nginx"),
            **settings,
        )
        result = subprocess.run(
            # A test of something that could go on without end says how long that may take.
            [*settings.get("AT_MOST", "").split(), str(SCRIPT), str(root / "task.md"), str(work)],
            cwd=repository,
            env=environment,
            capture_output=True,
            text=True,
        )
        # A task that is refused begins no stage.
        stages = (root / "stages").read_text().split() if (root / "stages").exists() else []
        self.prompts = {path.name.partition("-")[2]: path.read_text() for path in root.glob("stages.prompt-*")}
        self.left = {path.name: path.read_text() for path in work.iterdir() if path.is_file()}
        self.rules = {path.name.partition("-")[2]: path.read_text() for path in root.glob("stages.rules-*")}
        added = root / "stages.added"
        self.added = set(added.read_text().split()) if added.exists() else set()
        received = root / "stages.message"
        self.received = received.read_text() if received.exists() else ""
        models = (root / "models").read_text().split() if stages else []
        self.models = (root / "models.of").read_text().split() if stages else []
        if "REVIEW_MODEL" not in settings:
            self.assertEqual(models, [settings["MODEL"]] * len(stages), result.stderr)
        efforts = root / "efforts"
        self.efforts = efforts.read_text().split() if efforts.exists() else []
        sessions = root / "session"
        self.sessions = sessions.read_text().split() if sessions.exists() else []
        reviewed = root / "reviewed"
        self.reviewed = reviewed.read_text() if reviewed.exists() else ""
        started, leaks = root / "started", root / "leaks"
        self.started = set(started.read_text().split()) if started.exists() else set()
        self.leaks = set(leaks.read_text().split()) if leaks.exists() else set()
        built = root / "built"
        self.built = built.read_text().splitlines() if built.exists() else []
        self.omp = [json.loads(line) for line in (root / "omp").read_text().splitlines()] if (root / "omp").exists() else []
        self.endpoints = [dict(re.findall(r"(?m)^\s+([\w-]+):\s*\n\s+baseUrl: (\S+)", session["models"])) for session in self.omp]
        self.nginx = (root / "nginx").read_text() if (root / "nginx").exists() else ""
        self.adapters = [int(pid) for pid in (root / "nginx.pid").read_text().split()] if (root / "nginx.pid").exists() else []
        self.candidates = [path.read_text() for path in sorted(work.glob("candidate/*/agent-task.patch"))]
        patch = work / "agent-task.patch"
        return result, stages, patch.read_text() if patch.exists() else ""

    def test_each_provider_key_reaches_only_its_own_adapter_in_omp(self):
        providers = {
            "opencode-go": ("opencode.ai:443", "opencode-secret-value", "/inference/go"),
            "commandcode": ("api.commandcode.ai:443", "commandcode-secret-value", "/provider"),
            "vercel-ai-gateway": ("ai-gateway.vercel.sh:443", "vercel-secret-value", ""),
        }
        result, _, _ = self.run_task(
            task="# Fix the code.\nIn crates/editor/editor.rs", FAKE_CRATE="editor",
            HARNESS="omp", MODEL="commandcode/deepseek/deepseek-v4.1-flash",
            REVIEW_MODEL="vercel-ai-gateway/deepseek/deepseek-v4.1-flash",
            OPENCODE_API_KEY=providers["opencode-go"][1], COMMAND_CODE_KEY=providers["commandcode"][1],
            AI_GATEWAY_API_KEY=providers["vercel-ai-gateway"][1], CLIPPY_BUILD="a build", WITNESS_GIT="yes")
        self.assertEqual(self.left["verdict"], "PASS\n", result.stderr)
        vercel = "vercel-ai-gateway/deepseek/deepseek-v4.1-flash"
        command_code = "commandcode/deepseek/deepseek-v4.1-flash"
        writers = [session for session in self.omp if "edit" in session["tools"].split(",")]
        reviewers = [session for session in self.omp if "edit" not in session["tools"].split(",")]
        self.assertTrue(writers)
        self.assertTrue(reviewers)
        self.assertEqual({session["model"] for session in writers}, {command_code})
        self.assertEqual({session["model"] for session in reviewers}, {vercel})
        self.assertEqual([session["key"] for session in self.omp], [False] * len(self.omp))
        endpoints = self.endpoints[0]
        self.assertEqual(self.endpoints, [endpoints] * len(self.omp))
        self.assertEqual(set(endpoints), set(providers))
        self.assertEqual([session["endpoints_env"] for session in self.omp], [None] * len(self.omp))
        self.assertEqual(len({session["token"] for session in self.omp}), 1)
        self.assertEqual(len({session["hide"] for session in self.omp}), 1)
        # nginx has the key, and omp asks it with a token.
        blocks = re.split(r"(?m)^=== nginx (.+)$", self.nginx)
        configs = list(zip(blocks[1::2], blocks[2::2]))
        self.assertEqual(len(configs), 3)
        self.assertEqual(len({folder for folder, _ in configs}), 3)
        self.assertEqual({str(Path(folder).parent) for folder, _ in configs}, {self.omp[0]["hide"]})
        for provider, (host, secret, path) in providers.items():
            with self.subTest(provider):
                matching = [config for _, config in configs if f"server {host};" in config]
                self.assertEqual(len(matching), 1)
                config = matching[0]
                self.assertIn(f'proxy_set_header Authorization "Bearer {secret}";', config)
                self.assertIn(f"proxy_pass https://provider{path}/v1/responses;", config)
                for _, other_secret, _ in providers.values():
                    if other_secret != secret:
                        self.assertNotIn(other_secret, config)
                port = re.search(r"listen 127\.0\.0\.1:(\d+);", config).group(1)
                self.assertEqual(re.search(r"127\.0\.0\.1:(\d+)", endpoints[provider]).group(1), port)
        for session in self.omp:
            for provider, url in endpoints.items():
                self.assertRegex(session["models"], rf"(?m)^\s*{re.escape(provider)}:\s*\n\s*baseUrl: {re.escape(url)}")
            self.assertIn("apiKey: AGENT_OMP_TOKEN", session["models"])
            self.assertRegex(session["token"], r"^[\w-]{22}\.\d+$")
            for _, secret, _ in providers.values():
                self.assertNotIn(secret, session["models"])
        everyone = {"git", "rustfmt", "bun", "local-ci-tests", "cargo", "ci-source-times"}
        self.assertEqual(self.started & everyone, everyone, "each of them ran")
        self.assertEqual(self.leaks, set())
        self.assertEqual(len(self.adapters), 3)
        # It is stopped with the task.
        for _ in range(50):
            if all(subprocess.run(["kill", "-0", str(adapter)], capture_output=True).returncode for adapter in self.adapters):
                break
            time.sleep(0.1)
        else:
            self.fail("an adapter still runs")

    def test_a_run_needs_only_the_key_of_the_models_it_uses(self):
        result, stages, _ = self.run_task(
            HARNESS="omp", MODEL="test/model", COMMAND_CODE_KEY="", AI_GATEWAY_API_KEY="")
        self.assertEqual(self.left.get("verdict"), "PASS\n", result.stderr)
        self.assertEqual([session["model"] for session in self.omp], ["opencode-go/test/model"] * len(stages))
        self.assertEqual(set(self.endpoints[0]), {"opencode-go"})
        self.assertEqual([session["endpoints_env"] for session in self.omp], [None] * len(stages))
        self.assertEqual(len(self.adapters), 1)
        self.assertIn("server opencode.ai:443;", self.nginx)
        self.assertIn('proxy_set_header Authorization "Bearer opencode-secret-value";', self.nginx)

    def test_a_model_whose_provider_has_no_key_starts_no_session(self):
        vercel = "vercel-ai-gateway/deepseek/deepseek-v4.1-flash"
        cases = (
            ("the writing model is of Command Code",
             {"MODEL": "commandcode/deepseek/deepseek-v4.1-flash", "COMMAND_CODE_KEY": ""}, "COMMAND_CODE_KEY"),
            ("the reviewing model is of Vercel",
             {"MODEL": "test/model", "REVIEW_MODEL": vercel, "AI_GATEWAY_API_KEY": ""}, "AI_GATEWAY_API_KEY"),
            ("the writing model is bare",
             {"MODEL": "test/model", "OPENCODE_API_KEY": ""}, "OPENCODE_API_KEY"),
            ("Claude Code has no way to Command Code",
             {"MODEL": "commandcode/deepseek/deepseek-v4.1-flash", "HARNESS": "claude",
              "COMMAND_CODE_KEY": "commandcode-secret-value"}, "only omp"),
            ("Claude Code has no way to Vercel",
             {"MODEL": vercel, "HARNESS": "claude", "AI_GATEWAY_API_KEY": "vercel-secret-value"}, "only omp"),
        )
        for name, settings, reason in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(**({"HARNESS": "omp"} | settings))
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual((stages, self.nginx), ([], ""))
                # The workflow shows this line and doesn't try again.
                self.assertIn(reason, self.left.get("service-refused", ""), result.stderr)

    def test_the_reviews_can_run_on_another_model(self):
        """A model that reviews its own change lets through what it wrote wrong."""
        result, stages, _ = self.run_task(review="FAIL", REVIEW_MODEL="test/reviewer")
        self.assert_stages(" ".join(stages), f"write {WHOLE} fix review", result)
        # What a session starts by itself, such as a subagent, uses the model of that session too.
        self.assertEqual(sorted(set(self.models)), [
            "fix=test/model=test/model=test/model", "review=test/reviewer=test/reviewer=test/reviewer",
            "write=test/model=test/model=test/model"])
        self.assertIn("=== review (effort high, test/reviewer)", result.stdout)
        self.assertIn("=== write (effort medium)", result.stdout)

    def test_a_reviewer_hears_that_its_time_ends(self):
        """Two reviewers of a slow model read for eight minutes, were stopped without an answer, and began again."""
        cases = (
            ("it has much time left", {}, ""),
            ("its time is nearly over", {"REVIEW_LIMIT": "100", "REVIEW_LAST_CALL": "100"}, "This stage ends in 100 seconds"),
        )
        for name, settings, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(FAKE_LISTENING_STAGE="review", **settings)
                self.assertEqual(self.left["verdict"], "PASS\n", result.stderr)
                self.assert_stages(" ".join(stages), f"write {WHOLE}", result)
                if expected:
                    self.assertIn(expected, self.received)
                    self.assertRegex(self.received, r"Write \S+/review-(task|use)\.md now", "it names the file that counts")
                else:
                    self.assertEqual(self.received, "")

    def test_the_change_goes_back_until_nothing_is_wrong(self):
        cases = [
            ("the review finds nothing", {}, f"write {WHOLE}", "broken", "PASS"),
            ("the review finds something", {"review": "FAIL"}, f"write {WHOLE} fix review", "fixed", "PASS"),
            (
                "the fix isn't right either",
                {"review": "FAIL", "FAKE_FINDER": "fixes", "FAKE_LINTER_FINDS": "yes"},
                f"write {WHOLE}" + " fix review" * 3,
                "fixed",
                "FAIL",
            ),
            (
                "no fix begins late",
                {"review": "FAIL", "LAST_FIX": "0"},
                f"write {WHOLE}",
                "broken",
                "FAIL",
            ),
            # A fix after which only linters complain isn't counted, but not without end.
            ("only linters find something", {"FAKE_LINTER_FINDS": "yes", "MOST_FIXES": "1"}, f"write {WHOLE}" + " fix review" * 4, "fixed", "FAIL"),
            (
                "a linter and a reviewer find something",
                {"review": "FAIL", "FAKE_FINDER": "fixes", "FAKE_LINTER_FINDS": "yes", "MOST_FIXES": "1"},
                f"write {WHOLE} fix review",
                "fixed",
                "FAIL",
            ),
            ("CI has a lint left", {"FAKE_CI": "failure lint success", "MOST_FIXES": "1"}, f"write {WHOLE}" + " fix review" * 2, "fixed", "PASS"),
            ("CI has a red test left", {"FAKE_CI": "failure failure success", "MOST_FIXES": "1"}, f"write {WHOLE} fix review", "fixed", "FAIL"),
            ("nothing may be fixed", {"review": "FAIL", "MOST_FIXES": "0"}, f"write {WHOLE}", "broken", "FAIL"),
        ]
        for name, arguments, expected, code, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(**arguments)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"\n+{code}\n", patch)
                self.assertNotIn("tried", patch, "the reviewers only read")
                self.assertEqual(self.left["verdict"], f"{verdict}\n")

    def test_the_key_of_the_model_reaches_only_claude_code(self):
        everyone = {"git", "rustfmt", "bun", "local-ci-tests"}
        cases = [
            # The early build and one for each of the two checks of the change.
            ("the early build, the linters and the tests", {}, everyone, 3),
            ("Clippy", {"CLIPPY_BUILD": "a build"}, everyone | {"cargo", "ci-source-times"}, 1),
        ]
        for name, settings, started, builds in cases:
            with self.subTest(name):
                task = "# Fix the code.\nIn crates/editor/editor.rs"
                result, stages, _ = self.run_task(review="FAIL", task=task, FAKE_CRATE="editor", WITNESS_GIT="yes", **settings)
                self.assert_stages(stages, f"write {WHOLE} fix review".split(), result)
                self.assertEqual(self.built, ["--no-run -p editor"] * builds)
                self.assertEqual(self.started & started, started, "each of them ran")
                self.assertEqual(self.leaks, set())

    def test_what_clippy_can_correct_by_itself_costs_no_session(self):
        cases = [
            ("only that", "a clone", {}, f"write {WHOLE} review", "меню 🙂", None, "PASS"),
            ("CI says the same", "a clone", {"FAKE_CI": "lint success"}, f"write {WHOLE} review", "меню 🙂", None, "PASS"),
            ("and a mistake that a session has to fix", "a clone, a bad name", {}, f"write {WHOLE} fix review", "fixed", "the finding about the name", "PASS"),
            ("and a finding of a reviewer", "a clone", {"review": "FAIL"}, f"write {WHOLE} fix review", "fixed", "the finding of task", "PASS"),
            ("the code doesn't compile", "a clone, a hole", {}, f"write {WHOLE} fix review", "fixed", "redundant clone", "PASS"),
            ("the correction doesn't compile", "a clone", {"FAKE_CORRECTION": "a hole", "MOST_FIXES": "0"}, f"write {WHOLE}", "a clone", None, "FAIL"),
        ]
        for name, written, arguments, expected, code, told, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(written=written, CLIPPY_BUILD="a build", **arguments)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], f"{verdict}\n")
                self.assertIn(f"\n+{code}\n", patch)
                if told:
                    self.assertIn(told, self.prompts["fix"])
                    self.assertEqual("redundant clone" in self.prompts["fix"], "redundant clone" in told)
                if "fix" not in stages and verdict == "PASS":
                    self.assertIn("-a clone\n+меню 🙂", self.prompts["reviewfixes"], "a reviewer sees the correction")

    def test_the_next_round_goes_on_with_what_is_left(self):
        red = {"Clippy": "error[E0425]: cannot find `a`\n"}
        open_findings = {"review.md": "FAIL\nthe finding of before\n"}
        self.run_task()
        reviewed = {"history.md": self.left["history.md"]}
        cases = [
            ("the review isn't satisfied", {"left": open_findings}, "fix review", "the finding of before"),
            ("the review passed and CI is red", {"left": {"review.md": "PASS\n"}, "logs": red}, "fix review", "cannot find `a`"),
            ("it conflicts with main", {"left": {"conflicts": "a/file.rs\n"}}, "fix review", "a/file.rs"),
            ("nobody reviewed it", {}, WHOLE, None),
            ("it was reviewed, and nothing is left to fix", {"left": reviewed}, WHOLE, None),
        ]
        for name, arguments, expected, told in cases:
            with self.subTest(name):
                arguments = arguments | {"left": reviewed | arguments["left"]} if told else arguments
                result, stages, _ = self.run_task(GO_ON="true", **arguments)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], "PASS\n")
                if told:
                    self.assertIn(told, self.prompts["fix"])
                    self.assertIn(told, self.prompts["reviewfixes"], "it judges whether that is solved")
                    self.assertIn("the answer of the fix", self.prompts["reviewfixes"])

    def test_a_test_that_the_change_does_not_break_ends_the_round_after_one_fix(self):
        hung = "     TIMEOUT [  60.004s] (9/9) git_ui tests::меню_🙂"
        tests = "Checks - Tests (git_ui +15)"
        unchanged = 'echo "меню 🙂: the change does not touch git_ui" > "$AGENT_TASK_WORK/answers.md"'
        says_so = '[ "$part" = use ] || echo "Unrelated: it hangs in git_ui" >> "$AGENT_TASK_WORK/review-$part.md"'
        finds = says_so + '; [ "$part" != fixes ] || sed -i "1s/PASS/FAIL/; 1a - a finding" "$AGENT_TASK_WORK/review-$part.md"'
        red = {"FAKE_CI": "failure", "FAKE_CI_JOB": tests, "FAKE_CI_LOG": hung, "FAKE_FIXES": unchanged, "MOST_FIXES": "2"}
        once = f"write {WHOLE} fix fix review"
        twice = once + " fix fix review"
        # A fix for nothing but a lint is not counted, three times at most.
        lint = f"write {WHOLE}" + " fix fix review" * 5
        cases = [
            ("the reviewer says so", red | {"FAKE_REVIEWS": says_so}, once, "UNRELATED"),
            ("only the writer says so", red, twice, "FAIL"),
            ("the reviewer finds something", red | {"FAKE_REVIEWS": finds}, twice, "FAIL"),
            ("a linter is red", red | {"FAKE_REVIEWS": says_so, "FAKE_CI_JOB": "Checks - Clippy"}, lint, "FAIL"),
            ("the build is red", red | {"FAKE_REVIEWS": says_so, "FAKE_CI_LOG": "error[E0425]: cannot find `a`"}, twice, "FAIL"),
        ]
        for name, settings, expected, verdict in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(**settings)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], f"{verdict}\n")
                if verdict == "UNRELATED":
                    for said in ("git_ui tests::меню_🙂", "https://example.invalid/job/7", "it hangs in git_ui"):
                        self.assertIn(said, self.left["history.md"])
        # The next round has the logs of CI for the code of the branch.
        left = {"review.md": "PASS\n", f"checks/{tests}.log": hung, "history.md": "### Answer\n\nnone\n"}
        result, stages, _ = self.run_task(GO_ON="true", FAKE_CI="success", left=left, FAKE_FIXES=unchanged, FAKE_REVIEWS=says_so)
        self.assertEqual(self.left["verdict"], "UNRELATED\n", result.stderr)

    def test_a_failed_check_without_a_readable_log_starts_no_blind_fix(self):
        unread = {"checks/unavailable.md": "- Dylint: https://example.invalid/job/22 🙂\n"}
        result, stages, _ = self.run_task(GO_ON="true", left=dict(unread))
        self.assert_stages(stages, [], result)
        self.assertEqual(self.left["verdict"], "STOPPED\n")
        self.assertIn("https://example.invalid/job/22 🙂", self.left["history.md"])
        # Something else to fix makes a fix worth it, which hears about the job too.
        for name, arguments in (
            ("a finding of the review", {"left": unread | {"review.md": "FAIL\nthe finding of before\n"}}),
            ("another log", {"left": unread, "logs": {"Clippy": "error[E0425]: cannot find `a`\n"}}),
        ):
            with self.subTest(name):
                result, stages, _ = self.run_task(GO_ON="true", **arguments)
                self.assert_stages(stages[0], "fix", result)
        self.assertIn("https://example.invalid/job/22", self.prompts["fix"])

    def test_a_branch_that_nobody_reviewed_whole_is_reviewed_whole_after_its_first_fix(self):
        red = {"Clippy": "error[E0425]: cannot find `a`\n"}
        conflict = {"conflicts": "a/file.rs\n"}
        self.run_task()
        history = self.left["history.md"]
        # The branch has something that the task asks for only in part, and the fix is about another line.
        branch = {"crates/editor/editor.rs": "fn open() {} // меню 🙂 is missing\n"}
        cases = [
            ("red checks", {"logs": red}),
            ("only a conflict", {"left": conflict}),
            ("a review that did not end", {"logs": red, "left": {"history.md": "### Answer\n\nnone\n", "review.md": "FAIL\nhalf of it\n"}}),
            ("another task was reviewed", {"logs": red, "left": {"history.md": history}, "task": "# Fix the code.\nMore about it, and 🙂."}),
            ("another main was reviewed", {"logs": red, "left": {"history.md": history}, "MAIN": "HEAD"}),
        ]
        for name, arguments in cases:
            for found, expected, verdict in (("PASS", f"fix {WHOLE}", "PASS\n"), ("FAIL", f"fix {WHOLE}", "FAIL\n")):
                with self.subTest(name, found=found):
                    result, stages, _ = self.run_task(GO_ON="true", branch=branch, review=found, MOST_FIXES="1", **arguments)
                    self.assert_stages(stages, expected.split(), result)
                    self.assertEqual(self.left["verdict"], verdict, "what the branch leaves out isn't merged")
                    for reviewer in ("reviewtask", "reviewuse"):
                        if "MAIN" not in arguments:
                            self.assertIn("+fn open() {} // меню 🙂 is missing", self.prompts[reviewer], "all of the change")
                        self.assertIn("the answer of the fix", self.prompts[reviewer])
        result, stages, _ = self.run_task(GO_ON="true", branch=branch, review="FAIL", logs=red)
        self.assert_stages(stages, f"fix {WHOLE} fix review".split(), result, "the next fix is reviewed alone")
        self.assertIn("the finding of task", self.prompts["fix"])

    def test_a_reviewer_without_a_verdict_is_asked_again_and_never_counts_as_satisfied(self):
        cases = [
            ("once", "2", f"write {WHOLE} review", "PASS\n"),
            ("always", "9", f"write {WHOLE} review", None),
        ]
        for name, silences, expected, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(FAKE_SILENT="use", FAKE_SILENCES=silences)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left.get("verdict"), verdict, result.stderr)
                self.assertEqual(result.returncode == 0, verdict is not None)
                self.assertIn("\n+broken\n", patch)

    def test_a_verdict_counts_that_a_reviewer_says_instead_of_writing_it(self):
        answers = [
            ("PASS", f"write {WHOLE}"),
            ("FAIL\n- the finding said", f"write {WHOLE} fix review"),
            ("I looked at everything.", f"write {WHOLE} review"),
        ]
        for answer, expected in answers:
            with self.subTest(answer):
                result, stages, _ = self.run_task(FAKE_SILENT="use", FAKE_SILENCES="2", FAKE_ANSWER=answer)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual("the finding said" in self.prompts.get("fix", ""), answer.startswith("FAIL"))

    def test_what_each_review_said_and_what_came_of_it_is_kept(self):
        self.run_task(review="FAIL", left={"history.md": "the round before\n"})
        places = [self.left["history.md"].index(text) for text in (
            "the round before", "Review: FAIL", "the finding of task", "the answer of the fix", "Review: PASS")]
        self.assertEqual(places, sorted(places))

    def test_the_reviewers_are_shown_lines_that_may_hide_an_error(self):
        lines = {
            "let a = read().ok();": True,
            "Err(_) => {}": True,
            "#[ignore]": True,
            "let b = read()?;": False,
        }
        self.run_task(written="\n".join(lines), FAKE_CODE_FILE="crates/editor/new.rs")
        shown = self.prompts["reviewuse"].partition("judge one by one")[2]
        for line, expected in lines.items():
            with self.subTest(line):
                self.assertEqual(f"added to crates/editor/new.rs: {line}" in shown, expected)

    def test_ci_runs_next_to_the_review_and_the_same_session_fixes_what_it_finds(self):
        result, stages, patch = self.run_task(FAKE_CI="failure success")
        self.assert_stages(" ".join(stages), f"write {WHOLE} fix review", result)
        self.assertEqual(self.sessions[-2:], ["fix=continued", "review=new"])
        self.assertIn("error: the finding of CI", self.prompts["fix"])
        self.assertEqual(self.left["verdict"], "PASS\n")
        self.assertEqual(["+broken" in self.candidates[0], "+fixed" in self.candidates[1]], [True, True])
        self.assertIn("+formatted", self.candidates[0], "CI gets what is in the change in the end")
        self.assertEqual(len(self.candidates), 2)

    def test_a_fix_that_changes_nothing_keeps_what_ci_said_about_the_same_code(self):
        answers = 'echo "editor.rs:1 is right" > "$AGENT_TASK_WORK/answers.md"'
        result, stages, _ = self.run_task(FAKE_FIXES=answers, FAKE_CI="failure success success success")
        self.assert_stages(stages, f"write {WHOLE} fix fix review fix fix review fix fix review".split(), result)
        self.assertEqual(self.left["verdict"], "FAIL\n")
        self.assertEqual(len(self.candidates), 1, "the same code isn't a new candidate")

    def test_what_our_lints_find_goes_back_to_the_writer_before_ci_gets_the_code(self):
        # Stands in for the script of the job "Dylint", as the repository has it.
        lints = """#!/usr/bin/env bash
if [ -n "${LINTS_BROKEN:-}" ]; then echo "the driver does not load" >&2; exit 1; fi
if [ -n "${LINTS_SLOW:-}" ]; then sleep 30; fi
if [ -n "${LINTS_LOUD:-}" ] && grep -q lost crates/editor/save.rs; then
    for number in {1..4000}; do printf 'error: lost_error: слово 🔥 %s\\n\\n' "$number"; done
    exit 1
fi
test "$*" = "--all-targets -p editor" || { echo "error: asked for $*"; exit 1; }
if grep -q lost crates/editor/save.rs; then printf 'error: crates/editor/save.rs:1: lost_error: thrown away 🙂\\n\\n'; exit 1; fi
"""
        start = {"script/lint-own-rules": lints, "crates/editor/save.rs": "fn save() {}\n"}
        writes = "echo 'fn save() { lost }' > crates/editor/save.rs; echo done > code"
        fix = "echo 'fn save() { kept }' > crates/editor/save.rs"
        arguments = {"start": start, "FAKE_WRITES": writes, "FAKE_FIXES": 'echo "$prompt" >> "$FAKE_STAGES.message"\n' + fix,
                     "FAKE_CI": "success success", "DYLINT_BUILD": "a build"}
        result, stages, _ = self.run_task(**arguments)
        self.assert_stages(" ".join(stages), f"write {WHOLE} fix review", result)
        self.assertIn("lost_error: thrown away 🙂", self.received)
        self.assertEqual(["lost }" in patch for patch in self.candidates], [False], "CI never got the code with the finding")
        # Far more findings than a pipe holds are findings too.
        result, stages, _ = self.run_task(**arguments, LINTS_LOUD="yes")
        self.assertIn("lost_error: слово 🔥 1\n", self.received, result.stderr[-2000:])
        self.assertNotIn("could not run", self.left["history.md"])
        # If they take too long they are stopped, which is said as for broken ones.
        result, stages, _ = self.run_task(**arguments, LINTS_SLOW="yes", DYLINT_LIMIT="1", AT_MOST="timeout 25")
        self.assertIn("Our lints could not run", self.left["history.md"], result.stderr[-2000:])
        # If they are broken CI gets the code, and the notes say that nothing was looked at here.
        result, stages, _ = self.run_task(**arguments, LINTS_BROKEN="yes")
        self.assertIn("lost }", self.candidates[0], result.stderr)
        self.assertIn("Our lints could not run", self.left["history.md"])
        # So does a job that got no build for them. The marker makes the workflow say it as a warning.
        result, stages, _ = self.run_task(**arguments | {"DYLINT_BUILD": "no folder"})
        self.assertIn("lost }", self.candidates[0], result.stderr)
        self.assertIn("Our lints could not run", self.left["history.md"], result.stderr)
        self.assertIn("lints-not-run", self.left)

    def test_a_fix_that_leaves_an_old_function_far_over_the_limits_ends_the_task(self):
        seven = " ".join(f"p{number}:u8" for number in range(7))
        path = "crates/editor/paint.rs"
        plain = "# Fix the code.\nNew paint on the menu 🙂."
        for name, complexity, parameters, stops, task in (
            # A common word of the task isn't the name of the function.
            ("far over both limits", 30, seven, True, plain),
            ("a little over them", 10, "a:u8 b:u8 c:u8 d:u8", False, plain),
            ("far over one of them only", 30, "a:u8", False, plain),
            ("the task is about it", 30, seven, False, "# Split `paint`.\nIt is too long."),
            ("the task calls it", 30, seven, False, "# Fix the code.\npaint() draws too much."),
        ):
            with self.subTest(name):
                function = f"fn paint() {{}} /* {complexity} {parameters} */"
                writes = f"echo '{function} // меню 🙂' > {path}; echo done > code"
                result, stages, _ = self.run_task(
                    start={path: function + "\n"}, FAKE_WRITES=writes, review="FAIL", MOST_FIXES="1", task=task)
                self.assert_stages(" ".join(stages), f"write {WHOLE} fix" + ("" if stops else " review"), result)
                self.assertEqual(self.left["verdict"], "STOPPED\n" if stops else "PASS\n", result.stderr)
                if not stops and parameters == seven:
                    self.assertNotIn("without changing that function", self.prompts["fix"])
                if stops:
                    said = self.left["history.md"].partition("### The task has to change first")[2]
                    for word in ("`paint`", path, "7 counted parameters", "complexity of 30"):
                        self.assertIn(word, said)
                    for word in ("without changing that function", "The task has to change first"):
                        self.assertIn(word, self.prompts["fix"])

    def test_ci_gets_no_code_that_the_fast_checks_reject_and_says_nothing_about_it(self):
        # CI answers for the first candidate only while the next code is written, and that is rejected here.
        late = """
mkdir -p "$AGENT_TASK_WORK/ci/1"
echo "error: the finding of CI" > "$AGENT_TASK_WORK/ci/1/Checks - Tests.log"
echo failure > "$AGENT_TASK_WORK/ci/1/result"
"""
        first = 'if [ "$(grep -c "^fix$" "$FAKE_STAGES")" = 1 ]; then ' + late + 'echo "меню 🙂, too long" > code; fi\n'
        # Nothing of the fixes is left then, so it is the code that CI has seen.
        second = 'if [ "$(grep -c "^fix$" "$FAKE_STAGES")" = 2 ]; then echo broken > code; rm attempt; fi\n'
        cases = [
            ("between two that are clean", {"review": "FAIL", "FAKE_FIX_ALSO": first, "FAKE_CI": "late success"},
             2, ["broken", "fixed"], ["not finished", "success"]),
            ("the very first one", {"written": "меню 🙂, too long", "FAKE_CI": "success"}, 1, ["fixed"], ["success"]),
            # What CI said about the first one counts when its code comes back.
            ("before the first one comes back", {"review": "FAIL", "FAKE_FIX_ALSO": first + second, "FAKE_CI": "late success"},
             3, ["broken", "fixed"], ["not finished", "failure", "success"]),
        ]
        for name, arguments, fixes, offered, said in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(**arguments)
                self.assert_stages(stages, f"write {WHOLE}".split() + ["fix", "review"] * fixes, result)
                codes = [line[1:] for patch in self.candidates for line in patch.splitlines() if line in ("+broken", "+fixed", "+меню 🙂, too long")]
                self.assertEqual(codes, offered)
                answers = [line.removeprefix("=== CI: ") for line in result.stderr.splitlines() if line.startswith("=== CI: ")]
                self.assertEqual(answers, said, "only about the code that is checked")
                self.assertEqual(result.stderr.count("isn't offered to CI"), 1)
                self.assertEqual(self.left["verdict"], "PASS\n")
                # The one that was rejected goes back with its own findings.
                if fixes < 3:
                    self.assertIn("the finding of the linter", self.prompts["fix"])
                    self.assertNotIn("the finding of CI", self.prompts["fix"])

    def test_a_slow_ci_is_left_to_the_workflow_and_not_waited_for_when_a_reviewer_found_something(self):
        result, stages, _ = self.run_task(FAKE_CI="late", CI_LIMIT="1")
        self.assert_stages(" ".join(stages), f"write {WHOLE}", result)
        self.assertEqual(self.left["verdict"], "PASS\n")
        result, stages, _ = self.run_task(review="FAIL", FAKE_FINDER="use", FAKE_CI="late success", CI_LIMIT="60")
        self.assert_stages(" ".join(stages), f"write {WHOLE} fix review", result)
        self.assertEqual(self.left["verdict"], "PASS\n")
        self.assertNotIn("Waiting for CI", result.stderr)

    def test_a_bug_fix_passes_only_with_a_test_that_failed_without_it(self):
        other = RED.replace("editor tests", "git_ui tests")
        cases = [
            ("red for the right reason and then green", bug(RED), SHOWN, None),
            ("the id and the name beside it", bug(RED), SHOWN + " editor tests::regression", None),
            ("by its name instead of the id", bug(RED), "shown editor tests::regression", "The reviewer says"),
            ("an id that nobody gave out", bug(RED), "shown 00000000", "The reviewer says"),
            ("always green", bug(GREEN), SHOWN, "it never failed"),
            ("timed out", bug(RED.replace("FAIL", "TIMEOUT")), SHOWN, "ran out of time or crashed"),
            ("build failure", bug("error[E0425]: cannot find `menu_is_closed`"), SHOWN, "it never failed"),
            ("red only after an intermediate edit", bug(RED, without="half();"), SHOWN,
             "only after code outside tests had changed: crates/editor/editor.rs"),
            ("changed assertion", bug(RED, assertion_of_the_fix="assert!(true);"), SHOWN,
             "It failed without the fix before it was changed"),
            ("filtered out", bug("    Starting 0 tests", "    Starting 0 tests"), SHOWN, "no run of it is recorded"),
            ("a test of the same name in another crate", bug(other), SHOWN, "it never failed"),
            ("another reason than the reported one", bug(RED), "missing - the setup broke", "the setup broke"),
            ("the reviewer doesn't take it for a bug", bug(RED), "no bug", "the last reviewer doesn't"),
        ]
        for name, steps, proof, missing in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(LAST_FIX="0", FAKE_WRITES=STEPS + steps, FAKE_PROOF=proof)
                # A reviewer that picks no test that qualifies, although one does, is asked again.
                asked = " review" if missing and missing == "The reviewer says" else ""
                self.assert_stages(stages, f"write {WHOLE}{asked}".split(), result)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.left["verdict"], "UNPROVEN\n" if missing else "PASS\n", self.left["history.md"])
                if missing:
                    self.assertIn(missing, self.left["history.md"].partition("No proof of the bug fix")[2])
                else:
                    self.assertIn("меню 🙂 stays open", self.prompts["reviewtask"], "the reviewer judges the failure")

    def test_the_reviewer_alone_can_take_a_task_for_a_bug_but_other_work_is_not_affected(self):
        feature = f"code 'close();' '{ASSERTION}'\n"
        cases = [
            ("no bug", "no bug", f"write {WHOLE}", "PASS\n"),
            ("the writer names no cause", "missing - nothing failed", f"write {WHOLE}", "UNPROVEN\n"),
            ("the reviewer says nothing about it, also when asked again", "", f"write {WHOLE} review", "UNPROVEN\n"),
        ]
        for name, proof, expected, verdict in cases:
            with self.subTest(name):
                steps = STEPS + feature + 'rm "$AGENT_TASK_WORK/cause.md"\n'
                result, stages, _ = self.run_task(LAST_FIX="0", FAKE_WRITES=steps, FAKE_PROOF=proof)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)

    def test_the_reviewer_of_a_fix_is_asked_whether_the_task_is_a_bug_when_nobody_took_it_for_one(self):
        feature = f"code 'close();' '{ASSERTION}'\n"
        for name, writes, asked in [("nobody did", 'rm "$AGENT_TASK_WORK/cause.md"\n', True), ("the writer did", "", False)]:
            with self.subTest(name):
                self.run_task(review="FAIL", FAKE_WRITES=STEPS + feature + writes)
                self.assertEqual("Nobody has taken this task for a bug fix" in self.prompts["reviewfixes"], asked)

    def test_reviewers_hear_that_no_bug_is_no_answer_once_the_change_needs_a_proof(self):
        # A task asked for tests, and the writer found a bug with them. The test that proved it was there, but every
        # reviewer wrote "no bug" because of the text of the task, which never passes then.
        feature = f"code 'close();' '{ASSERTION}'\n"
        for name, writes, needed in [("a cause is named", "", True), ("none is", 'rm "$AGENT_TASK_WORK/cause.md"\n', False)]:
            with self.subTest(name):
                self.run_task(review="FAIL", FAKE_WRITES=STEPS + feature + writes)
                for stage in ("reviewtask", "reviewfixes"):
                    self.assertEqual("This change needs a proof" in self.prompts[stage], needed, stage)

    def test_a_fix_that_names_a_cause_makes_no_bug_of_a_task_that_a_reviewer_took_for_a_feature(self):
        feature = STEPS + f"code 'close();' '{ASSERTION}'\n" + 'rm "$AGENT_TASK_WORK/cause.md"\n'
        # A branch with red checks is fixed before anybody has judged the task.
        unjudged = {"GO_ON": "true", "logs": {"Clippy": "error: меню 🙂\n"}}
        cases = [
            ("a reviewer said that it is none", {"review": "FAIL", "FAKE_WRITES": feature}, "no bug", "PASS\n"),
            ("the reviewer of the fix takes it for one", {"review": "FAIL", "FAKE_WRITES": feature}, None, "UNPROVEN\n"),
            ("nobody has judged it", unjudged, "no bug", "UNPROVEN\n"),
        ]
        for name, settings, proof, verdict in cases:
            with self.subTest(name):
                # The first reviewer always says "no bug", the one of the fix what the case says.
                result, _, _ = self.run_task(
                    FAKE_CAUSE_OF_THE_FIX="editor.rs:1 a mistake of this change", FAKE_PROOF="no bug",
                    FAKE_PROOF_OF_THE_FIX=proof or "missing - nothing failed", **settings)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)
                if proof and verdict == "PASS\n":
                    self.assertIn("Nobody has taken this task for a bug fix", self.prompts["reviewfixes"])

    def test_a_change_that_a_person_merges_needs_no_proof_by_a_rust_test(self):
        tool = "echo 'меню 🙂' > script/menu-check\n"
        cases = [
            ("only a script", tool, "PASS\n"),
            ("a script and its documentation", tool + "mkdir docs; echo a > docs/menu.md\n", "PASS\n"),
            ("a script and Rust", tool + f"code 'close();' '{ASSERTION}'\n", "UNPROVEN\n"),
            ("a script and what the app loads", tool + "mkdir assets; echo a > assets/keymap.json\n", "UNPROVEN\n"),
            # Such a change is merged without anybody reading it.
            ("only documentation", "mkdir docs; echo a > docs/menu.md\n", "UNPROVEN\n"),
        ]
        for name, written, verdict in cases:
            for proof in ("no bug", "missing - only Rust tests are recorded"):
                with self.subTest(name, proof=proof):
                    result, stages, _ = self.run_task(LAST_FIX="0", FAKE_WRITES=STEPS + written, FAKE_REMINDED="true", FAKE_PROOF=proof)
                    self.assert_stages(stages, f"write {WHOLE}".split(), result)
                    self.assertEqual(self.left["verdict"], verdict, self.left["history.md"])
                    needed = verdict != "PASS\n"
                    self.assertEqual("doesn't show that" in self.received, needed, "the writer isn't asked for the impossible")
                    self.assertEqual("No test was seen to fail" in self.left["history.md"], not needed, "who merges it knows")

    def test_a_writer_that_fixed_first_has_its_proof_without_taking_the_fix_out(self):
        first = f"code 'close();' '{ASSERTION}'; run $'{GREEN}'\n"
        # The runner answers for the code that it finds: the bug is there while the fix isn't.
        result, stages, patch = self.run_task(FAKE_WRITES=STEPS + first, FAKE_PROOF=SHOWN, FAKE_BUG="close();")
        self.assert_stages(stages, f"write {WHOLE}".split(), result)
        self.assertEqual(self.received, "", "nothing is left to ask of the writer")
        self.assertEqual(self.left["verdict"], "PASS\n", self.left["history.md"])
        self.assertIn("меню 🙂 stays open", self.prompts["reviewtask"], "the reviewer judges the failure")
        self.assertIn("close();", patch, "the fix is back")

    def test_a_writer_is_told_once_when_the_code_of_main_shows_no_proof(self):
        first = f"code 'close();' '{ASSERTION}'; run $'{GREEN}'\n"
        cases = [("it does", bug(RED), "PASS\n"), ("it can't", "true\n", "UNPROVEN\n")]
        for name, then, verdict in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(LAST_FIX="0", FAKE_WRITES=STEPS + first, FAKE_REMINDED=then, FAKE_PROOF=SHOWN)
                self.assert_stages(stages, f"write {WHOLE}".split(), result)
                self.assertEqual(self.received.count("doesn't show that"), 1, result.stderr)
                self.assertNotIn("Take only the fix out", self.received)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)

    def test_a_git_repository_left_in_the_project_is_not_part_of_the_change(self):
        # As the sandbox leaves them: git can't remove one whose hooks are read-only, with or without a commit.
        left = ('git init --quiet crates/editor/xt_empty; git init --quiet xt_cherry; echo a > xt_cherry/a; '
                'git -C xt_cherry add a; git -C xt_cherry -c user.name=a -c user.email=a@a commit --quiet -m a\n')
        first = f"code 'close();' '{ASSERTION}'\n" + left + f"run $'{GREEN}'\n"
        result, _, patch = self.run_task(FAKE_WRITES=STEPS + first, FAKE_PROOF=SHOWN, FAKE_BUG="close();")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("xt_", patch)
        self.assertEqual(self.left["verdict"], "PASS\n", self.left["history.md"])
        for name in ("xt_cherry", "crates/editor/xt_empty"):
            self.assertIn(name, result.stderr, "the log names it")

    def test_the_proof_goes_on_to_the_next_round(self):
        self.run_task(FAKE_WRITES=STEPS + bug(RED), FAKE_PROOF=SHOWN)
        fixed = {"crates/editor/editor.rs": "fn open() {close();}\n#[cfg(test)]\nmod tests {\n    #[test]\n"
                 f"    fn regression() {{\n        {ASSERTION}\n    }}\n}}\n"}
        carried = {name: self.left[name] for name in ("proof.jsonl", "bug", "cause.md", "history.md")}
        carried["review.md"] = "FAIL\nthe finding of before\n"
        # As script/agent-proof wrote them before they said which code ran.
        known = ("test", "case", "result", "said", "changed")
        legacy = "".join(json.dumps({key: entry[key] for key in known if key in entry}) + "\n"
                         for entry in map(json.loads, self.left["proof.jsonl"].splitlines()))
        cases = [("with the records", carried, "PASS\n"), ("without them", {**carried, "proof.jsonl": ""}, "UNPROVEN\n"),
                 ("with records of an older version", {**carried, "proof.jsonl": legacy}, "UNPROVEN\n")]
        for name, left, verdict in cases:
            with self.subTest(name):
                # This round fixes something else, so the test has to pass once more. It passes with any code.
                result, stages, _ = self.run_task(
                    GO_ON="true", LAST_FIX="0", left=left, branch=fixed, FAKE_PROOF=SHOWN, FAKE_SAYS=GREEN.replace("\\n", "\n"))
                self.assert_stages(stages, ["fix", "review"], result)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)

    def test_a_retry_that_got_nothing_from_the_first_try_has_no_proof(self):
        fixed = {"crates/editor/editor.rs": "fn open() {close();}\n#[cfg(test)]\nmod tests {\n    #[test]\n"
                 f"    fn regression() {{\n        {ASSERTION}\n    }}\n}}\n"}
        # Also a reviewer that takes the proof for shown doesn't make one.
        result, stages, _ = self.run_task(GO_ON="true", LAST_FIX="0", branch=fixed, FAKE_PROOF=SHOWN)
        self.assert_stages(stages, WHOLE.split(), result)
        self.assertEqual(self.left["verdict"], "UNPROVEN\n", result.stderr)

    def test_a_branch_goes_on_with_a_proof_also_when_nobody_named_the_cause(self):
        # Another run has left only the branch, and with red checks a fix comes before the first review.
        fixed = {"crates/editor/editor.rs": "fn open() {close();}\n#[cfg(test)]\nmod tests {\n    #[test]\n"
                 f"    fn regression() {{\n        {ASSERTION}\n    }}\n}}\n"}
        for name, logs, expected in [("green", None, WHOLE), ("red checks", {"Tests": "error: too long"}, f"fix {WHOLE}")]:
            with self.subTest(name):
                result, stages, _ = self.run_task(GO_ON="true", branch=fixed, logs=logs, FAKE_PROOF=SHOWN, FAKE_BUG="close();")
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], "PASS\n", self.left["history.md"])
                self.assertIn("меню 🙂 stays open", "".join(self.prompts.values()), "the reviewer judges the failure")

    def test_the_reviewer_hears_the_cause_and_which_new_tests_never_failed(self):
        code = """#[gpui::test]
async fn seen_red(cx: &mut TestAppContext) {}
#[test]
fn always_green() {}
fn no_test() {}"""
        self.run_task(
            written=code,
            FAKE_CODE_FILE="crates/editor/new.rs",
            FAKE_CAUSE="editor.rs:1 forgets the emoji 🙂",
            FAKE_RUN="        FAIL [   0.005s] (1/2) editor new::seen_red\n        PASS [   0.005s] (2/2) editor new::always_green",
        )
        told = self.prompts["reviewtask"]
        self.assertIn("editor.rs:1 forgets the emoji 🙂", told)
        self.assertTrue(told.partition("New tests that never failed")[2].startswith(
            " while the change was written:\n- always_green\n\n"), told)

    def test_a_writer_that_gives_up_after_its_edits_is_asked_once_whether_that_is_a_reason(self):
        # One removed every place of its task, had green tests, and gave it back because a linter wanted two
        # functions split. Three minutes of work that was right were thrown away.
        gives_up = 'echo "$FAKE_CODE" > code\necho "$FAKE_STOPS" > "$AGENT_TASK_WORK/stopped.md"\n'
        first = 'if [ "$(grep -c "^write$" "$FAKE_STAGES")" = 1 ]; then ' + gives_up
        cases = [
            ("it finishes the change then", first + "else echo done > code; fi", ["write", "write", *WHOLE.split()], "PASS\n"),
            ("it stays with it", gives_up, ["write", "write"], "STOPPED\n"),
        ]
        for name, writes, expected, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(FAKE_STOPS="Say what happens to the draft 🙂, что с черновиком.", FAKE_WRITES=writes)
                self.assert_stages(stages, expected, result)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)
                self.assertIn("Say what happens to the draft 🙂, что с черновиком.", self.prompts["write"])
                self.assertIn("Your change is still there", self.prompts["write"])
                if verdict == "STOPPED\n":
                    self.assertIn("Say what happens to the draft 🙂", self.left["history.md"])
                    self.assertEqual(patch, "", "nothing half-done goes on")
                else:
                    self.assertIn("+done", patch)

    def test_a_writer_that_gives_up_before_its_first_edit_is_asked_once_whether_that_is_a_reason(self):
        # One read two files and gave a task of the usual size back after 46 seconds, because it was "beyond a single change".
        gives_up = 'echo "$FAKE_STOPS" > "$AGENT_TASK_WORK/stopped.md"\n'
        first = 'if [ "$(grep -c "^write$" "$FAKE_STAGES")" = 1 ]; then ' + gives_up
        cases = [
            ("it does the task then", first + 'else echo done > code; fi', ["write", "write", *WHOLE.split()], "PASS\n"),
            ("it stays with it", gives_up, ["write", "write"], "STOPPED\n"),
            ("it only takes the reason back", first + "fi", ["write", "write"], "STOPPED\n"),
        ]
        for name, writes, expected, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(FAKE_STOPS="Too many places 🙂, слишком много.", FAKE_WRITES=writes)
                self.assert_stages(stages, expected, result)
                self.assertEqual(self.left["verdict"], verdict, result.stderr)
                self.assertIn("Too many places 🙂, слишком много.", self.prompts["write"])
                self.assertEqual("+done" in patch, verdict == "PASS\n")
                if verdict == "STOPPED\n":
                    self.assertIn("Too many places 🙂", self.left["history.md"])

    def test_a_writer_that_gives_up_with_red_tests_leaves_its_work_to_the_others(self):
        result, stages, patch = self.run_task(
            review="FAIL", FAKE_STOPS="The push 🙂 isn't finished.", FAKE_WRITES=f"""
echo "$FAKE_CODE" > code
echo "$FAKE_STOPS" > "$AGENT_TASK_WORK/stopped.md"
mkdir -p "$AGENT_TASK_WORK/runs"
echo "test a_red_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
""", LAST_CALL="0", VERY_LAST_CALL="0", WRITE_LIMIT="100")
        self.assert_stages(stages, f"write {WHOLE} fix review".split(), result)
        self.assertIn("The push 🙂 isn't finished.", self.prompts["reviewtask"])
        self.assertIn("fixed", patch)
        self.assertEqual(self.left["verdict"], "PASS\n")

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
            ("the code compiles", "written", None, f"write {WHOLE}"),
            ("the first session left it broken", broken, None, f"write {WHOLE} fix review"),
            ("the fix left it broken", broken, broken, f"write {WHOLE} fix review fix review"),
        ]
        for name, written, after_fix, expected in cases:
            with self.subTest(name):
                settings = {"FAKE_FIX": after_fix} if after_fix else {}
                result, stages, patch = self.run_task(written=written, FAKE_CRATE="editor", **settings)
                self.assert_stages(stages, expected.split(), result)
                self.assertNotIn(broken, patch)

    def test_a_large_change_does_not_end_the_run(self):
        # The diff of a fix had 395 KB. What cut it ended git too early, and with it the script, without a verdict.
        large = "seq 6000 | sed 's/.*/let line_& = read().ok(); \\/\\/ the меню 🙂 and as much text as most lines of code have/' > "
        cases = [
            ("the diff of a fix", {"review": "FAIL", "FAKE_FIX_ALSO": large + "large.txt"}, f"write {WHOLE} fix review", "fixes"),
            ("the lines to judge one by one", {"FAKE_WRITES": large + "crates/editor/large.rs"}, f"write {WHOLE}", "task"),
        ]
        for name, arguments, expected, reviewer in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(**arguments)
                self.assertGreater(len(patch.encode()), 500_000)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(self.left["verdict"], "PASS\n")
                self.assertIn("let line_1 = read().ok();", self.prompts[f"review{reviewer}"])
                self.assertLess(len(self.prompts[f"review{reviewer}"].encode()), 400_000, "it is still cut")

    def test_the_writer_hears_of_the_old_tests_that_it_broke(self):
        result, stages, _ = self.run_task(written="breaks an old test", FAKE_CRATE="editor")
        self.assert_stages(stages, f"write {WHOLE} fix review".split(), result)
        self.assertIn("an_old_test", self.prompts["fix"])
        self.assertEqual(self.left["verdict"], "PASS\n")

    def test_no_stage_waits_for_tests_that_are_still_being_built(self):
        result, stages, _ = self.run_task(written="builds for minutes", review="FAIL", FAKE_CRATE="editor")
        self.assert_stages(stages[:4], f"write {WHOLE} fix".split(), result)
        self.assertIn("The tests were stopped.", result.stdout + result.stderr)

    def test_the_logs_of_red_checks_are_told_once_and_in_short(self):
        noise = "Compiling something\n" * 20_000
        same = "^[[1m^[[91merror[E0425]^[[0m: cannot find `a`\n   --> crates/editor/src/a.rs:5:4\n"
        result, stages, _ = self.run_task(
            GO_ON="true",
            logs={
                "Clippy": f"{noise}{same}##[error]exit code 1\n{noise}",
                "Tests 1": f"{noise}{same}##[error]exit code 101\n",
                "Format": f"{noise}crates/editor/src/a.rs is too long\n##[error]exit code 1\n{noise}",
            },
        )
        self.assert_stages(stages, f"fix {WHOLE}".split(), result)
        prompt = self.prompts["fix"]
        self.assertEqual(prompt.count("cannot find `a`"), 1, "both jobs fail for this")
        self.assertIn("error[E0425]: cannot find", prompt)
        self.assertIn("a.rs is too long", prompt)
        self.assertLess(len(prompt), 15_000)

    def test_a_failed_check_without_an_error_of_the_compiler_shows_what_came_before_its_end(self):
        noise = "Compiling something\n" * 200
        finding = "crates/editor/src/меню.rs:145: cyclomatic_complexity: run has a complexity of 62/8 🙂\n"
        green = "test slow has been running for over 60 seconds\ntest slow ... ok\ntest result: ok. 3 passed; 0 failed;\n"
        cases = [
            # A job goes on after a step that failed, and the tests of the steps before and after it are green.
            ("next to green tests", f"{green}{noise}{finding}##[error]exit code 2\n{noise}{green}"),
            ("after long lines", f"{noise}{('a' * 1000 + chr(10)) * 50}{finding}##[error]exit code 2\n{noise}"),
        ]
        for name, log in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(GO_ON="true", logs={"Format": log})
                self.assertIn(finding, self.prompts["fix"], result.stderr)
                self.assertNotIn("3 passed", self.prompts["fix"])
                self.assertLess(len(self.prompts["fix"]), 15_000)

    def test_what_different_checks_find_stands_on_lines_of_its_own(self):
        result, _, _ = self.run_task(written="<<<<<<< a bad name 🙂, too long", CLIPPY_BUILD="a build")
        told = self.prompts["fix"].splitlines()
        for line in ("the finding of the linter", "code:1: leftover conflict marker", "Clippy says:"):
            with self.subTest(line):
                self.assertIn(line, told, result.stderr)

    def test_what_the_compiler_only_warns_of_is_shown_because_ci_fails_for_it(self):
        warnings = [
            "warning: unused variable: `a`",
            "warning: method `a` is never used",
            "warning: type `A` is more private than the item `b`",
            "warning: variable does not need to be mutable",
            "warning: unreachable pattern",
        ]
        for warning in warnings:
            with self.subTest(warning):
                noise = "Compiling something\n" * 200
                log = f"{noise}{warning}\n{noise}error: could not compile `editor`\n"
                result, _, _ = self.run_task(GO_ON="true", logs={"Tests": log})
                self.assertIn(warning, self.prompts["fix"], result.stderr)

    def test_the_reviewers_read_what_the_summary_says_is_missing(self):
        missing = "The rule isn't switched on."
        self.run_task()
        history = self.left["history.md"]
        for name, settings in (("a whole change", {}), ("a fix", {"GO_ON": "true"})):
            with self.subTest(name):
                left = {"summary.md": missing, "review.md": "FAIL\na finding\n", "history.md": history}
                result, _, _ = self.run_task(left=left, **settings)
                prompt = self.prompts["reviewfixes" if settings else "reviewtask"]
                self.assertIn(missing, prompt, result.stderr)

    def test_a_prompt_can_be_longer_than_an_argument(self):
        result, stages, _ = self.run_task(task="# Fix the code.\n" + "a long log\n" * 20_000)
        self.assert_stages(stages, f"write {WHOLE}".split(), result)

    def test_a_session_starts_with_the_rules_it_needs_and_no_others(self):
        result, _, _ = self.run_task(task="Fix it\nin crates/editor/src/editor.rs")
        for stage, wanted in (
            ("write", ["no panics", "about Rust", "our_lint", "how to test", "about editor", "crates/editor/editor.rs 1 of 1\n"]),
            ("review", ["no panics", "about Rust", "our_lint"]),
        ):
            with self.subTest(stage):
                for text in wanted:
                    self.assertIn(text, self.rules[stage], result.stderr)
                for text in ("how to publish", "run Clippy", "name: gpui-test", "about git_ui", "cargo dylint"):
                    self.assertNotIn(text, self.rules[stage])
        # Experiments have a folder of their own outside the project, which the writer may work in.
        folder = self.rules["write"].partition("To try out git or another tool, work in ")[2].partition(",")[0]
        self.assertTrue(folder.startswith("/"), folder)
        self.assertNotIn("/repository", folder)
        self.assertNotIn("/work", folder)
        self.assertEqual(self.added, {folder}, "Claude Code is given the folder")

    def test_the_writer_hears_of_the_limits_for_fields_before_ci_does(self):
        copy = "cp crates/agents_window/agents_window.rs crates/editor/editor.rs"
        result, _, _ = self.run_task(task="Agents window: fix it", FAKE_WRITES=copy)
        self.assertIn("crates/agents_window/agents_window.rs:2: Panel\n", self.rules["write"], result.stderr)
        self.assertIn("crates/editor/editor.rs:2: too_many_fields: ", self.prompts["fix"])
        self.assertNotIn("agents_window.rs:2: too_many_fields: ", self.prompts["fix"], "the change leaves that one alone")

    def test_a_message_reaches_the_session_that_writes(self):
        message = "Прочти 🙂 this\nfirst"
        result, _, _ = self.run_task(message=message, FAKE_LISTENING_STAGE="write")
        self.assertEqual(self.received, f"{message}\n", result.stderr)

    def test_a_session_hears_that_its_time_ends(self):
        result, _, _ = self.run_task(FAKE_LISTENING_STAGE="write", WRITE_LIMIT="300")
        self.assertIn("This stage ends in 5 minutes.", self.received, result.stderr)
        # With red tests it would stop in the middle of finding out why.
        result, _, _ = self.run_task(FAKE_LISTENING_STAGE="write", FAKE_LEAVES_RED="1", WRITE_LIMIT="302")
        self.assertEqual(self.received, "", result.stderr)

    def test_a_session_that_ends_with_red_tests_goes_on(self):
        cases = [
            ("they are green", {}, 0),
            ("they are red once", {"FAKE_RED": "1"}, 1),
            ("they stay red", {"FAKE_RED": "9"}, 2),
            ("there is no time left", {"FAKE_RED": "1", "WRITE_LIMIT": "100", "LAST_CALL": "0", "VERY_LAST_CALL": "0"}, 0),
        ]
        for name, settings, times in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(**settings)
                self.assertEqual(self.received.count("test a_red_test ... FAILED"), times, result.stderr)
                self.assert_stages(stages, f"write {WHOLE}".split(), result, "what is still red is for the tests of CI")

    def test_the_review_sees_new_files(self):
        result, _, _ = self.run_task()
        self.assertIn("\n+formatted\n", self.reviewed, result.stderr)

    def test_a_call_that_fails_is_made_once_more(self):
        cases = [
            ("once", "1", True, f"write {WHOLE} fix fix review"),
            ("twice", "2", False, f"write {WHOLE} fix fix"),
        ]
        for name, failures, passes, expected in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(
                    review="FAIL", FAKE_FAILING_STAGE="fix", FAKE_FAILURES=failures
                )
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(result.returncode == 0, passes, result.stderr)
                # What was done before the service failed isn't lost.
                self.assertIn("\n+fixed\n" if passes else "\n+broken\n", patch)

    def test_it_says_when_the_service_failed_also_when_asked_again(self):
        cases = [
            ("overloaded twice", "fix", "2", "529", True),
            ("a reviewer's requests fail", "review", "99", "500", True),
            ("overloaded once", "fix", "1", "529", False),
            ("a request that is wrong stays wrong", "fix", "2", "400", False),
            ("a limit of the plan is reached", "fix", "2", "429", False),
            ("no answer of the service", "fix", "2", "", False),
        ]
        for name, stage, failures, status, said in cases:
            with self.subTest(name):
                self.run_task(review="FAIL", FAKE_FAILING_STAGE=stage, FAKE_FAILURES=failures, FAKE_API_STATUS=status)
                self.assertEqual("service-failed" in self.left, said)

    def test_it_says_why_the_service_refuses_the_requests(self):
        cases = [
            ("a limit is reached", "fix", "2", "429", True),
            ("the key of a reviewer is wrong", "review", "99", "401", True),
            ("there is no such model", "write", "2", "404", True),
            ("refused only once", "fix", "1", "429", False),
            ("the service itself fails", "fix", "2", "529", False),
            ("no answer of the service", "fix", "2", "", False),
        ]
        said = "API Error: лимит 🙂 is\nreached. " + "More about it. " * 40
        for name, stage, failures, status, refused in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(
                    review="FAIL", left={"service-refused": "HTTP 400: of the round before\n"}, FAKE_FAILING_STAGE=stage,
                    FAKE_FAILURES=failures, FAKE_API_STATUS=status, FAKE_API_SAYS=said.replace("\n", "\\n"))
                reason = f"HTTP {status}: " + said.replace("\n", " ")[:300]
                self.assertEqual(self.left.get("service-refused"), f"{reason}\n" if refused else None, result.stderr)
                self.assertEqual(f"=== The model's service refuses the requests: {reason}\n" in result.stdout, refused)
                self.assertEqual(result.returncode == 0, name == "refused only once")

    def test_a_stage_that_runs_out_of_time_hands_on_what_it_wrote(self):
        cases = [
            ("no test is red", {"FAKE_HANGING_STAGE": "write"}, "write"),
            ("the tests are red", {"FAKE_HANGING_STAGE": "write", "FAKE_LEAVES_RED": "1"}, "write write"),
            ("it ends by itself with red tests", {"FAKE_RED": "1", "LAST_CALL": "0", "VERY_LAST_CALL": "0"}, "write write"),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(WRITE_LIMIT="3", MORE_TIME="2", **settings)
                self.assert_stages(stages, f"{expected} {WHOLE}".split(), result)
                self.assertEqual("test a_red_test ... FAILED" in self.prompts["write"], expected == "write write")
                writes = [session for session in self.sessions if session.startswith("write")]
                self.assertEqual(writes, ["write=new", "write=continued"][: len(writes)], "the same session goes on")
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_fix_that_breaks_tests_is_taken_back(self):
        cases = [
            ("once", {"FAKE_WORSE": "1"}, "fix fix review", "fixed", "PASS"),
            ("each time", {"FAKE_WORSE": "9", "MOST_FIXES": "2"}, "fix fix", "broken", "FAIL"),
        ]
        for name, settings, expected, code, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(review="FAIL", left={"summary.md": "what it does"}, **settings)
                self.assert_stages(stages, f"write {WHOLE} {expected}".split(), result)
                self.assertIn(f"\n+{code}\n", patch)
                self.assertNotIn("worse", patch + self.left["summary.md"])
                self.assertEqual(self.left["verdict"].strip(), verdict)
                self.assertIn("the finding of task", self.left["review.md"] if verdict == "FAIL" else self.prompts["fix"])
                for told in ("- an_old_test\n`git diff ", "the answer of the fix", "the finding of task"):
                    self.assertIn(told, self.prompts["fix"])
                fixes = [session for session in self.sessions if session.startswith("fix")]
                self.assertEqual(fixes, ["fix=continued", "fix=new"])

    def test_a_fix_stays_when_its_red_test_only_fails_sometimes(self):
        result, stages, _ = self.run_task(review="FAIL", FAKE_WORSE="1", FAKE_SOMETIMES="1")
        self.assert_stages(stages, f"write {WHOLE} fix review".split(), result)

    def test_every_stage_runs_at_the_effort_chosen_for_it(self):
        cases = [
            ("by default", {}, "medium", "high"),
            ("as chosen", {"EFFORT": "low", "REVIEW_EFFORT": "xhigh"}, "low", "xhigh"),
        ]
        for name, settings, writes, reviews in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(review="FAIL", **settings)
                expected = [f"write={writes}", *[f"review={reviews}"] * 2, f"fix={writes}", f"review={reviews}"]
                self.assertEqual(self.efforts, expected, result.stderr)

    def test_only_the_stages_that_write_continue_a_session(self):
        new = "review=new review=new"
        cases = [
            ("all go on", {}, f"write=new {new} fix=continued review=new"),
            (
                "a new one after a failure",
                {"FAKE_FAILING_STAGE": "fix", "FAKE_FAILURES": "1"},
                f"write=new {new} fix=continued fix=new review=new",
            ),
            (
                "a new one after two fixes that weren't right",
                {"FAKE_FINDER": "fixes", "FAKE_LINTER_FINDS": "yes"},
                f"write=new {new}" + " fix=continued review=new" * 2 + " fix=new review=new",
            ),
        ]
        for name, settings, expected in cases:
            with self.subTest(name):
                result, _, _ = self.run_task(review="FAIL", **settings)
                self.assertEqual(self.sessions, expected.split(), result.stderr)

    def test_the_log_shows_what_the_model_does(self):
        result, _, _ = self.run_task()
        for line in ("[use] === review", "working on write", 'Bash {"command":"ls crates"}'):
            self.assertIn(line, result.stdout)

    def test_the_commit_is_formatted_and_named_after_the_task(self):
        result, _, patch = self.run_task()
        self.assertIn("Subject: [PATCH] Fix the code.\n", patch, result.stderr)
        self.assertIn("\n+formatted\n", patch)

    def test_a_fail_without_a_finding_is_no_answer_and_does_not_go_on_without_end(self):
        # Nobody can fix it, and nothing counted how often it was asked for: 140 reviews in a minute.
        says = """if [ "$part" = use ]; then echo FAIL; else printf 'FAIL\\nProof: no bug\\n'; fi > "$AGENT_TASK_WORK/review-$part.md" """
        result, stages, _ = self.run_task(FAKE_REVIEWS=says, AT_MOST="timeout 40")
        self.assert_stages(" ".join(stages[:12]), f"write {WHOLE} {WHOLE}", result)
        self.assertNotEqual(self.left.get("verdict"), "PASS\n")
        for part, said in (("task", "FAIL\nProof: no bug\n"), ("use", "FAIL\n")):
            with self.subTest(part):
                self.assertIn("It says FAIL without a finding", self.prompts[f"review{part}"])
                self.assertIn(f"It was:\n\n{said}\n", self.prompts[f"review{part}"])

    def test_the_log_tells_a_session_that_failed_from_a_review_that_is_asked_for_again(self):
        # A session that ends with an error, once and then for good.
        for failures, said in (("1", "is asked again"), ("2", "is not asked again")):
            with self.subTest(failures=failures):
                result, _, _ = self.run_task(FAKE_FAILING_STAGE="write", FAKE_FAILURES=failures)
                self.assertIn(f"=== The write session ended with code 1 and {said}", result.stdout, result.stderr[-2000:])
                self.assertNotIn("is reviewed again", result.stdout)
        # A reviewer that gave no answer in a session that ended well.
        result, _, _ = self.run_task(FAKE_SILENT="use", FAKE_SILENCES="2")
        self.assertIn('=== The part "use" is reviewed again: Its first line is not exactly PASS or FAIL.', result.stdout,
                      result.stderr[-2000:])
        self.assertNotIn("session ended with code", result.stdout)
        self.assertNotIn('The part "task" is reviewed again', result.stdout)

    def test_what_a_reviewer_tries_out_leaves_the_file_that_the_other_one_reads(self):
        # Git maps a file of the project into memory while it reads it. The other reviewer cut it short, and
        # git ended with SIGBUS, so that reviewer was asked again.
        writes = 'echo "меню 🙂" > code; ln code "$AGENT_TASK_WORK/read-by-git"'
        result, _, _ = self.run_task(FAKE_WRITES=writes)
        self.assertEqual(self.left["read-by-git"], "меню 🙂\n", result.stderr[-2000:])

    def test_only_an_exact_verdict_counts_and_who_gives_another_hears_why(self):
        finding = "\n\n- editor.rs:1 loses the text 🙂"
        unclear = "Its first line is not exactly PASS or FAIL"
        # What the reviewers of both parts say first. The second time they say PASS.
        says = """said="FAKE_SAYS_$part"
if mkdir "$FAKE_STAGES.asked-$part" 2> /dev/null; then printf '%s\\nProof: no bug\\n' "${!said}" > "$AGENT_TASK_WORK/review-$part.md"; fi"""
        cases = [
            ("**PASS**", "PASSPASS", None, "PASS\n"),
            ("\n# PASS.", "`PASS`:", None, "PASS\n"),
            ("**FAIL**" + finding, "\nFAIL" + finding, None, "FAIL\n"),
            ("NOT PASS", "PASS/FAIL", unclear, "PASS\n"),
            ("FAILED" + finding, "PASS with comments" + "я" * 3000, unclear, "PASS\n"),
            ("PASS" + finding, "# PASS" + finding, "It says PASS and has a finding", "PASS\n"),
        ]
        for task, use, why, verdict in cases:
            with self.subTest(task=task, use=use[:20]):
                result, stages, _ = self.run_task(
                    FAKE_REVIEWS=says, FAKE_SAYS_task=task, FAKE_SAYS_use=use, MOST_FIXES="0", AT_MOST="timeout 60")
                self.assert_stages(" ".join(stages[:12]), f"write {WHOLE} {WHOLE}" if why else f"write {WHOLE}", result)
                self.assertEqual(self.left.get("verdict"), verdict, result.stderr[-2000:])
                if verdict == "FAIL\n":
                    self.assertEqual(self.left["review.md"].split(finding), ["FAIL", "", "\n"])
                for part, said in (("task", task), ("use", use)) if why else ():
                    self.assertIn(why, self.prompts[f"review{part}"])
                    self.assertIn(said[:2000], self.prompts[f"review{part}"], "it sees what it has to correct")
                    self.assertNotIn("я" * 2000, self.prompts[f"review{part}"])

    def test_a_writer_that_took_its_edits_back_hears_nothing_of_their_red_tests(self):
        took_back = STEPS + f"code '' '{ASSERTION}'; run $'{RED}'\ngit checkout --quiet -- crates\n"
        gives_up = 'echo "Too much for one change 🙂, слишком много." > "$AGENT_TASK_WORK/stopped.md"\n'
        writes = ('if [ "$(grep -c "^write$" "$FAKE_STAGES")" = 1 ]; then\n' + took_back + gives_up +
                  'else echo done > code; rm "$AGENT_TASK_WORK/cause.md"; fi')
        result, stages, patch = self.run_task(FAKE_WRITES=writes, FAKE_REMINDED="true")
        self.assertEqual(self.received, "", "neither of red tests nor of a proof for code that isn't there")
        self.assert_stages(stages, f"write write {WHOLE}".split(), result)
        self.assertIn("Too much for one change 🙂, слишком много.", self.prompts["write"])
        self.assertEqual(self.left["verdict"], "PASS\n")
        self.assertIn("\n+done\n", patch)

    def test_a_writer_that_changes_nothing_is_asked_once_more_and_nobody_reviews_it(self):
        summary = 'echo "All of it is done 🙂, всё готово." > "$AGENT_TASK_WORK/summary.md"\n'
        again = summary + 'if [ "$(grep -c "^write$" "$FAKE_STAGES")" = 2 ]; then '
        cases = [
            ("it changes nothing again", summary, "write write", "FAIL\n", "### The writer changed nothing\n\nAll of it is done 🙂, всё готово."),
            ("it does the task then", again + "echo done > code; fi", f"write write {WHOLE}", "PASS\n", "Review: PASS"),
            ("it says why it can't", again + 'echo "Which menu 🙂?" > "$AGENT_TASK_WORK/stopped.md"; fi', "write write", "STOPPED\n", "Which menu 🙂?"),
        ]
        for name, writes, expected, verdict, told in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(FAKE_WRITES=writes, FAKE_CI="success")
                self.assert_stages(stages, expected.split(), result)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.left["verdict"], verdict)
                self.assertEqual(self.sessions[:2], ["write=new", "write=continued"])
                self.assertIn(told, self.left["history.md"])
                self.assertEqual([bool(self.candidates), "+done" in patch], [verdict == "PASS\n"] * 2, "CI gets nothing that is empty")

    def test_a_fix_that_throws_the_change_away_is_taken_back_and_not_reviewed(self):
        # The reviewer of a fix looks only at what was wrong before, and nothing of that was there any more.
        fixes = """if [ "$(grep -c "^fix$" "$FAKE_STAGES")" = 1 ]; then
  git reset --quiet --hard
  echo "Reverted to the original 🙂" > "$AGENT_TASK_WORK/answers.md"
else echo fixed > code; fi"""
        result, stages, patch = self.run_task(review="FAIL", FAKE_FIXES=fixes)
        self.assertIn("\n+formatted\n", patch, "the rest of the change is there again")
        self.assertIn("\n+fixed\n", patch)
        self.assert_stages(stages, f"write {WHOLE} fix fix review".split(), result)
        self.assertEqual(self.sessions[3:5], ["fix=continued", "fix=new"])
        for told in ("the finding of task", "Reverted to the original 🙂"):
            self.assertIn(told, self.prompts["fix"])
        self.assertEqual(self.left["verdict"], "PASS\n")

    def test_a_fix_without_an_edit_is_asked_for_one_before_anybody_reads_the_same_code_again(self):
        # Two fixes of seven seconds changed no file, and each was followed by a review of the same code.
        prompt = 'echo "$prompt" >> "$FAKE_STAGES.message"\n'
        answer = 'echo "editor.rs:1 is right 🙂, верно." > "$AGENT_TASK_WORK/answers.md"\n'
        odd = 'if [ "$(($(grep -c "^fix$" "$FAKE_STAGES") % 2))" = 1 ]; then '
        cases = [
            ("it does nothing at all", "true\n", "fix fix fix fix", "FAIL\n", "fix=continued fix=continued fix=new fix=continued"),
            ("it only says that the finding is right", odd + answer + "fi\n", "fix fix fix fix", "FAIL\n", None),
            ("it says why the finding is wrong", answer, "fix fix review", "PASS\n", None),
            ("it makes the edit then", odd + "true; else echo fixed > code; fi\n", "fix fix review", "PASS\n", None),
        ]
        for name, fixes, expected, verdict, sessions in cases:
            with self.subTest(name):
                result, stages, _ = self.run_task(review="FAIL", MOST_FIXES="2", FAKE_FIXES=prompt + fixes)
                self.assert_stages(stages, f"write {WHOLE} {expected}".split(), result)
                self.assertEqual(self.left["verdict"], verdict)
                self.assertEqual(self.received.count("the finding of task"), expected.count("fix"), "each session has the findings")
                if sessions:
                    self.assertEqual(self.sessions[3:], sessions.split())
                if verdict == "FAIL\n":
                    self.assertEqual(self.left["review.md"], "FAIL\nthe finding of task\n")
                    self.assertEqual(self.left["history.md"].count("### The fix changed nothing"), 2)

    def test_a_missing_proof_goes_back_to_the_writer_once(self):
        # Seven of 32 runs ended without a merge for a proof that the writer never heard was missing.
        always_green = STEPS + f"code 'close();' 'assert!(true);'; run $'{GREEN}'\n"
        breaks = """echo "an_old_test $(git write-tree)" > "$AGENT_TASK_WORK/suite-passed"
echo worse > code
mkdir -p "$AGENT_TASK_WORK/runs"
echo "test an_old_test ... FAILED" > "$AGENT_TASK_WORK/runs/red"
"""
        cases = [
            # None of them counts as one of the fixes, and there are none here.
            ("the test qualifies then", STEPS + bug(RED), "fix review", "PASS\n"),
            ("it still passes with the code of main", STEPS + f"code 'close();' '{ASSERTION}'; run $'{GREEN}'\n", "fix review", "UNPROVEN\n"),
            ("no test can show it", 'echo "No test here shows it 🙂" > "$AGENT_TASK_WORK/cause.md"\n', "fix fix", "UNPROVEN\n"),
            ("the fix breaks another test", breaks, "fix", "UNPROVEN\n"),
        ]
        for name, fixes, expected, verdict in cases:
            with self.subTest(name):
                result, stages, patch = self.run_task(
                    FAKE_WRITES=always_green, FAKE_FIXES='echo "$prompt" >> "$FAKE_STAGES.message"\n' + fixes, MOST_FIXES="0",
                    FAKE_PROOF="missing - the test shows nothing 🙂", FAKE_PROOF_OF_THE_FIX=SHOWN)
                self.assert_stages(stages, f"write {WHOLE} {expected}".split(), result)
                self.assertEqual(self.left["verdict"], verdict, self.left["history.md"])
                for told in ("a bug fix isn't merged without one test that fails", "the test shows nothing 🙂", "it never failed"):
                    self.assertIn(told, self.received.partition("The task:")[0])
                self.assertNotIn("worse", patch)

    def test_recorded_review_answers_are_decided_as_expected(self):
        def answers(part, text):
            return f'if [ "$part" = {part} ]; then printf \'%b\' "{text}" > "$AGENT_TASK_WORK/review-$part.md"; fi'

        feature = STEPS + f"code 'close();' '{ASSERTION}'\n" + 'rm "$AGENT_TASK_WORK/cause.md"\n'
        cases = (
            ("use-review-without-a-proof-line", "PASS", "the reviewer of the use judges no proof",
             {"FAKE_WRITES": STEPS + bug(RED), "FAKE_PROOF": SHOWN, "FAKE_REVIEWS": answers("use", "PASS\\n")}),
            ("pass-with-a-finding", "NONE", "a finding contradicts the verdict",
             {"FAKE_WRITES": feature, "FAKE_REVIEWS": answers("task", "PASS\\n- editor.rs:1 loses text 🙂\\nProof: no bug\\n")}),
            ("not-pass", "NONE", "no exact verdict",
             {"FAKE_WRITES": feature, "FAKE_REVIEWS": answers("task", "NOT PASS\\nProof: no bug\\n")}),
        )
        for name, expected, reason, settings in cases:
            with self.subTest(name):
                self.run_task(**settings)
                self.assertEqual(self.left.get("verdict", "NONE\n").strip(), expected, reason)


if __name__ == "__main__":
    unittest.main()
