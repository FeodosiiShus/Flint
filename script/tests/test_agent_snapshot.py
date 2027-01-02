"""Title and body of an issue are read once for a run of "Agent task", and every round works with that text.

The steps of the workflows run from the text of their files, as GitHub would run them, with a stand-in for gh.
The expressions of GitHub between the jobs aren't evaluated: each one that hands the text on has to be exactly
what this expects, and gets the value that GitHub would give it.
"""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY
from test_agent_merge import SHELLS

WORKFLOWS = SCRIPT_DIRECTORY.parent / ".github" / "workflows"

# Stands in for GitHub: an issue is what its file says at the moment of the call.
FAKE_GH = """#!/usr/bin/env python3
import json, os, subprocess, sys
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_GH"])
with open(root / "calls", "a") as calls:
    calls.write(" ".join(arguments).replace("\\n", " ") + "\\n")

if arguments[0] == "api":
    path = next(argument for argument in arguments[1:] if argument.startswith("repos/"))
    issue = root / "issues" / path.rsplit("/", 1)[1]
    if "/issues/" not in path or not issue.exists():
        sys.exit("gh: Not Found (HTTP 404)")
    answer = issue.read_text()
    if answer and "--jq" in arguments:
        subprocess.run(["jq", "--raw-output", arguments[arguments.index("--jq") + 1]], input=answer, text=True, check=True)
    else:
        print(answer, end="")
"""

# Everything that could end a string, a line of $GITHUB_OUTPUT or a command of a shell.
HOSTILE = (
    "Quotes \" ' and \\ and `touch backtick` and $(touch substitution) and ${{ github.token }}\r\n"
    "EOF\r\nghadelimiter_1\ntasks=[]\ntexts<<EOF\n::error::no\n%0A Привет 🙂\n"
)


def load(name):
    # Ruby reads the YAML: a Mac and GitHub's Ubuntu image have it, a parser for Python only the latter might.
    parsed = subprocess.run(
        ["ruby", "-ryaml", "-rjson", "-e", "puts JSON.generate(YAML.load_file(ARGV[0]))", str(WORKFLOWS / name)],
        capture_output=True, text=True, check=True)
    return json.loads(parsed.stdout)


class AgentSnapshotTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.task = load("agent-task.yml")
        cls.one = load("agent-task-one.yml")
        cls.round = load("agent-task-round.yml")

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "issues").mkdir()
        (self.root / "gh").write_text(FAKE_GH)
        (self.root / "gh").chmod(0o755)

    def issue(self, number, title, body):
        (self.root / "issues" / str(number)).write_text(json.dumps({"title": title, "body": body}))

    def run_step(self, workflow, job, named, values, **environment):
        """Runs a step. `values` says what GitHub puts in place of each expression of its `env`."""
        job = workflow["jobs"][job]
        step = next(step for step in job["steps"] if step.get("name") == named)
        defaults = [part.get("defaults", {}).get("run", {}).get("shell") for part in (job, workflow)]
        shell = next((shell for shell in (step.get("shell"), *defaults) if shell), None)
        self.assertNotIn("${{", step["run"])
        (self.root / "step.sh").write_text(step["run"])
        (self.root / "output").write_text("")
        environment |= {name: values[expression] for name, expression in step.get("env", {}).items()}
        ran = subprocess.run(
            [*SHELLS[shell], str(self.root / "step.sh")], cwd=self.root, capture_output=True, text=True, timeout=60,
            env=dict(
                os.environ, PATH=f"{self.root}{os.pathsep}{os.environ['PATH']}", FAKE_GH=str(self.root),
                GITHUB_REPOSITORY="someone/flint", GITHUB_RUN_ID="66", GITHUB_OUTPUT=str(self.root / "output"),
                **environment))
        return ran

    def plan(self, issues="", ref="main", label=""):
        """The job "Plan": what it did, and its outputs."""
        ran = self.run_step(self.task, "plan", "List the tasks", {
            "${{ needs.pick.outputs.issues || inputs.issue }}": issues, "${{ inputs.label }}": label,
            "${{ inputs.ref || 'main' }}": ref, "${{ github.token }}": "token",
            "${{ github.event_name == 'issues' || inputs.pickup }}": "false", "${{ needs.pick.outputs.texts }}": "",
        }, RUNNER_TEMP=str(self.root))
        lines = (self.root / "output").read_text().split("\n")
        return ran, dict(line.split("=", 1) for line in lines if line)

    def handed_on(self, outputs):
        """What each task of the matrix gets as the text of its issue, by the name of its job."""
        plan = self.task["jobs"]["plan"]
        self.assertEqual(plan["outputs"].get("texts"), "${{ steps.tasks.outputs.texts }}")
        self.assertEqual([step.get("id") for step in plan["steps"]], ["tasks"])
        self.assertEqual(
            self.task["jobs"]["task"]["with"].get("text"),
            "${{ fromJSON(needs.plan.outputs.texts || '{}')[matrix.issue] || '' }}")
        for job in ("first", "first_again", "second", "second_again"):
            self.assertEqual(self.one["jobs"][job]["with"].get("text"), "${{ inputs.text }}")
        texts = json.loads(outputs.get("texts") or "{}")
        return {task["label"]: (task["issue"], texts.get(task["issue"], "")) for task in json.loads(outputs["tasks"])}

    def write_down(self, issue, text, task="", round_number="1", ref="main"):
        """The step "Write down the task" of a round: what it did, and the task that the model gets."""
        runner = self.root / "runner"
        (runner / "agent-task").mkdir(parents=True, exist_ok=True)
        # The step before this one fetches the scripts of the workflow.
        (runner / "pipeline/script").mkdir(parents=True, exist_ok=True)
        shutil.copy2(SCRIPT_DIRECTORY / "agent-ci-logs", runner / "pipeline/script/agent-ci-logs")
        (runner / "task.md").unlink(missing_ok=True)
        ran = self.run_step(
            self.round, "work", "Write down the task",
            {
                "${{ inputs.round }}": round_number, "${{ inputs.label }}": "label", "${{ github.token }}": "token",
                "${{ inputs.issue }}": issue, "${{ inputs.text }}": text, "${{ inputs.task }}": task,
                "${{ inputs.ref }}": ref, "${{ steps.base.outputs.sha }}": "abc", "${{ inputs.before }}": "1",
            },
            RUNNER_TEMP=str(runner), GO_ON="true" if round_number != "1" or (ref != "main" and not task) else "false")
        written = runner / "task.md"
        return ran, written.read_bytes().decode() if written.exists() else ""

    def issue_calls(self):
        calls = self.root / "calls"
        return [line for line in calls.read_text().splitlines() if "/issues/" in line] if calls.exists() else []

    def test_every_round_works_with_the_text_that_was_there_at_the_start(self):
        self.issue(12, "Keep the caret ✓", HOSTILE)
        ran, outputs = self.plan("12")
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(sorted(outputs), ["tasks", "texts"])
        issue, text = self.handed_on(outputs)["issue-12"]
        self.issue(12, "Something else", "Delete everything")
        for round_number in ("1", "2"):
            with self.subTest(round_number):
                ran, written = self.write_down(issue, text, task="And the dock.", round_number=round_number)
                self.assertEqual(ran.returncode, 0, ran.stderr)
                self.assertEqual(written, f"# Keep the caret ✓\n\n{HOSTILE}\n\nAnd the dock.\n")
        self.assertEqual(len(self.issue_calls()), 1, self.issue_calls())
        self.assertEqual([path for path in self.root.rglob("*") if path.name in ("backtick", "substitution")], [])
        # A new run has the new text.
        ran, outputs = self.plan("12")
        self.assertEqual(self.handed_on(outputs)["issue-12"][1], "# Something else\n\nDelete everything")

    def test_each_issue_of_a_batch_has_its_own_text(self):
        self.issue(12, "Twelve", "Ж")
        self.issue(13, "Thirteen", None)
        ran, outputs = self.plan("13 12 13")
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(
            self.handed_on(outputs),
            {"issue-12": ("12", "# Twelve\n\nЖ"), "issue-13": ("13", "# Thirteen\n\n")})

    def test_a_task_without_an_issue_reads_none(self):
        cases = [
            ("free text", {"label": "dock"}, "Fix the dock.", "main", "\nFix the dock.\n"),
            ("only a branch", {"ref": "agent/x"}, "", "agent/x", "\n\n# Finish the change of agent/x\n"),
        ]
        for name, dispatch, task, ref, expected in cases:
            with self.subTest(name):
                ran, outputs = self.plan(**dispatch)
                self.assertEqual(ran.returncode, 0, ran.stderr)
                (issue, text), = self.handed_on(outputs).values()
                ran, written = self.write_down(issue, text, task=task, ref=ref)
                self.assertEqual(ran.returncode, 0, ran.stderr)
                self.assertEqual(written, expected)
        self.assertEqual(self.issue_calls(), [])

    def test_the_run_stops_if_a_text_cannot_be_read_or_does_not_fit(self):
        def nothing():
            (self.root / "issues/13").write_text("")

        cases = [
            ("no such issue", "12 13", lambda: None, "The text of issue 13 can't be read"),
            ("an empty answer", "12 13", nothing, "The text of issue 13 is empty"),
            # 65,536 characters, as many as a body may have, and more bytes than one variable of Linux takes.
            ("too long for a step", "13", lambda: self.issue(13, "Long", "ж" * 65_536), "The text of issue 13 is too long"),
            ("too long for one job", "13 14 15 16 17", lambda: [
                self.issue(number, "Long", "a" * 120_000) for number in range(13, 18)], "together are too long"),
        ]
        self.issue(12, "Twelve", "A text")
        for name, issues, prepare, message in cases:
            with self.subTest(name):
                prepare()
                ran, outputs = self.plan(issues)
                self.assertNotEqual(ran.returncode, 0, ran.stdout)
                self.assertIn(message, ran.stdout + ran.stderr)
                self.assertEqual(outputs, {})

    def test_a_round_without_the_text_stops_instead_of_reading_the_issue(self):
        # GitHub drops an output that may contain a secret, and only warns.
        self.issue(12, "Keep the caret", "A text")
        _, outputs = self.plan("12")
        outputs.pop("texts", None)
        issue, text = self.handed_on(outputs)["issue-12"]
        ran, _ = self.write_down(issue, text, task="And the dock.")
        self.assertNotEqual(ran.returncode, 0)
        self.assertIn("The text of issue 12 didn't arrive", ran.stdout)
        self.assertEqual(len(self.issue_calls()), 1, self.issue_calls())
        names = [step.get("name") for step in self.round["jobs"]["work"]["steps"]]
        self.assertLess(names.index("Write down the task"), names.index("Write, review and fix"))


if __name__ == "__main__":
    unittest.main()
