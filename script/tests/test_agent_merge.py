import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-merge"

# Stands in for GitHub: writes down each call and answers with what the scenario says.
FAKE_GH = """#!/usr/bin/env python3
import json, os, sys, subprocess
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_GH"])
scenario = json.loads((root / "scenario").read_text())
call = " ".join(arguments)
with open(root / "calls", "a") as calls:
    calls.write(call.replace("\\n", " ") + "\\n")

answer = None
if arguments[0] == "api":
    path = next(argument for argument in arguments[1:] if argument.startswith("repos/"))
    writes = any(argument in ("-f", "-F", "-X") for argument in arguments)
    for argument in arguments:
        if argument.startswith("body=@"):
            (root / "body").write_text(Path(argument[6:]).read_text())
    if "/compare/" in path:
        answer = {"files": [{"filename": name} for name in scenario["files"]], "merge_base_commit": {"sha": "old"},
                  "commits": [{"commit": {"message": "Agents window: a fix 🙂\\n\\nMore"}}]}
    elif path.endswith("/actions/runs/77"):
        answer = {"conclusion": scenario["conclusion"], "head_sha": scenario["checks_sha"],
                  "path": scenario["checks_path"], "event": scenario["checks_event"],
                  "head_branch": scenario["checks_branch"]}
    elif "/contents/" in path:
        name, commit = path.split("/contents/")[1].split("?ref=")
        print(scenario["contents"].get(commit, {}).get(name, scenario["contents"]["old"][name]))
    elif "/pulls?" in path:
        answer = scenario["pulls"]
    elif path.endswith("/pulls") and writes:
        answer = {"number": 5}
    elif "/actions/runs?" in path:
        answer = {"workflow_runs": [{"id": 901}, {"id": 902}]}
elif arguments[:2] == ["pr", "view"]:
    answer = {"isDraft": True}
elif arguments[:2] == ["pr", "merge"]:
    tries = (root / "calls").read_text().count("pr merge")
    sys.exit(0 if tries > scenario["refusals"] else 1)
if answer is not None and "--silent" not in arguments:
    if "--jq" in arguments:
        expression = arguments[arguments.index("--jq") + 1]
        # gh reads jq with the regular expressions of Go, which has no look-around.
        if refused := [look for look in ("(?=", "(?!", "(?<=", "(?<!") if look in expression]:
            sys.exit(f"invalid or unsupported Perl syntax: `{refused[0]}`")
        subprocess.run(["jq", "--raw-output", expression], input=json.dumps(answer), text=True, check=True)
    else:
        print(json.dumps(answer))
"""

MANIFEST = """[workspace]
members = ["crates/editor"]
[workspace.dependencies]
serde = "1"
%s
[workspace.lints.clippy]
todo = "%s"
"""
LOCK = """version = 4
[[package]]
name = "unicase"
version = "2.6.0"
source = "registry"
dependencies = [%s]
"""
OLD = {"Cargo.toml": MANIFEST % ("", "deny"), "Cargo.lock": LOCK % ""}
WORKFLOW = SCRIPT_DIRECTORY.parent / ".github" / "workflows" / "agent-task-one.yml"
# How GitHub runs a step on Linux, by its `shell`, as the table in its workflow syntax says.
SHELLS = {None: ("bash", "-e"), "bash": ("bash", "--noprofile", "--norc", "-eo", "pipefail")}


class AgentMergeTest(unittest.TestCase):
    def merge(
        self, files=("crates/editor/src/editor.rs",), conclusion="success", pulls=(), refusals=0, issue="12", merge="true",
        history="### Review: PASS\n", contents=None, verdict="PASS",
        checks_path=".github/workflows/checks.yml", checks_event="workflow_dispatch",
        checks_branch="agent/issue-12-66", checks_sha="abc",
    ):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        work = root / "work"
        work.mkdir()
        (work / "summary.md").write_text("The caret stays.\n")
        (work / "history.md").write_text(history)
        if verdict is not None:
            (work / "verdict").write_text(f"{verdict}\n" if verdict else "")
        (root / "gh").write_text(FAKE_GH)
        (root / "gh").chmod(0o755)
        (root / "scenario").write_text(json.dumps(
            {"files": list(files), "conclusion": conclusion, "pulls": list(pulls), "refusals": refusals,
             "checks_path": checks_path, "checks_event": checks_event, "checks_branch": checks_branch,
             "checks_sha": checks_sha, "contents": {"old": OLD, "abc": contents or {}}}))
        result = subprocess.run(
            [str(SCRIPT), str(work)],
            env=dict(
                os.environ, PATH=f"{root}{os.pathsep}{os.environ['PATH']}", FAKE_GH=str(root),
                GITHUB_REPOSITORY="someone/flint", GITHUB_REPOSITORY_OWNER="someone", GITHUB_SERVER_URL="https://github.invalid",
                GITHUB_RUN_ID="66", GITHUB_STEP_SUMMARY=str(root / "step"), BRANCH="agent/issue-12-66", COMMIT="abc", CHECKS="77",
                ISSUE=issue, MERGE=merge, RETRY_SECONDS="0",
            ),
            capture_output=True, text=True,
        )
        self.calls = (root / "calls").read_text()
        self.summary = (root / "step").read_text() if (root / "step").exists() else ""
        self.body = (root / "body").read_text() if (root / "body").exists() else ""
        return result

    def test_a_change_is_merged_and_its_issue_closed(self):
        result = self.merge()
        self.assertEqual(result.returncode, 0, result.stderr)
        order = [self.calls.index(text) for text in (
            "title=Agents window: a fix 🙂", "context=Checks result", "pr merge 5 --merge --match-head-commit abc --delete-branch",
            "issue close 12", "workflow run warm-cache.yml --ref main", "workflow run performance.yml --ref main",
            "-X DELETE repos/someone/flint/actions/runs/901", "-X DELETE repos/someone/flint/actions/runs/902")]
        self.assertEqual(order, sorted(order))
        for text in ("Closes #12", "The caret stays.", "actions/runs/66", "### Review: PASS"):
            self.assertIn(text, self.body)

    def test_the_pull_request_of_the_branch_is_used_if_there_is_one(self):
        result = self.merge(pulls=[{"number": 9}], issue="")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("-X PATCH repos/someone/flint/pulls/9", self.calls)
        self.assertIn("pr ready 9", self.calls)
        self.assertIn("pr merge 9 ", self.calls)
        self.assertNotIn("issue close", self.calls)
        self.assertNotIn("Closes", self.body)

    def test_what_may_not_be_merged_is_not(self):
        rule = "crates/editor/src/editor.rs"
        cases = [
            ("the checks failed", {"conclusion": "failure"}, 1),
            ("only a pull request is wanted", {"merge": "false"}, 0),
            *((f"it changes {path}", {"files": [rule, path]}, 1) for path in (
                ".github/workflows/checks.yml", "script/ci-plan", "tooling/lints/src/lib.rs", "clippy.toml", "loq.toml",
                ".config/nextest.toml", "AGENTS.md", "crates/AGENTS.md")),
            *((name, {"files": [rule, *contents], "contents": contents}, 1) for name, contents in (
                ("it weakens a lint", {"Cargo.toml": MANIFEST % ('unicase = "2.6"', "allow")}),
                ("it brings in a package", {"Cargo.lock": LOCK % "" + '[[package]]\nname = "unicode"\nversion = "1.0.0"\n'}),
                ("it brings in another version", {"Cargo.lock": (LOCK % "").replace("2.6.0", "2.7.0")}),
                ("it takes a package from elsewhere", {"Cargo.lock": (LOCK % "").replace("registry", "git")}))),
            ("nobody can see all of it", {"files": [f"crates/a/{number}.rs" for number in range(300)]}, 1),
        ]
        for name, arguments, code in cases:
            with self.subTest(name):
                result = self.merge(**arguments)
                self.assertEqual(result.returncode, code, result.stderr)
                for call in ("pr merge", "statuses", "issue close"):
                    self.assertNotIn(call, self.calls)
                # Only these wait for a person. The others failed, or nothing else was asked for.
                waits = code == 1 and name != "the checks failed"
                for said in (result.stdout, self.summary):
                    self.assertEqual("Human review required: https://github.invalid/someone/flint/pull/5" in said, waits, said)

    def test_an_unproven_or_mismatched_round_is_not_opened_or_merged(self):
        cases = [
            ("the artifact recorded FAIL", {"verdict": "FAIL"}, "recorded FAIL, not PASS"),
            ("the artifact recorded no verdict", {"verdict": None}, "recorded no verdict, not PASS"),
            ("only a pull request is wanted for an unproven round", {"verdict": "FAIL", "merge": "false"}, "recorded FAIL, not PASS"),
            ("the checks failed", {"conclusion": "failure"},
             "workflow_dispatch failure abc agent/issue-12-66, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
            ("the checks were cancelled", {"conclusion": "cancelled"},
             "workflow_dispatch cancelled abc agent/issue-12-66, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
            ("the checks are another workflow", {"checks_path": ".github/workflows/run-checks.yml"},
             ".github/workflows/run-checks.yml workflow_dispatch success abc agent/issue-12-66, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
            ("the checks are another event", {"checks_event": "pull_request"},
             "checks.yml pull_request success abc agent/issue-12-66, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
            ("the checks are another commit", {"checks_sha": "def"},
             "workflow_dispatch success def agent/issue-12-66, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
            ("the checks are another branch", {"checks_branch": "agent/issue-12-99"},
             "workflow_dispatch success abc agent/issue-12-99, not .github/workflows/checks.yml workflow_dispatch success abc agent/issue-12-66"),
        ]
        for name, arguments, said in cases:
            with self.subTest(name):
                result = self.merge(**arguments)
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn(said, result.stdout + self.summary)
                for call in ("pr merge", "statuses/", "issue close", "pr ready", "-X PATCH", "base=main", "/compare/"):
                    self.assertNotIn(call, self.calls)

    def test_a_proven_round_is_merged_at_once(self):
        result = self.merge()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls.count("actions/runs/77 --jq"), 1)
        self.assertEqual(self.calls.count("pr merge"), 1)
        self.assertIn("pr merge 5 --merge --match-head-commit abc --delete-branch", self.calls)
        self.assertNotIn("--auto", self.calls)

    def test_a_crate_may_use_a_package_that_is_there(self):
        contents = {"Cargo.toml": MANIFEST % ('unicase = "2.6"', "deny"), "Cargo.lock": LOCK % '"serde"'}
        result = self.merge(files=["crates/editor/Cargo.toml", *contents], contents=contents)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("pr merge 5 ", self.calls)

    def test_github_may_need_a_moment(self):
        for refusals, code in ((2, 0), (6, 1)):
            with self.subTest(refusals):
                result = self.merge(refusals=refusals)
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertEqual("issue close" in self.calls, code == 0)

    def test_nothing_is_built_for_a_change_of_the_documentation(self):
        self.assertEqual(self.merge(files=["docs/git.md"]).returncode, 0)
        self.assertNotIn("workflow run", self.calls)

    def test_a_long_history_fits_into_a_pull_request(self):
        self.assertEqual(self.merge(history="ж" * 60_000 + "the end").returncode, 0)
        self.assertLess(len(self.body), 65_536)
        self.assertIn("the end", self.body)


class RoundThatPassedTest(unittest.TestCase):
    """The step of the workflow that picks the round to merge, run as GitHub would run it."""

    def find(self, *results):
        # Ruby reads the YAML: a Mac and GitHub's Ubuntu image have it, a parser for Python only the latter might.
        parsed = subprocess.run(
            ["ruby", "-ryaml", "-rjson", "-e", "puts JSON.generate(YAML.load_file(ARGV[0]))", str(WORKFLOW)],
            capture_output=True, text=True, check=True)
        workflow = json.loads(parsed.stdout)
        job = workflow["jobs"]["merge"]
        index = next(index for index, step in enumerate(job["steps"]) if step.get("id") == "passed")
        step = job["steps"][index]
        defaults = [part.get("defaults", {}).get("run", {}).get("shell") for part in (job, workflow)]
        shell = next((shell for shell in (step.get("shell"), *defaults) if shell), None)
        # A step without a condition of its own is skipped once one before it failed.
        self.assertEqual([later.get("if") for later in job["steps"][index + 1:]], [None, None])
        # Without a name, actions/download-artifact fetches every artifact of the run.
        self.assertEqual(job["steps"][index + 1]["with"]["name"], "${{ steps.passed.outputs.artifact }}")
        self.assertEqual(workflow["jobs"]["merge_again"]["steps"][index + 1]["with"]["name"], "${{ steps.passed.outputs.artifact }}")
        # A skipped job has no outputs.
        rounds = [
            {"result": result, "artifact": f"agent-task-issue-12-{number}-1", "branch": f"agent/issue-12-{number}"} if result else {}
            for number, result in enumerate(results, 1)]
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        script, output = Path(folder.name) / "step.sh", Path(folder.name) / "output"
        script.write_text(step["run"])
        output.touch()
        result = subprocess.run(
            [*SHELLS[shell], str(script)],
            env=dict(os.environ, ROUNDS=json.dumps(rounds), GITHUB_OUTPUT=str(output)), capture_output=True, text=True)
        return result, output.read_text().splitlines()

    def test_the_step_fails_when_no_round_passed(self):
        for results in (("failure", "failure"), ("failure", None), ("unproven", None), ("failure", "unproven")):
            with self.subTest(results):
                result, outputs = self.find(*results)
                self.assertIn("Nothing to merge.", result.stderr)
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assertEqual(outputs, [])

    def test_the_round_that_passed_is_selected(self):
        for results, number in ((("success", None), 1), (("failure", "success"), 2)):
            with self.subTest(results):
                result, outputs = self.find(*results)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"artifact=agent-task-issue-12-{number}-1", outputs)
                self.assertIn(f"branch=agent/issue-12-{number}", outputs)


if __name__ == "__main__":
    unittest.main()
