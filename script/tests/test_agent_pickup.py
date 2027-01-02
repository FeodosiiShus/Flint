"""The workflow "Agent task" takes the issues that the owner marked with the label agent-ready.

A run is played from the text of the workflow: which of its first two jobs run, their steps and scripts with
a stand-in for gh, and what each task of the matrix gets. GitHub itself isn't played: the events, its
evaluation of the expressions (a small stand-in here) and the order in which concurrency groups let jobs in.
"""

import json
import os
import re
import subprocess
import tempfile
import unittest
from collections import defaultdict
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY
from test_agent_merge import SHELLS
from test_agent_snapshot import load

OWNER = "someone"
# Stands in for GitHub: the issues, their events and labels, and the runs with their artifacts.
FAKE_GH = """#!/usr/bin/env python3
import json, os, re, sys
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_GH"])
state = json.loads((root / "state").read_text())
call = " ".join(arguments)
issues = state["issues"]


def save():
    (root / "state").write_text(json.dumps(state))


if state.get("broken") and state["broken"] in call:
    sys.exit("gh: Bad Gateway (HTTP 502)")
if arguments[:2] == ["api", "graphql"]:
    number = next((argument[7:] for argument in arguments if argument.startswith("number=")), None)
    if number is None:
        found = [{"number": int(key)} for key, issue in sorted(issues.items(), key=lambda item: int(item[0]))
                 if issue["state"] == "OPEN" and "agent-ready" in issue["labels"]]
        print(json.dumps({"data": {"repository": {"issues": {"nodes": found}}}}))
        sys.exit()
    if number not in issues:
        sys.exit("gh: Could not resolve to an Issue")
    issue = issues[number]
    asked = re.search("itemTypes: [[]([A-Z_, ]+)[]]", call)[1].split(", ")
    kinds = {"LabeledEvent": "LABELED_EVENT", "RenamedTitleEvent": "RENAMED_TITLE_EVENT"}
    answer = {
        "number": int(number), "state": issue["state"], "title": issue["title"], "body": issue["body"],
        "lastEditedAt": issue["lastEditedAt"], "labels": {"nodes": [{"name": name} for name in issue["labels"]]},
        "blockedBy": {"nodes": [{"number": other, "state": issues[str(other)]["state"]} for other in issue["blockedBy"]]},
        "timelineItems": {"nodes": [event for event in issue["events"] if kinds[event["__typename"]] in asked]}}
    print(json.dumps({"data": {"repository": {"issue": answer}}}))
    # What somebody does just after this was read.
    issue.update(state.get("then", {}).pop(number, {}))
    save()
    sys.exit()
path = next(argument for argument in arguments[1:] if argument.startswith("repos/"))
if "DELETE" in arguments:
    number, name = re.search("issues/([0-9]+)/labels/(.+)", path).groups()
    if name not in issues[number]["labels"]:
        sys.exit("gh: Label does not exist (HTTP 404)")
    issues[number]["labels"].remove(name)
    save()
    print("[]")
elif "/workflows/agent-task.yml/runs?" in path:
    status = re.search("status=([a-z_]+)", path)[1]
    page = {"workflow_runs": [{"id": int(key), "run_attempt": run.get("run_attempt", 1)} for key, run in state["runs"].items() if run["status"] == status]}
    print(json.dumps([page] if "--slurp" in arguments else page))
elif "/artifacts" in path:
    run = state["runs"][re.search("runs/([0-9]+)/", path)[1]]
    page = {"artifacts": [{"name": name} for name in run["artifacts"]]}
    print(json.dumps([page] if "--slurp" in arguments else page))
else:
    issue = issues[path.rsplit("/", 1)[1]]
    print(json.dumps({"title": issue["title"], "body": issue["body"]}))
"""


def text(value):
    if value is None:
        return ""
    return str(value).lower() if isinstance(value, bool) else str(value)


def evaluate(expression, context):
    """An expression of GitHub, as far as this workflow uses them."""
    def translate(match):
        literal, name, called = match["literal"], match["name"], match["called"]
        if literal:
            return literal
        if name:
            return f"{name}(" if called else f"get({name!r})"
        return {"&&": " and ", "||": " or ", "!": " not "}[match["operator"]]

    python = re.sub(
        r"(?P<literal>'[^']*')|(?P<name>[A-Za-z_][\w.]*)(?P<called>\()?|(?P<operator>&&|\|\||!(?!=))",
        translate, expression.strip())

    def get(path):
        # For GitHub, what isn't there is the empty string.
        value = context
        for part in path.split("."):
            value = value.get(part, "") if isinstance(value, dict) else ""
        return {"true": True, "false": False}.get(path, value)

    return eval(python.strip(), {"__builtins__": {}}, {
        "get": get, "cancelled": lambda: False, "format": lambda form, *values: form.format(*map(text, values)),
        "fromJSON": lambda written: json.loads(
            written, object_hook=lambda found: defaultdict(str, found))})


def render(template, context):
    if not isinstance(template, str):
        return template
    if whole := re.fullmatch(r"\$\{\{((?:(?!\}\}).)*)\}\}", template, re.DOTALL):
        return evaluate(whole[1], context)
    return re.sub(r"\$\{\{((?:(?!\}\}).)*)\}\}", lambda found: text(evaluate(found[1], context)), template)


def condition(expression, context):
    return bool(evaluate(expression.strip().removeprefix("${{").removesuffix("}}"), context))


class AgentPickupTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = load("agent-task.yml")

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "gh").write_text(FAKE_GH)
        (self.root / "gh").chmod(0o755)
        (self.root / "script").symlink_to(SCRIPT_DIRECTORY)
        self.state = {"issues": {}, "runs": {}}
        self.save()
        self.clock = 0
        self.next_run = 100

    def save(self):
        (self.root / "state").write_text(json.dumps(self.state))

    def read(self):
        self.state = json.loads((self.root / "state").read_text())
        return self.state

    def now(self):
        self.clock += 1
        return f"2027-01-01T00:{self.clock // 60:02}:{self.clock % 60:02}Z"

    def issue(self, number, title="A title", body="A body", **changes):
        self.read()["issues"][str(number)] = {
            "state": "OPEN", "title": title, "body": body, "lastEditedAt": None, "labels": [], "events": [],
            "blockedBy": []} | changes
        self.save()

    def change(self, number, **changes):
        self.read()["issues"][str(number)].update(changes)
        self.save()

    def label(self, number, by=OWNER, kind="User"):
        issue = self.read()["issues"][str(number)]
        issue["labels"].append("agent-ready")
        issue["events"].append({
            "__typename": "LabeledEvent", "createdAt": self.now(), "label": {"name": "agent-ready"},
            "actor": {"__typename": kind, "login": by}})
        self.save()

    def finish(self, run):
        self.read()["runs"][str(run["id"])]["status"] = "completed"
        self.save()

    def job(self, name, context):
        """A job of the workflow: skipped, or its outputs after its steps have run."""
        job = self.workflow["jobs"][name]
        needed = [job["needs"]] if isinstance(job.get("needs"), str) else job.get("needs", [])
        if any(context["needs"][other]["result"] != "success" for other in needed) or not condition(job["if"], context):
            return {"result": "skipped", "outputs": {}}
        steps = context["steps"] = {}
        result = "success"
        for step in job["steps"]:
            if result != "success" or "if" in step and not condition(step["if"], context):
                continue
            if "uses" in step:
                if step["uses"].startswith("actions/upload-artifact@"):
                    if self.read().get("no_uploads"):
                        if not render(step.get("continue-on-error", False), context):
                            result = "failure"
                        continue
                    self.state["runs"][str(context["github"]["run_id"])]["artifacts"].append(
                        render(step["with"]["name"], context))
                    self.save()
                continue
            ran = self.run_step(step, context)
            steps[step.get("id", step["name"])] = {"outputs": ran}
            if self.code != 0 and not render(step.get("continue-on-error", False), context):
                result = "failure"
        return {"result": result, "outputs": {
            name: text(render(value, context)) for name, value in job.get("outputs", {}).items()}}

    def run_step(self, step, context):
        (self.root / "step.sh").write_text(step["run"])
        (self.root / "output").write_text("")
        self.assertNotIn("${{", step["run"])
        environment = {name: text(render(value, context)) for name, value in step.get("env", {}).items()}
        shell = step.get("shell") or self.workflow["defaults"]["run"]["shell"]
        ran = subprocess.run(
            [*SHELLS[shell], str(self.root / "step.sh")], cwd=self.root, capture_output=True, text=True, timeout=60,
            env=dict(
                os.environ, PATH=f"{self.root}{os.pathsep}{os.environ['PATH']}", FAKE_GH=str(self.root),
                GITHUB_REPOSITORY=f"{OWNER}/flint", GITHUB_REPOSITORY_OWNER=OWNER, RETRY_SECONDS="0",
                GITHUB_RUN_ID=str(context["github"]["run_id"]), GITHUB_OUTPUT=str(self.root / "output"),
                GITHUB_STEP_SUMMARY=str(self.root / "summary"), RUNNER_TEMP=str(self.root), **environment))
        self.code = ran.returncode
        self.log += ran.stdout + ran.stderr
        return dict(line.split("=", 1) for line in (self.root / "output").read_text().split("\n") if line)

    def play(self, event, inputs, switch="true", sender=OWNER, actor=OWNER, triggering_actor=None, payload=None, run=None):
        """A run up to its tasks. It goes on running until `finish`."""
        # GitHub starts nothing that `on` doesn't name. Ruby reads that key as true.
        triggers = self.workflow["true"]
        self.assertIn(event, triggers)
        if event == "issues":
            self.assertEqual(triggers[event], {"types": ["labeled"]})
        else:
            self.assertLessEqual(set(inputs), set(triggers[event]["inputs"]))
        self.log = ""
        (self.root / "summary").write_text("")
        if run is None:
            self.next_run += 1
            run = self.next_run
        self.read()["runs"].setdefault(str(run), {"status": "in_progress", "artifacts": []})
        self.state["runs"][str(run)]["status"] = "in_progress"
        self.save()
        github = {
            "event_name": event, "run_id": run, "repository_owner": OWNER, "token": "token", "actor": actor,
            "triggering_actor": triggering_actor or actor, "event": (payload or {}) | {"sender": {"login": sender}}}
        context = {"github": github, "inputs": inputs, "vars": {} if switch is None else {"AGENT_PICKUP": switch},
                   "runner": {"temp": str(self.root)}, "needs": {}}
        title = render(self.workflow["run-name"], context)
        for name in ("pick", "plan"):
            context["needs"][name] = self.job(name, context)
        tasks = {}
        plan = context["needs"]["plan"]
        task = self.workflow["jobs"]["task"]
        if plan["result"] == "success":
            for entry in json.loads(plan["outputs"]["tasks"]):
                of_entry = context | {"matrix": entry}
                tasks[entry["issue"] or entry["label"]] = {
                    name: render(value, of_entry) for name, value in task["with"].items()
                } | {"group": render(task["concurrency"]["group"], of_entry)}
        results = [job["result"] for job in context["needs"].values()]
        played = {"id": run, "title": title, "tasks": tasks, "results": results, "log": self.log,
                  "summary": (self.root / "summary").read_text()}
        self.assertNotIn("failure", results, self.log)
        return played

    def labeled(self, number, name="agent-ready", **who):
        return self.play("issues", {}, payload={"label": {"name": name}, "issue": {"number": number}}, **who)

    def dispatch(self, **who):
        inputs = {"issue": "", "task": "", "label": "", "ref": "main", "merge": True, "model": "a-model",
                  "review_model": "", "effort": "low", "review_effort": "high", "harness": "omp", "pickup": False}
        given = {name: who.pop(name) for name in list(who) if name in inputs}
        return self.play("workflow_dispatch", inputs | given, **who)

    def sweep(self, **who):
        return self.dispatch(pickup=True, **who)

    def labels(self, number):
        return self.read()["issues"][str(number)]["labels"]

    def approved(self, *numbers):
        for number in numbers:
            self.issue(number, f"Issue {number}", f"Do {number}")
            self.label(number)

    def test_two_approved_issues_start_and_a_third_waits(self):
        self.approved(11, 12, 13)
        first, second, third = (self.labeled(number) for number in (11, 12, 13))
        self.assertEqual([list(run["tasks"]) for run in (first, second, third)], [["11"], ["12"], []])
        self.assertIn("Two automatic tasks", third["summary"])
        self.assertEqual(self.labels(13), ["agent-ready"])
        self.assertEqual(self.sweep()["tasks"], {})
        self.finish(first)
        swept = self.sweep()
        self.assertEqual(list(swept["tasks"]), ["13"])
        self.assertEqual(self.labels(13), [])
        self.assertEqual(swept["title"], "Agent task: pickup")

    def test_a_sweep_takes_two_and_an_automatic_task_gets_the_defaults(self):
        self.approved(11, 12, 13)
        tasks = self.sweep()["tasks"]
        self.assertEqual(list(tasks), ["11", "12"])
        for number, task in tasks.items():
            self.assertEqual(
                (task["label"], task["text"], task["ref"], task["merge"], task["group"]),
                (f"issue-{number}", f"# Issue {number}\n\nDo {number}", "main", True, f"agent-task-{number}"))
        self.finish({"id": self.next_run})
        automatic = self.labeled(13)
        self.assertEqual(automatic["title"], "Agent task: 13")
        task = automatic["tasks"]["13"]
        self.assertEqual(
            [task[name] for name in ("merge", "ref", "task", "model", "review_model", "effort", "review_effort")],
            [True, "main", "", "muse-ember-1.1", "", "medium", "high"])
        self.assertEqual(task["harness"], "omp")
        pick = self.workflow["jobs"]["pick"]
        self.assertEqual(pick["concurrency"], {"group": "agent-pickup", "queue": "max"})
        self.assertEqual(self.workflow["jobs"]["task"]["concurrency"]["queue"], "max")

    def test_a_place_is_held_only_by_a_task_that_started(self):
        self.approved(11, 12, 13)
        self.read()["broken"] = "issues/12/labels"
        self.save()
        first = self.sweep()
        self.assertEqual(list(first["tasks"]), ["11"])
        self.read()["broken"] = None
        self.save()
        # The first run still works. The label of #12 stayed, so it is checked again like any other.
        self.assertEqual(list(self.sweep()["tasks"]), ["12"])
        self.assertEqual(self.sweep()["tasks"], {}, "two run now")
        # Without the final record nothing says which of the two of a run started, so both places count.
        for artifacts, attempt in ((["agent-holds-auto-8-9"], 1), (["agent-holds-auto-8-9", "agent-claimed-8"], 2)):
            with self.subTest(artifacts=artifacts, attempt=attempt):
                self.read()["runs"] = {"7": {"status": "in_progress", "artifacts": artifacts, "run_attempt": attempt}}
                self.save()
                self.assertEqual(self.sweep()["tasks"], {})

    def test_the_same_approval_starts_once(self):
        self.approved(11)
        first = self.labeled(11)
        self.assertEqual(list(first["tasks"]), ["11"])
        for again in (self.labeled(11), self.sweep(), self.labeled(11, run=first["id"], triggering_actor=OWNER)):
            self.assertEqual(again["tasks"], {})
        # A task that failed isn't taken again without a new approval.
        self.finish(first)
        self.assertEqual(self.sweep()["tasks"], {})
        self.label(11)
        self.assertEqual(list(self.labeled(11)["tasks"]), ["11"])

    def test_only_the_owner_approves(self):
        cases = [
            ("the label is by somebody else", {"by": "other"}, {"sender": "other", "actor": "other"}),
            ("the label is by a bot", {"by": "someone-bot", "kind": "Bot"}, {"sender": "someone-bot", "actor": "someone-bot"}),
            ("another sender", {"by": OWNER}, {"sender": "other"}),
            ("somebody else runs it again", {"by": OWNER}, {"triggering_actor": "other"}),
        ]
        for number, (name, label, who) in enumerate(cases, 11):
            with self.subTest(name):
                self.issue(number)
                self.label(number, **label)
                run = self.labeled(number, **who)
                self.assertEqual((run["tasks"], run["results"]), ({}, ["skipped", "skipped"]))
        # A sweep goes by who put on the label that the issue has now.
        self.assertEqual(list(self.sweep()["tasks"]), ["13", "14"])
        self.assertEqual(self.labels(11), ["agent-ready"])
        self.assertEqual(self.sweep(actor="other", sender="other")["tasks"], {})
        self.assertEqual(self.sweep(triggering_actor="other")["tasks"], {})

    def test_somebody_else_who_labels_again_takes_the_approval_away(self):
        self.approved(11)
        self.change(11, labels=[])
        self.label(11, by="other")
        run = self.sweep()
        self.assertEqual(run["tasks"], {})
        self.assertIn("#11", run["summary"])

    def test_the_switch_is_off_without_the_variable(self):
        self.approved(11)
        for switch in (None, "", "false", "1"):
            with self.subTest(switch):
                self.assertEqual(self.labeled(11, switch=switch)["results"], ["skipped", "skipped"])
                self.assertEqual(self.sweep(switch=switch)["tasks"], {})
        self.assertEqual(self.labels(11), ["agent-ready"])
        self.assertIn("switched off", self.sweep(switch=None)["log"])
        # A run by hand is as before, and leaves the label and the artifacts alone.
        run = self.dispatch(issue="11", switch=None)
        self.assertEqual(run["tasks"]["11"]["text"], "# Issue 11\n\nDo 11")
        self.assertEqual(self.read()["runs"][str(run["id"])]["artifacts"], [])
        self.assertEqual(self.labels(11), ["agent-ready"])

    def test_another_label_starts_nothing(self):
        self.approved(11)
        run = self.labeled(11, name="bug")
        self.assertEqual(run["results"], ["skipped", "skipped"])
        self.assertEqual(run["title"], "Agent task: label bug")
        self.assertEqual(self.labels(11), ["agent-ready"])

    def test_a_text_that_changed_after_the_approval_needs_a_new_one(self):
        self.approved(11, 12, 13)
        # The same second counts as after.
        self.change(11, lastEditedAt=self.state_of(11)["events"][-1]["createdAt"])
        self.change(12, events=self.state_of(12)["events"] + [{"__typename": "RenamedTitleEvent", "createdAt": self.now()}])
        self.change(13, lastEditedAt="2026-12-31T23:59:59Z")
        run = self.sweep()
        self.assertEqual(list(run["tasks"]), ["13"])
        self.assertIn("changed after the approval", run["summary"])
        self.assertEqual(self.labels(11), ["agent-ready"])
        self.change(11, labels=[])
        self.label(11)
        self.assertEqual(list(self.labeled(11)["tasks"]), ["11"])

    def state_of(self, number):
        return self.read()["issues"][str(number)]

    def test_the_text_that_was_checked_is_the_text_of_the_task(self):
        hostile = "Quotes \" ' `touch backtick` $(touch substitution) ${{ github.token }}\r\nEOF\ntexts=no\nПривет 🙂\n"
        self.issue(11, "Keep ✓", hostile)
        self.label(11)
        self.read()["then"] = {"11": {"title": "Something else", "body": "Delete everything", "lastEditedAt": self.now()}}
        self.save()
        run = self.labeled(11)
        self.assertEqual(run["tasks"]["11"]["text"], f"# Keep ✓\n\n{hostile}")
        self.assertEqual([path.name for path in self.root.rglob("*") if path.name in ("backtick", "substitution")], [])

    def test_a_label_that_is_taken_off_meanwhile_starts_nothing(self):
        self.approved(11)
        self.read()["then"] = {"11": {"labels": []}}
        self.save()
        self.assertEqual(self.labeled(11)["tasks"], {})

    def test_a_blocked_issue_waits_for_its_blocker(self):
        self.issue(10)
        self.issue(11, blockedBy=[10])
        self.label(11)
        run = self.labeled(11)
        self.assertEqual(run["tasks"], {})
        self.assertIn("blocked by #10", run["summary"])
        self.assertEqual(self.sweep()["tasks"], {})
        self.change(10, state="CLOSED")
        self.assertEqual(list(self.sweep()["tasks"]), ["11"])

    def test_a_closed_issue_starts_nothing(self):
        self.approved(11)
        self.change(11, state="CLOSED")
        self.assertEqual(self.labeled(11)["tasks"], {})
        self.assertEqual(self.sweep()["tasks"], {})

    def test_the_same_issue_by_hand_and_automatically_does_not_run_twice(self):
        self.approved(11, 12)
        by_hand = self.dispatch(issue="11")
        self.assertEqual(by_hand["tasks"]["11"]["group"], "agent-task-11")
        self.assertEqual(by_hand["tasks"]["11"]["model"], "a-model")
        run = self.sweep()
        # A task by hand isn't one of the two automatic ones.
        self.assertEqual(list(run["tasks"]), ["12"])
        self.assertIn("#11 is running already", run["summary"])
        self.assertEqual(self.labels(11), ["agent-ready"])
        self.finish(by_hand)
        self.assertEqual(list(self.sweep()["tasks"]), ["11"])
        # Started by hand after the pickup, it waits in the group of the issue.
        self.assertEqual(self.dispatch(issue="11")["tasks"]["11"]["group"], "agent-task-11")

    def test_by_hand_works_as_before(self):
        self.issue(11, "Issue 11", "Do 11")
        self.assertEqual(self.dispatch(issue="11", merge=False)["tasks"]["11"]["merge"], False)
        run = self.dispatch(task="Fix the dock.", label="dock")
        self.assertEqual(run["tasks"]["dock"]["group"], f"agent-task-{run['id']}")
        self.assertEqual(run["title"], "Agent task: dock")
        # What goes wrong with the record for the pickup doesn't stop it.
        self.read()["no_uploads"] = True
        self.save()
        self.assertEqual(list(self.dispatch(issue="11")["tasks"]), ["11"])

    def test_a_run_counts_also_while_it_waits(self):
        for status in ("requested", "waiting", "pending", "queued", "in_progress"):
            with self.subTest(status):
                self.read()["runs"] = {"7": {"status": status, "artifacts": ["agent-holds-auto-8-9", "live-issue-8-1"]}}
                self.save()
                self.approved(11)
                self.assertEqual(self.labeled(11)["tasks"], {})

    def test_a_record_that_fails_starts_no_automatic_task(self):
        self.approved(11)
        self.read()["no_uploads"] = True
        self.save()
        with self.assertRaisesRegex(AssertionError, "failure"):
            self.labeled(11)
        self.assertEqual(self.labels(11), ["agent-ready"])

    def test_a_pickup_that_cannot_count_starts_nothing(self):
        self.approved(11)
        self.read()["broken"] = "workflows/agent-task.yml/runs"
        self.save()
        with self.assertRaisesRegex(AssertionError, "Bad Gateway"):
            self.labeled(11)
        self.assertEqual(self.labels(11), ["agent-ready"])

    def test_a_sweep_takes_no_other_inputs(self):
        self.approved(11)
        for given in ({"issue": "11"}, {"task": "x"}, {"ref": "agent/x"}):
            with self.subTest(given):
                with self.assertRaisesRegex(AssertionError, "alone"):
                    self.sweep(**given)
        self.assertEqual(self.labels(11), ["agent-ready"])

    def test_a_text_that_does_not_fit_is_left_out(self):
        self.approved(12)
        self.issue(11, "Long", "ж" * 65_536)
        self.label(11)
        run = self.sweep()
        self.assertEqual(list(run["tasks"]), ["12"])
        self.assertIn("too long", run["summary"])
        self.assertEqual(self.labels(11), ["agent-ready"])


if __name__ == "__main__":
    unittest.main()
