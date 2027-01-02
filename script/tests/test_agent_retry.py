"""A run of "Agent task" goes on once by itself when a runner, a fetch or a service failed, and stops else.

The jobs of agent-task-one.yml run as GitHub would run them: their `if` and `with` are evaluated here, which
is all that this does in place of GitHub Actions. The jobs that decide run their steps from the workflows,
with a stand-in for gh. What a round of the model would leave behind is given by each case.
"""

import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY
from test_agent_merge import SHELLS
from test_agent_snapshot import load

RUN = "66"
BRANCH = f"agent/issue-12-{RUN}"
LOST = "The hosted runner lost communication with the server."
FETCH = "Remember where the work starts and merge main"
SERVICE = "The model's service answered with an error, also when asked again."
WRITE = "Write, review and fix"
SCAN = "Search what is uploaded for the key of the model"

# Stands in for GitHub: answers with what the scenario says and writes down what would change something.
FAKE_GH = """#!/usr/bin/env python3
import json, os, re, subprocess, sys
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_GH"])
state = json.loads((root / "state").read_text())
call = " ".join(arguments)
with open(root / "calls", "a") as calls:
    calls.write(call.replace("\\n", " ") + "\\n")
if state.get("down") and state["down"] in call:
    print('{"message": "Bad Gateway"}')
    sys.exit("gh: Bad Gateway (HTTP 502)")

answer = None
if arguments[0] == "api":
    path = next(argument for argument in arguments[1:] if argument.startswith("repos/"))
    if "/jobs?" in path:
        answer = [{"jobs": state["jobs"]}]
    elif "/artifacts?" in path:
        answer = [{"artifacts": [{"name": name} for name in state["artifacts"]]}]
    elif "/annotations" in path:
        notes = state["annotations"].get(path.split("check-runs/")[1].split("/")[0], [])
        answer = [{"annotation_level": "failure", "message": note} for note in notes]
    elif "/matching-refs/" in path:
        branch = path.split("/matching-refs/heads/")[1]
        answer = [{"ref": f"refs/heads/{branch}", "object": {"sha": state["head"]["sha"]}}] if state.get("head") else []
    elif "/commits/" in path:
        answer = {"commit": {"message": state["head"]["message"], "committer": {"date": state["head"]["date"]}}}
    elif path.endswith(f"/actions/runs/66"):
        answer = {"created_at": "2027-01-01T10:00:00Z"}
    elif "/pulls?" in path:
        answer = state["pulls"]
    elif path.endswith("/files?per_page=100"):
        answer = [{"filename": name} for name in state["files"]]
    elif "/issues/" in path:
        answer = state["issue"]
    elif "/workflows/" in path:
        workflow = path.split("/workflows/")[1].split("/")[0]
        answer = {"total_count": 1 if workflow in state["followed"] else 0}
    elif "/actions/runs?" in path:
        answer = {"workflow_runs": []}
if answer is not None and "--silent" not in arguments:
    if "--jq" in arguments:
        subprocess.run(["jq", "--raw-output", arguments[arguments.index("--jq") + 1]], input=json.dumps(answer), text=True, check=True)
    else:
        print(json.dumps(answer))
"""


def evaluate(expression, context):
    """The part of the expressions of GitHub that these workflows use. `&&` and `||` give one of their sides."""
    text = expression.strip().removeprefix("${{").removesuffix("}}").strip()
    pieces = re.findall(r"'[^']*'|&&|\|\||==|!=|!|\(|\)|,|[A-Za-z_][\w.*-]*(?:\(\))?|\S", text)
    words = {"&&": "and", "||": "or", "!": "not", "true": "True", "false": "False", "!=": "!=", "==": "=="}
    code = []
    for piece in pieces:
        if piece.startswith("'") or piece in ("(", ")", ",", "contains", "format", "startsWith"):
            code.append(piece)
        elif piece in words:
            code.append(words[piece])
        elif piece == "cancelled()":
            code.append("False")
        else:
            code.append(f"value({piece!r})")

    def value(name):
        if ".*." in name:
            first, last = name.split(".*.")
            return [value(f"{first}.{job}.{last}") for job in context.get("needs", {})]
        found = context
        for part in name.split("."):
            found = found.get(part, "") if isinstance(found, dict) else ""
        return found

    return eval(" ".join(code), {"value": value, "format": lambda pattern, *values: pattern.format(*values),
                                 "contains": lambda list_, item: item in list_,
                                 "startsWith": lambda text, start: text.startswith(start)})


def text_of(value):
    """As GitHub writes a value into text."""
    return str(value).lower() if isinstance(value, bool) else str(value)


def resolve(text, context):
    """A value of `with` or `env`: one expression keeps its type, text around it makes it text."""
    if not isinstance(text, str):
        return text
    if re.fullmatch(r"\$\{\{(?:(?!\}\}).)*\}\}", text):
        return evaluate(text, context)
    return re.sub(r"\$\{\{.*?\}\}", lambda found: text_of(evaluate(found[0], context)), text)


def job(number, name, conclusion="success", failed=None, unfinished=None):
    steps = [{"name": "Set up job", "status": "completed", "conclusion": "success"}]
    if failed:
        steps.append({"name": failed, "status": "completed", "conclusion": "failure"})
    if unfinished:
        steps.append({"name": unfinished, "status": "in_progress", "conclusion": None})
    return {"id": number, "name": name, "conclusion": conclusion, "steps": steps,
            "html_url": f"https://github.invalid/job/{number}"}


class Round:
    """What GitHub shows after the jobs of a round, and what the job that pushes says."""

    def __init__(self, result="success", work=("success", None), push=("success", None), notes=(), artifacts=(), head=None, push_notes=()):
        self.result, self.work, self.push = result, work, push
        self.notes, self.artifacts, self.head, self.push_notes = list(notes), list(artifacts), head, list(push_notes)


FETCH_FAILS = Round(result="", work=("failure", FETCH))
EXHAUSTED = Round(result="failure")


class AgentRetryTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.one = load("agent-task-one.yml")
        cls.round = load("agent-task-round.yml")

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "gh").write_text(FAKE_GH)
        (self.root / "gh").chmod(0o755)
        self.state = {"jobs": [], "artifacts": [], "annotations": {}, "head": None, "pulls": [], "files": [],
                      "issue": {"state": "open", "state_reason": None}, "followed": []}
        self.summary = self.root / "summary"
        self.summary.write_text("")

    def calls(self):
        calls = self.root / "calls"
        return calls.read_text() if calls.exists() else ""

    def run_steps(self, workflow, name, context):
        """The steps with `run` of a job that decides or finishes. Returns its outputs by the id of the step."""
        definition = workflow["jobs"][name]
        (self.root / "state").write_text(json.dumps(self.state))
        output = self.root / "output"
        context = context | {"steps": {}}
        for step in definition["steps"]:
            if "run" not in step:
                continue
            output.write_text("")
            self.assertNotIn("${{", step["run"])
            (self.root / "step.sh").write_text(step["run"])
            environment = {key: text_of(resolve(value, context)) for key, value in step.get("env", {}).items()}
            ran = subprocess.run(
                [*SHELLS["bash"], str(self.root / "step.sh")], cwd=SCRIPT_DIRECTORY.parent, capture_output=True, text=True,
                timeout=60, env=dict(
                    os.environ, PATH=f"{self.root}{os.pathsep}{os.environ['PATH']}", FAKE_GH=str(self.root),
                    GITHUB_REPOSITORY="someone/flint", GITHUB_REPOSITORY_OWNER="someone", GITHUB_RUN_ID=RUN, GITHUB_RUN_ATTEMPT="1",
                    GITHUB_SERVER_URL="https://github.invalid", GITHUB_OUTPUT=str(output),
                    GITHUB_STEP_SUMMARY=str(self.summary), RETRY_SECONDS="0", **environment))
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            said = dict(line.split("=", 1) for line in output.read_text().splitlines())
            context["steps"][step.get("id", step["name"])] = {"outputs": said}
        return context

    def test_a_round_gets_the_log_of_a_failed_check_while_the_others_still_run(self):
        (self.root / "gh").write_text("""#!/usr/bin/env bash
case "$*" in
  "run list "*) echo 7 ;;
  "run view 7 "*) echo "70 Tests / editor" ;;
  # As the real one does until every job of the run has ended.
  "run view --job "*) echo "run 7 is still in progress; logs will be available when it is complete" >&2; exit 1 ;;
  "api repos/someone/flint/actions/jobs/70/logs")
    if [ -n "${FAKE_GONE:-}" ]; then echo "HTTP 404" >&2; exit 1; fi
    printf '\\xef\\xbb\\xbf2027-01-01T05:37:28.1Z error: меню 🙂\\n2027-01-01T05:37:29.2Z   at a 5Z b\\n' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
""")
        step = next(step for step in self.round["jobs"]["work"]["steps"] if step.get("name") == "Write down the task")
        log = self.root / "agent-task/checks/Tests - editor.log"
        # The step before this one fetches the scripts of the workflow.
        (self.root / "pipeline/script").mkdir(parents=True)
        shutil.copy2(SCRIPT_DIRECTORY / "agent-ci-logs", self.root / "pipeline/script/agent-ci-logs")
        for gone, expected in (("", "error: меню 🙂\n  at a 5Z b\n"), ("yes", None)):
            with self.subTest(gone=gone):
                log.unlink(missing_ok=True)
                ran = subprocess.run(
                    [*SHELLS["bash"], "-c", step["run"]], capture_output=True, text=True, timeout=60, env=dict(
                        os.environ, PATH=f"{self.root}{os.pathsep}{os.environ['PATH']}", RUNNER_TEMP=str(self.root),
                        GITHUB_REPOSITORY="someone/flint", GITHUB_RUN_ID=RUN, GO_ON="true", ROUND="1", ISSUE="",
                        TASK="Go on", REF="agent/issue-1", HEAD="abc", LABEL="issue-1", FAKE_GONE=gone, RETRY_SECONDS="0"))
                self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
                self.assertEqual(log.read_text() if log.exists() else None, expected)
                self.assertEqual("::warning::" in ran.stdout, expected is None, "the run says what is missing")

    def test_a_refusal_of_the_service_is_said_as_that(self):
        """A reached limit or a wrong key isn't a failure of the model: script/agent-judge stops on this note."""
        step = next(step for step in self.round["jobs"]["work"]["steps"] if step.get("name") == WRITE)
        fake = self.root / "pipeline/script/agent-task"
        fake.parent.mkdir(parents=True)
        left = self.root / "agent-task"
        left.mkdir()
        refused = "::error::The model's service refuses the requests: HTTP 429: ліміт 🙂 is reached"
        cases = (
            ("refused", "service-refused", "HTTP 429: ліміт 🙂 is reached\n", 1, [refused]),
            ("failed", "service-failed", "", 1, [f"::error::{SERVICE}"]),
            ("answered after all", "service-refused", "HTTP 429: earlier\n", 0, []),
            ("the model's own failure", "history.md", "### Review: FAIL\n", 1, []),
        )
        for name, file, text, code, expected in cases:
            with self.subTest(name):
                for old in left.iterdir():
                    old.unlink()
                fake.write_text(f"printf '%s' '{text}' > \"$2/{file}\"\necho PASS > \"$2/verdict\"\necho working\nexit {code}\n")
                ran = subprocess.run(
                    [*SHELLS["bash"], "-c", step["run"]], capture_output=True, text=True, timeout=60,
                    env=dict(os.environ, RUNNER_TEMP=str(self.root)))
                self.assertEqual(ran.returncode, code, ran.stdout + ran.stderr)
                self.assertEqual([line for line in ran.stdout.splitlines() if line.startswith("::")], expected)
                self.assertIn("working", (left / "live.log").read_text())

    def job_outputs(self, workflow, name, context):
        return {key: resolve(value, context) for key, value in workflow["jobs"][name].get("outputs", {}).items()}

    def run_round(self, called, inputs, what):
        """The reusable workflow of a round: the model's part is `what`, the job that decides runs."""
        title = f"Round {inputs['round']}{'b' if inputs['again'] else ''}"
        number = len(self.state["jobs"]) * 10 + 100
        work = job(number, f"issue-12 / {title} / Write the code", *what.work)
        push = job(number + 1, f"issue-12 / {title} / Push it and run the checks", *what.push)
        if inputs["publish_only"]:
            work |= {"conclusion": "skipped", "steps": []}
        self.state["jobs"] += [work, push]
        self.state["annotations"][str(work["id"])] = what.notes
        self.state["annotations"][str(push["id"])] = what.push_notes
        self.state["artifacts"] += what.artifacts
        self.state["head"] = what.head or self.state["head"]
        judge = self.round["jobs"]["judge"]
        self.assertEqual(sorted(judge["needs"]), ["publish", "work"])
        context = {
            "inputs": inputs, "github": GITHUB,
            "needs": {"work": {"result": work["conclusion"]},
                      "publish": {"result": push["conclusion"], "outputs": {"result": what.result}}},
        }
        self.assertTrue(evaluate(judge["if"], context))
        context = self.run_steps(self.round, "judge", context)
        said = self.job_outputs(self.round, "judge", context)
        produced = inputs["round"] + ("b" if inputs["again"] and not inputs["publish_only"] else "")
        published = {"result": what.result, "branch": BRANCH if what.result else "", "commit": "abc", "checks": "77",
                     "artifact": f"agent-task-issue-12-{produced}-1" if what.result else ""}
        context["jobs"] = {"publish": {"outputs": published}, "judge": {"outputs": said}}
        outputs = self.round["true"]["workflow_call"]["outputs"]
        return {key: resolve(value["value"], context) for key, value in outputs.items()}

    def run_task(self, rounds=(), merge=True, ref="main", task="", merge_jobs=()):
        """agent-task-one.yml. `rounds` and `merge_jobs` say in order what GitHub shows for each run of one."""
        rounds, merge_jobs = list(rounds), list(merge_jobs)
        inputs = {"issue": "12", "label": "issue-12", "text": "# Keep the caret 🙂\n\nЖ", "task": task, "ref": ref,
                  "merge": merge, "model": "m", "review_model": "r", "effort": "low", "review_effort": "low",
                  "harness": "claude"}
        results, self.started, self.merged = {}, [], []
        for name, definition in self.one["jobs"].items():
            needs = definition.get("needs", [])
            needs = [needs] if isinstance(needs, str) else needs
            context = {"inputs": inputs, "github": GITHUB, "needs": {need: results[need] for need in needs}}
            condition = str(definition.get("if", "success()"))
            if not re.search(r"cancelled\(\)|always\(\)|failure\(\)", condition):
                succeeded = all(results[need]["result"] == "success" for need in needs)
                condition = "" if condition == "success()" else condition
                runs = succeeded and (not condition or evaluate(condition, context))
            else:
                runs = evaluate(condition, context)
            if not runs:
                results[name] = {"result": "skipped", "outputs": {}}
                continue
            if "uses" in definition:
                sent = {key: resolve(value, context) for key, value in definition["with"].items()}
                declared = self.round["true"]["workflow_call"]["inputs"]
                sent = {key: sent.get(key, False if spec["type"] == "boolean" else "") for key, spec in declared.items()}
                self.started.append((definition["name"], sent))
                what = rounds.pop(0)
                outputs = self.run_round(definition["uses"], sent, what)
                failed = what.work[0] != "success" or what.push[0] != "success"
                results[name] = {"result": "failure" if failed else "success", "outputs": outputs}
            elif name.startswith("merge"):
                self.merged.append(definition["name"])
                conclusion, failed, notes = merge_jobs.pop(0) if merge_jobs else ("success", None, [])
                number = len(self.state["jobs"]) * 10 + 100
                self.state["jobs"].append(job(number, f"issue-12 / {definition['name']}", conclusion, failed))
                self.state["annotations"][str(number)] = notes
                results[name] = {"result": conclusion, "outputs": {}}
            else:
                context = self.run_steps(self.one, name, context)
                results[name] = {"result": "success", "outputs": self.job_outputs(self.one, name, context)}
        self.assertEqual(rounds, [], "a round that was expected didn't start")

    def names(self):
        return [name for name, _ in self.started]

    def stops(self):
        return self.summary.read_text().count("## Stopped")

    def test_a_fetch_that_fails_once_recovers_on_the_same_ref(self):
        for merge in (True, False):
            with self.subTest(merge=merge):
                self.setUp()
                self.run_task([FETCH_FAILS, Round()], merge=merge)
                self.assertEqual(self.names(), ["Round 1", "Round 1b"])
                first, again = (sent for _, sent in self.started)
                for same in ("round", "issue", "text", "task", "ref", "label", "model", "review_model", "effort", "review_effort", "harness",
                             "merge"):
                    self.assertEqual(again[same], first[same], same)
                self.assertEqual((again["ref"], again["go_on"], again["publish_only"]), ("main", False, False))
                self.assertEqual(self.merged, ["Merge"])
                self.assertEqual(self.stops(), 0)

    def test_a_second_failure_stops_with_one_summary(self):
        self.run_task([FETCH_FAILS, FETCH_FAILS])
        self.assertEqual(self.names(), ["Round 1", "Round 1b"])
        self.assertEqual(self.merged, [])
        summary = self.summary.read_text()
        self.assertEqual(self.stops(), 1, summary)
        self.assertIn("second", summary)
        for link in ("actions/runs/66", "/job/100", "/job/120"):
            self.assertIn(link, summary)

    def test_exhausted_rounds_get_no_extra_round(self):
        self.run_task([EXHAUSTED, EXHAUSTED])
        self.assertEqual(self.names(), ["Round 1", "Round 2"])
        self.assertEqual(self.merged, ["Merge"], "which says that there is nothing to merge")
        self.assertEqual(self.stops(), 0)

    def test_a_missing_proof_is_a_result_of_the_task_and_is_not_retried(self):
        nothing_to_merge = ("failure", "Find the round that passed", [])
        for rounds in ([Round(result="unproven")], [EXHAUSTED, Round(result="unproven")]):
            with self.subTest(len(rounds)):
                self.setUp()
                self.run_task(rounds, merge_jobs=[nothing_to_merge])
                self.assertEqual(self.names(), ["Round 1", "Round 2"][: len(rounds)])
                self.assertEqual(self.merged, ["Merge"])

    def test_a_task_has_one_retry_and_not_one_per_round(self):
        self.run_task([FETCH_FAILS, EXHAUSTED, FETCH_FAILS])
        self.assertEqual(self.names(), ["Round 1", "Round 1b", "Round 2"])
        self.assertEqual(self.started[2][1]["before"], "agent-task-issue-12-1b-1")
        self.assertEqual(self.stops(), 1)

    def test_the_second_round_is_retried_with_what_the_first_left(self):
        self.run_task([EXHAUSTED, Round(result="", work=("failure", FETCH)), Round()])
        self.assertEqual(self.names(), ["Round 1", "Round 2", "Round 2b"])
        again = self.started[2][1]
        self.assertEqual((again["round"], again["before"], again["ref"]), ("2", "agent-task-issue-12-1-1", BRANCH))
        self.assertEqual(self.merged, ["Merge"])

    def test_the_blocked_upload_of_another_attempt_does_not_count(self):
        self.run_task([Round(result="failure", artifacts=["blocked-issue-12-1-2"]), Round()])
        self.assertEqual((self.names(), self.stops()), (["Round 1", "Round 2"], 0))

    def test_nothing_else_is_retried(self):
        pushed = dict(result="failure")
        cases = [
            ("cancelled, such as by its time limit", [Round(work=("cancelled", None), notes=[LOST], **pushed)]),
            ("stopped by the task itself", [Round(result="")]),
            ("blocked upload", [Round(result="", work=("failure", SCAN), push=("failure", "Push"), notes=[SERVICE],
                                      artifacts=["blocked-issue-12-1-1"])]),
            ("blocked, without the artifact that says so", [Round(result="", work=("failure", SCAN), notes=[LOST])]),
            ("no text for the issue", [Round(result="", work=("failure", "Write down the task"))]),
            ("a runner that died without saying so", [Round(result="", work=("failure", None))]),
            ("an upload that somebody else's push refused", [Round(result="", push=("failure", "Push"))]),
        ]
        for name, rounds in cases:
            with self.subTest(name):
                self.setUp()
                self.run_task(rounds)
                self.assertEqual(self.names(), ["Round 1"])

    def test_red_checks_and_a_failed_session_go_on_as_before(self):
        for what in (EXHAUSTED, Round(result="failure", work=("failure", WRITE))):
            with self.subTest(what.work):
                self.setUp()
                self.run_task([what, Round()])
                self.assertEqual(self.names(), ["Round 1", "Round 2"])

    def test_a_service_that_failed_after_its_own_retries_is_retried(self):
        self.run_task([Round(result="", work=("failure", WRITE), notes=[SERVICE]), Round()])
        self.assertEqual(self.names(), ["Round 1", "Round 1b"])

    def test_a_lost_runner_keeps_what_was_pushed(self):
        head = {"sha": "abc", "message": "A fix\n\nAgent-Task: issue-12-1-1-2", "date": "2027-01-01T11:00:00Z"}
        for name, expected in (("pushed by this run", (BRANCH, True)), ("nothing pushed", ("main", False))):
            with self.subTest(name):
                self.setUp()
                lost = Round(result="failure", work=("failure", None), notes=[LOST],
                             head=head if expected[1] else None)
                self.run_task([lost, Round()])
                self.assertEqual(self.names(), ["Round 1", "Round 1b"])
                again = self.started[1][1]
                self.assertEqual((again["ref"], again["go_on"]), expected)

    def test_a_runner_that_never_ended_its_step_is_lost(self):
        # Seen on GitHub: a job whose runner was killed ends only at its time limit, as cancelled.
        self.run_task([Round(result="failure", work=("cancelled", None, WRITE)), Round()])
        self.assertEqual(self.names(), ["Round 1", "Round 1b"])

    def test_a_branch_of_somebody_else_is_not_taken_for_work_of_the_round(self):
        head = {"sha": "abc", "message": "By hand", "date": "2027-01-01T11:00:00Z"}
        self.run_task([Round(result="", work=("failure", FETCH), head=head), Round()], ref="agent/x", task="Add it.")
        again = self.started[1][1]
        self.assertEqual((again["ref"], again["go_on"], again["task"]), ("agent/x", False, "Add it."))

    def test_work_that_is_done_is_only_pushed_again(self):
        lost = Round(result="", push=("failure", "Check out repository"))
        self.run_task([lost, Round()])
        self.assertEqual(self.names(), ["Round 1", "Round 1b"])
        again = self.started[1][1]
        self.assertEqual((again["publish_only"], again["ref"]), (True, "main"))
        self.assertEqual(self.merged, ["Merge"])

    def test_lookups_that_github_never_answered_repeat_only_the_push(self):
        step = "Push what the session writes and run the checks"
        gone = ("GitHub or the remote didn't answer, also when asked again. Three requests in a row for how the checks ended: "
                "gh: Bad Gateway (HTTP 502)")
        self.run_task([Round(result="", push=("failure", step), push_notes=[gone]), Round()])
        self.assertEqual([(name, sent["publish_only"]) for name, sent in self.started], [("Round 1", False), ("Round 1b", True)])
        refused = "GitHub refuses to say how the checks ended: gh: Not Found (HTTP 404)"
        for what in ({"push": ("failure", step), "push_notes": [refused]}, {"push": ("cancelled", step)}):
            with self.subTest(what):
                self.setUp()
                self.run_task([Round(result="", **what)])
                self.assertEqual((self.names(), self.stops()), (["Round 1"], 1))

    def test_a_refusal_that_would_happen_again_stops_the_task_with_its_own_words(self):
        push = "Push what the session writes and run the checks"
        remote = ("The remote refuses the push: ! [remote rejected] (refusing to allow a GitHub App to create or update "
                  "workflow `.github/workflows/checks.yml` without `workflows` permission) 🙂")
        model = "The model's service refuses the requests: HTTP 429: weekly usage limit reached 🙂"
        cases = [(remote, Round(result="", push=("failure", push), push_notes=[remote])),
                 (model, Round(result="", work=("failure", WRITE), notes=[model])),
                 # Something was pushed already: a second round would be refused as well.
                 (model, Round(result="failure", work=("failure", WRITE), notes=[model]))]
        for reason, what in cases:
            with self.subTest(reason=reason, result=what.result):
                self.setUp()
                self.run_task([what])
                self.assertEqual((self.names(), self.merged, self.stops()), (["Round 1"], [], 1))
                self.assertIn(reason, self.summary.read_text())

    def test_a_change_for_a_person_goes_to_no_other_writer(self):
        policy = "Human review required: https://github.com/o/r/pull/5 touches files that check or build the code."
        self.run_task([Round()], merge_jobs=[("failure", "Merge the change", [policy])])
        self.assertEqual((self.names(), self.merged, self.stops()), (["Round 1"], ["Merge"], 0))

    def test_a_merge_that_lost_its_runner_is_made_once_more(self):
        self.run_task([Round()], merge_jobs=[("failure", None, [LOST])])
        self.assertEqual(self.merged, ["Merge", "Merge again"])
        self.setUp()
        self.run_task([Round()], merge_jobs=[("failure", "Merge the change", [])])
        self.assertEqual(self.merged, ["Merge"], "a refusal to merge stays one")
        self.setUp()
        self.run_task([FETCH_FAILS, Round()], merge_jobs=[("failure", None, [LOST])])
        self.assertEqual(self.merged, ["Merge"], "the task had its retry")
        self.assertEqual(self.stops(), 1)
        one = self.one["jobs"]
        self.assertEqual(one["merge_again"]["steps"], one["merge"]["steps"])

    def merged_already(self, **changes):
        self.state |= {
            "pulls": [{"number": 5, "merged_at": "2027-01-01T11:00:00Z", "head": {"sha": "abc"},
                       "body": f"Closes #12\n\nby \"Agent task\": https://github.invalid/someone/flint/actions/runs/{RUN}\n"}],
            "files": ["crates/editor/src/editor.rs"],
        } | changes

    def writes(self):
        return [line for line in self.calls().splitlines()
                if re.search(r"issue close|workflow run|pr merge|pr create| -X | -f | -F ", line)]

    def test_a_merged_task_with_nothing_missing_starts_nothing(self):
        self.merged_already(issue={"state": "closed", "state_reason": "completed"}, followed=["warm-cache.yml", "performance.yml"])
        self.run_task([])
        self.assertEqual((self.names(), self.merged, self.writes()), ([], [], []), self.calls())

    def test_a_merged_task_is_only_finished(self):
        self.merged_already(followed=["warm-cache.yml"])
        self.run_task([])
        self.assertEqual((self.names(), self.merged), ([], []))
        self.assertEqual(self.writes(), ["issue close 12 --reason completed", "workflow run performance.yml --ref main"])

    def test_an_issue_that_somebody_reopened_stays_open(self):
        self.merged_already(issue={"state": "open", "state_reason": "reopened"}, followed=["warm-cache.yml", "performance.yml"])
        self.run_task([])
        self.assertEqual(self.writes(), [])

    def test_a_pull_request_of_an_older_run_is_not_this_task(self):
        self.merged_already()
        self.state["pulls"][0]["body"] = f"actions/runs/{RUN}0"
        self.run_task([Round()], ref="agent/x")
        self.assertEqual(self.names(), ["Round 1"])

    def test_no_job_starts_when_github_cannot_say_whether_it_is_merged(self):
        self.state["down"] = "/pulls?"
        with self.assertRaisesRegex(AssertionError, "502|answer"):
            self.run_task([])
        self.assertEqual(self.started, [])

    def test_every_job_that_writes_is_only_for_the_owner(self):
        owner = "github.triggering_actor == github.repository_owner"
        for name, definition in (self.one["jobs"] | {f"round {key}": value for key, value in self.round["jobs"].items()}).items():
            if "uses" not in definition:
                self.assertIn(owner, definition.get("if", ""), name)
                outsider = {"inputs": {}, "github": GITHUB | {"triggering_actor": "github-actions[bot]"},
                            "needs": {need: {"result": "failure", "outputs": {"state": "retry"}} for need in ("look", "merge", "judge_merge")}}
                self.assertFalse(evaluate(definition["if"], outsider), name)

    def test_a_round_that_fails_before_the_model_uploads_no_block(self):
        """Nothing of the model exists then, and the search for its key can't run: that is no block."""
        steps = {step.get("name"): step for step in self.round["jobs"]["work"]["steps"]}
        early = {"steps": {"pipeline": {"outcome": "skipped"}, "scan": {"outcome": "skipped"}}}
        for name in (SCAN, "Upload the patch", "Say that the upload was blocked"):
            self.assertFalse(evaluate(steps[name]["if"], early), name)
        self.assertEqual(steps["Fetch the scripts and the instructions of the worker"].get("id"), "pipeline")
        late = {"steps": {"pipeline": {"outcome": "success"}, "scan": {"outcome": "failure"}}}
        self.assertTrue(evaluate(steps[SCAN]["if"], late))
        self.assertTrue(evaluate(steps["Say that the upload was blocked"]["if"], late))


GITHUB = {"triggering_actor": "someone", "repository_owner": "someone", "run_id": RUN, "token": "token", "run_attempt": "1"}


if __name__ == "__main__":
    unittest.main()
