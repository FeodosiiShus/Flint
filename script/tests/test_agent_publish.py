import json
import os
import shutil
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-publish"

# Stands in for GitHub. Each look at the artifacts shows one more of them.
FAKE_GH = """#!/usr/bin/env python3
import json, os, shutil, subprocess, sys
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_GH"])
path = next(argument for argument in arguments[1:] if argument.startswith(("repos/", "rate_limit")))
scenario = json.loads((root / "scenario").read_text())
# The requests that are made again and again, each with what goes wrong with it, in order.
kind = next((kind for kind, part in {"artifacts": "/artifacts?", "jobs": "/jobs?", "checks": "/actions/runs/", "lookup": "/workflows/checks.yml/runs?"}.items() if part in path), None)
if kind and not path.endswith("/zip"):
    with open(root / f"asked-{kind}", "a") as asked:
        asked.write(path + "\\n")
    number = len((root / f"asked-{kind}").read_text().splitlines()) - 1
    wrong = (scenario["wrong"].get(kind, []) + [None] * 1000)[number]
    if wrong:
        print(wrong, file=sys.stderr)
        sys.exit(1)
if path.endswith("/zip"):
    number = path.split("/")[-2]
    shutil.make_archive(str(root / "sent"), "zip", root / "artifacts" / number)
    sys.stdout.buffer.write((root / "sent.zip").read_bytes())
    sys.exit()
if path.endswith("/dispatches"):
    branch = next(argument[4:] for argument in arguments if argument.startswith("ref="))
    commit = subprocess.run(["git", "ls-remote", "origin", f"refs/heads/{branch}"], capture_output=True, text=True).stdout[:40]
    post = scenario["post"]
    if post != "refused":
        with open(root / "checked", "a") as checked:
            checked.write(commit + "\\n")
    if post:
        print("gh: Validation Failed (HTTP 422)" if post == "refused" else "gh: Bad Gateway (HTTP 502)", file=sys.stderr)
        sys.exit(1)
    answer = {"workflow_run_id": len((root / "checked").read_text().splitlines())}
elif "/artifacts?" in path:
    looks = root / "looks"
    shown = int(looks.read_text()) + 1 if looks.exists() else 1
    looks.write_text(str(shown))
    # The newest one comes first.
    answer = {"artifacts": [{"name": name, "id": number} for number, name in enumerate(scenario["artifacts"][:shown])][::-1]}
elif "/jobs?" in path:
    answer = {"jobs": [{"name": "issue-1 / Round 1 / Write the code", "status": "completed"} | scenario["work"],
                       {"name": "issue-1 / Round 1 / Push it and run the checks", "started_at": "2027-01-01T10:00:00Z"}]}
elif "/workflows/checks.yml/runs?" in path:
    branch = subprocess.run(["git", "ls-remote", "origin"], capture_output=True, text=True).stdout
    started = (root / "checked").read_text().split() if (root / "checked").exists() else []
    # The runs that the dispatches started, for the commit that is asked for.
    runs = [{"id": number, "status": "queued", "conclusion": None, "event": "workflow_dispatch",
             "head_branch": next(line.split("refs/heads/")[1] for line in branch.splitlines() if line.startswith(commit) and "refs/heads/agent/" in line)}
            for number, commit in enumerate(started, 1) if f"head_sha={commit}&" in path]
    if scenario["post"] == "unseen":
        runs = []
    base = {"status": "completed", "conclusion": "success", "event": "workflow_dispatch", "head_branch": "agent/issue-1-7"}
    answer = {"workflow_runs": runs + [base | run for run in scenario.get("passed", [])]}
elif path == "rate_limit":
    answer = scenario["limit"]
else:
    answer = {"conclusion": scenario["conclusion"] if number >= scenario["pending"] else None}
subprocess.run(["jq", "--raw-output", arguments[arguments.index("--jq") + 1]], input=json.dumps(answer), text=True, check=True)
"""


class AgentPublishTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.origin = self.root / "origin"
        self.git("init", "--quiet", "--initial-branch=main", str(self.origin), cwd=self.root)
        self.start = self.commit("main", "code", "old 🙂\n")
        self.artifacts = []

    def git(self, *arguments, cwd=None):
        command = ["git", "-c", "user.name=t", "-c", "user.email=t@localhost", *arguments]
        return subprocess.run(command, cwd=cwd or self.origin, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, branch, name, text):
        self.git("checkout", "--quiet", "-B", branch)
        (self.origin / name).parent.mkdir(parents=True, exist_ok=True)
        (self.origin / name).write_text(text)
        self.git("add", "--all")
        self.git("commit", "--quiet", "--message", f"{name} is {text.strip()}")
        return self.git("rev-parse", "HEAD")

    def artifact(self, name, code=None, start=None, merged=None, verdict=None, history=None):
        """What the session left: the code as a patch on top of the commits it names."""
        start = start or self.start
        folder = self.root / "artifacts" / str(len(self.artifacts))
        folder.mkdir(parents=True)
        self.artifacts.append(name)
        (folder / "start").write_text(f"{start}\n")
        if verdict:
            (folder / "verdict").write_text(f"{verdict}\n")
        if history:
            (folder / "history.md").write_text(history)
        patch = ""
        if code is not None:
            self.git("checkout", "--quiet", "--detach", start)
            if merged:
                (folder / "merged").write_text(f"{merged}\n")
                self.git("merge", "--quiet", "--no-edit", merged)
            (self.origin / "code").write_text(code)
            self.git("commit", "--quiet", "--all", "--message", "Agents window: a fix 🙂")
            patch = self.git("format-patch", "--binary", "--stdout", "HEAD~1") + "\n"
            self.git("checkout", "--quiet", "main")
        (folder / "agent-task.patch").write_text(patch)

    def publish(self, conclusion="success", ref="main", status=0, passed=(), fetch_failures=0, wrong=None, pending=0, limit=None, push_errors=(), post=None, attempt="1", publish_only="", work=None):
        self.git("checkout", "--quiet", "--detach")
        clone = self.root / "clone"
        self.git("clone", "--quiet", str(self.origin), str(clone), cwd=self.root)
        programs = self.root / "bin"
        programs.mkdir()
        (programs / "gh").write_text(FAKE_GH)
        (programs / "gh").chmod(0o755)
        for number, error in enumerate(push_errors):
            (self.root / f"push-error-{number}").write_text(error)
        # Stands in for a remote that doesn't answer the first fetches, or takes no push as often as there are errors.
        (programs / "git").write_text(f"""#!/usr/bin/env bash
if [ "$1" = fetch ] && [ "$(cat "{self.root}/fetches" 2> /dev/null | wc -l)" -lt {fetch_failures} ]; then
    echo failed >> "{self.root}/fetches"
    echo "fatal: unable to access the remote" >&2
    exit 128
fi
if [ "$1" = push ]; then
    echo >> "{self.root}/pushes"
    error="{self.root}/push-error-$(($(wc -l < "{self.root}/pushes") - 1))"
    if [ -f "$error" ]; then
        cat "$error" >&2
        exit 1
    fi
fi
exec "{shutil.which('git')}" "$@"
""")
        (programs / "git").chmod(0o755)
        # Nothing waits, and how long it would have is written down.
        (programs / "sleep").write_text(f'#!/bin/sh\necho "$1" >> "{self.root}/slept"\n')
        (programs / "sleep").chmod(0o755)
        (self.root / "scenario").write_text(json.dumps(
            {"artifacts": self.artifacts, "conclusion": conclusion, "passed": list(passed),
             "wrong": wrong or {}, "pending": pending, "limit": limit, "post": post, "work": work or {}}))
        output = self.root / "output"
        output.touch()
        environment = os.environ | {
            "PATH": f"{programs}:{os.environ['PATH']}", "FAKE_GH": str(self.root), "GITHUB_REPOSITORY": "o/r",
            "GITHUB_RUN_ID": "7", "GITHUB_RUN_ATTEMPT": attempt, "PUBLISH_ONLY": publish_only, "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_OUTPUT": str(output), "GITHUB_STEP_SUMMARY": str(self.root / "summary"), "LOOK_SECONDS": "0.01", "RETRY_SECONDS": "0",
            "LABEL": "issue-1", "ROUND": "1", "REF": ref,
        }
        result = subprocess.run([str(SCRIPT), str(self.root / "downloads")], cwd=clone, env=environment, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        self.said = result.stdout
        self.stderr = result.stderr
        self.asked = {name: len(asked.read_text().splitlines()) if asked.exists() else 0
                      for name in ("artifacts", "jobs", "checks") for asked in [self.root / f"asked-{name}"]}
        slept = self.root / "slept"
        self.slept = [float(line) for line in slept.read_text().split()] if slept.exists() else []
        pushes = self.root / "pushes"
        self.pushes = len(pushes.read_text().splitlines()) if pushes.exists() else 0
        summary = self.root / "summary"
        self.summary = summary.read_text() if summary.exists() else ""
        checked = self.root / "checked"
        self.checked = checked.read_text().split() if checked.exists() else []
        return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def code(self, commit):
        return self.git("show", f"{commit}:code") + "\n"

    def test_each_candidate_replaces_the_one_before_and_is_checked_at_once(self):
        self.artifact("candidate-issue-1-1-1-1", "first\n")
        self.artifact("candidate-issue-1-1-1-2", "second 🙂\n")
        self.artifact("agent-task-issue-1-1-1", "second 🙂\n", verdict="PASS")
        said = self.publish()
        self.assertEqual([self.code(commit) for commit in self.checked], ["first\n", "second 🙂\n"], "the end is no third run")
        self.assertEqual(said, {"branch": "agent/issue-1-7", "commit": self.checked[1], "checks": "2", "result": "success",
                                "artifact": "agent-task-issue-1-1-1"})
        self.assertEqual(self.git("rev-parse", "agent/issue-1-7"), self.checked[1])
        self.assertEqual(self.git("rev-parse", f"{self.checked[1]}~1"), self.start)
        message = self.git("log", "-1", "--format=%B", self.checked[1])
        self.assertEqual(message, "Agents window: a fix 🙂\n\nAgent-Task: issue-1-1-1-2")

    def test_only_a_change_that_passed_both_is_a_success(self):
        cases = [("PASS", "failure", 1, "failure"), ("FAIL", "success", 1, "failure"),
                 # A bug fix without proof is checked, is never a success, and asks for no further round.
                 ("UNPROVEN", "success", 1, "unproven"), ("UNPROVEN", "failure", 1, "failure"),
                 # A test that the change doesn't break is red, and asks for no further round.
                 ("UNRELATED", "failure", 1, "unrelated")]
        for verdict, conclusion, runs, expected in cases:
            with self.subTest(verdict=verdict, conclusion=conclusion):
                self.setUp()
                self.artifact("candidate-issue-1-1-1-1", "new\n")
                self.artifact("agent-task-issue-1-1-1", "new\n", verdict=verdict)
                self.assertEqual(self.publish(conclusion)["result"], expected)
                self.assertEqual(len(self.checked), runs)

    def test_what_came_after_the_last_candidate_is_checked_too(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "newer\n", verdict="PASS")
        said = self.publish()
        self.assertEqual([self.code(commit) for commit in self.checked], ["new\n", "newer\n"])
        self.assertEqual((said["commit"], said["result"]), (self.checked[1], "success"))

    def test_a_session_that_was_stopped_leaves_its_last_candidate(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        said = self.publish()
        self.assertEqual((said["commit"], said["result"]), (self.checked[0], "failure"))

    def test_a_blocked_upload_ends_it_and_pushes_nothing_more(self):
        blocked = 'Nothing is uploaded: "live.log" has the key or a part of it.'
        cases = [("before the first candidate", [], 0), ("after one", ["candidate-issue-1-1-1-1"], 1)]
        for name, before, runs in cases:
            with self.subTest(name):
                self.setUp()
                for candidate in before:
                    self.artifact(candidate, "first\n")
                folder = self.root / "artifacts" / str(len(self.artifacts))
                folder.mkdir(parents=True)
                (folder / "reason").write_text(f"::error::{blocked}\n")
                self.artifacts.append("blocked-issue-1-1-1")
                # Not even what a session that was blocked left.
                self.artifact("agent-task-issue-1-1-1", "second\n", verdict="PASS")
                self.assertEqual(self.publish(status=1), {})
                self.assertIn(blocked, self.said)
                self.assertEqual(len(self.checked), runs)
                branch = self.git("branch", "--list", "agent/*")
                self.assertEqual(bool(branch), bool(before))
                if before:
                    self.assertEqual(self.code("agent/issue-1-7"), "first\n")

    def test_a_task_that_cannot_be_done_leaves_nothing(self):
        self.artifact("agent-task-issue-1-1-1", verdict="STOPPED")
        self.assertEqual(self.publish(), {})
        self.assertEqual(self.git("branch", "--list", "agent/*"), "")

    def test_a_commit_that_is_not_ours_is_refused(self):
        foreign = self.commit("foreign", "code", "of somebody else\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("candidate-issue-1-1-1-1", "new\n", start=foreign)
        self.artifact("agent-task-issue-1-1-1", "new\n", start=foreign, verdict="PASS")
        self.assertEqual(self.publish(status=1), {})
        self.assertIn("::error::The last result", self.said)
        self.assertEqual(self.checked, [])
        self.assertEqual(self.git("branch", "--list", "agent/*"), "")

    def test_an_earlier_candidate_never_stands_in_for_a_result_that_cannot_be_rebuilt(self):
        cases = [(verdict, damage, before) for verdict in ("PASS", "UNPROVEN", "FAIL")
                 for damage in ("patch", "start", "nothing") for before in (True, False)]
        for verdict, damage, before in cases:
            with self.subTest(verdict=verdict, damage=damage, before=before):
                self.setUp()
                if damage == "start":
                    foreign = self.commit("foreign", "code", "of somebody else 🙂\n")
                    self.git("checkout", "--quiet", "main")
                if before:
                    self.artifact("candidate-issue-1-1-1-1", "first\n")
                self.artifact("agent-task-issue-1-1-1", "second 🙂\n", verdict=verdict)
                folder = self.root / "artifacts" / str(len(self.artifacts) - 1)
                if damage == "patch":
                    patch = folder / "agent-task.patch"
                    patch.write_text(patch.read_text().replace("-old", "-other"))
                elif damage == "start":
                    (folder / "start").write_text(f"{foreign}\n")
                else:
                    (folder / "agent-task.patch").write_text("")
                # A writer that changed nothing, which the session says with FAIL, pushed nothing. That is how the
                # round ended and no failure of this job, as for a task that was given back.
                changed_nothing = (verdict, damage, before) == ("FAIL", "nothing", False)
                self.assertEqual(self.publish(status=0 if changed_nothing else 1), {}, "nobody can merge the first one")
                if changed_nothing:
                    self.assertNotIn("::error::", self.said)
                    self.assertIn("verdict FAIL", self.report())
                    self.assertIn("nothing was pushed", self.report())
                else:
                    self.assertIn("::error::The last result", self.said)
                self.assertEqual([self.code(commit) for commit in self.checked], ["first\n"] * before)
                if before:
                    self.assertEqual(self.code("agent/issue-1-7"), "first\n", "it stays for whoever goes on")
                else:
                    self.assertEqual(self.git("branch", "--list", "agent/*"), "")

    def test_a_session_that_failed_leaves_the_decision_about_a_retry_to_the_judge(self):
        for before in (True, False):
            with self.subTest(before=before):
                self.setUp()
                if before:
                    self.artifact("candidate-issue-1-1-1-1", "first\n")
                self.artifact("agent-task-issue-1-1-1")
                said = self.publish()
                self.assertEqual(said.get("result"), "failure" if before else None)

    def test_a_result_that_takes_everything_back_is_what_is_checked(self):
        branch = self.commit("agent/issue-1-7", "code", "done 🙂\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("candidate-issue-1-1-1-1", "worse\n", start=branch)
        self.artifact("agent-task-issue-1-1-1", start=branch, verdict="PASS")
        said = self.publish(ref="agent/issue-1-7")
        self.assertEqual((said["commit"], said["result"]), (branch, "success"))
        self.assertEqual(self.git("rev-parse", "agent/issue-1-7"), branch)
        self.assertEqual(self.checked[-1], branch)

    def test_a_round_goes_on_with_the_branch_and_the_newest_main(self):
        branch = self.commit("agent/issue-1-7", "code", "first round\n")
        self.git("checkout", "--quiet", "main")
        main = self.commit("main", "code", "main went on\n")
        # The session resolved the conflict of the two.
        self.git("checkout", "--quiet", "--detach", branch)
        folder = self.root / "artifacts" / "0"
        folder.mkdir(parents=True)
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@localhost", "merge", "--quiet", main], cwd=self.origin, capture_output=True)
        self.git("commit", "--quiet", "--all", "--no-edit")
        (self.origin / "code").write_text("both 🙂\n")
        self.git("commit", "--quiet", "--all", "--message", "Agents window: a fix 🙂")
        (folder / "agent-task.patch").write_text(self.git("format-patch", "--stdout", "HEAD~1") + "\n")
        (folder / "start").write_text(branch)
        (folder / "merged").write_text(main)
        self.artifacts.append("candidate-issue-1-1-1-1")
        said = self.publish(ref="agent/issue-1-7")
        self.assertEqual(self.code(said["commit"]), "both 🙂\n")
        self.assertEqual(self.git("rev-parse", f"{said['commit']}^1", f"{said['commit']}^2").split(), [branch, main])

    def test_workflows_that_changed_on_main_come_in(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")
        main = self.commit("main", ".github/workflows/checks.yml", "on: push\n")
        said = self.publish()
        self.assertEqual(len(self.checked), 1)
        self.assertEqual(self.git("merge-base", main, said["commit"]), main)
        self.assertEqual(self.code(said["commit"]), "new\n")

    def test_a_fetch_that_fails_once_is_made_again(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")
        self.assertEqual(self.publish(fetch_failures=1)["result"], "success")

    def test_a_remote_that_does_not_answer_is_said_and_stops(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")
        self.assertEqual(self.publish(fetch_failures=9, status=1), {})
        self.assertIn("::error::GitHub or the remote didn't answer", self.said)

    def errors(self):
        return [line for line in self.said.splitlines() if line.startswith("::error::")]

    def test_a_push_that_the_remote_refuses_is_made_once_and_says_why(self):
        # Runs 53135220803 and 53132505836 were made a second time, which took 50 minutes and failed the same way.
        refusal = ("To https://github.com/o/r\n ! [remote rejected] HEAD -> agent/issue-1-7 (refusing to allow a GitHub App to "
                   "create or update workflow `.github/workflows/checks.yml` without `workflows` permission)\n"
                   "error: failed to push some refs to 'https://github.com/o/r'\n")
        rule = ("remote: error: GH013: Repository rule violations found for refs/heads/agent/issue-1-7. 🙂\n"
                " ! [remote rejected] HEAD -> agent/issue-1-7 (push declined due to repository rule violations)\n")
        for name, error, words in (("workflows", refusal, ".github/workflows/checks.yml"), ("a rule", rule, "GH013")):
            with self.subTest(name):
                self.finished()
                self.assertEqual(self.publish(push_errors=[error] * 9, status=1), {})
                self.assertEqual(self.pushes, 1)
                self.assertEqual(len(self.errors()), 1, self.said)
                for where in (self.errors()[0], self.summary):
                    # script/agent-judge knows it by these words.
                    self.assertIn("The remote refuses the push: ", where)
                    self.assertIn(words, where)
                    self.assertEqual("agent-task-issue-1-1-1" in where and "git am" in where, name == "workflows", where)
                self.assertNotIn("didn't answer", self.said)
        with self.subTest("a hook of a real remote"):
            self.finished()
            hook = self.origin / ".git" / "hooks" / "pre-receive"
            hook.write_text("#!/bin/sh\necho 'no pushes today 🙂' >&2\nexit 1\n")
            hook.chmod(0o755)
            self.publish(status=1)
            self.assertEqual(self.pushes, 1)
            self.assertIn("no pushes today 🙂", self.errors()[0])

    def test_a_push_that_the_network_stopped_is_made_again(self):
        gone = "fatal: unable to access 'https://github.com/o/r/': Could not resolve host: github.com\n"
        bad = "error: RPC failed; HTTP 502 curl 22 The requested URL returned error: 502\nfatal: the remote end hung up unexpectedly\n"
        failure = " ! [remote failure] HEAD -> agent/issue-1-7 (remote failed to report status)\n"
        for name, error in (("network", gone), ("5xx", bad), ("no report", failure)):
            with self.subTest(name):
                self.finished()
                self.assertEqual(self.publish(push_errors=[error] * 2)["result"], "success")
                self.assertEqual(self.pushes, 3)
                self.assertIn(error.splitlines()[0], self.stderr)
        self.finished()
        self.publish(push_errors=[gone] * 9, status=1)
        self.assertEqual(self.pushes, 3)
        self.assertIn("::error::GitHub or the remote didn't answer", self.said)

    def conflict_with_main(self):
        self.commit("main", "code", "main went on 🙂\n")

    def test_a_missing_proof_stays_one_when_main_moved(self):
        # Issue 888 got a second round, which could not find a proof either.
        for verdict, expected in (("UNPROVEN", "unproven"), ("PASS", "failure")):
            with self.subTest(verdict):
                self.setUp()
                self.artifact("agent-task-issue-1-1-1", "new\n", verdict=verdict)
                self.conflict_with_main()
                self.assertEqual(self.publish()["result"], expected)
                self.assertEqual("conflicts with main" in self.report(), verdict == "PASS")

    def report(self):
        """The one annotation about a round that didn't pass, which the summary has too."""
        found = [line for line in self.said.splitlines() if "The round didn't pass: " in line and line.startswith("::")]
        self.assertEqual(len(found), 1, self.said)
        level, text = found[0].removeprefix("::").split("::", 1)
        # Not an error: script/agent-judge decides by those.
        self.assertEqual(level, "warning")
        self.assertIn(text.replace("%25", "%"), self.summary)
        return text

    def test_a_round_that_does_not_pass_says_why(self):
        history = ("\n### Review: PASS\n\nProof: no bug\n\n### Answer\n\nfixed 100%\n\n"
                   "### Review: FAIL\nThe caret jumps 🙂\nin `editor.rs`.\n\nProof: none\n")
        # The reviewers began on it, so its checks ran, and nobody waits for those of a change that failed.
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="FAIL", history=history)
        self.publish("failure")
        said = self.report()
        self.assertIn("verdict FAIL", said)
        self.assertIn("### Review: FAIL The caret jumps 🙂 in `editor.rs`. Proof: none", said)
        self.assertNotIn("Answer", said)
        self.assertIn("https://github.com/o/r/actions/runs/1", said)

        self.setUp()
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS", history="\n### Answer\n\n" + "Ж" * 900 + " 100%\n")
        self.publish("failure")
        said = self.report()
        self.assertIn("verdict PASS", said)
        self.assertIn("checks ended with failure: https://github.com/o/r/actions/runs/1", said)
        self.assertNotIn("conflicts with main", said)
        self.assertEqual(said.partition("### ")[2], "Answer " + "Ж" * 289)

    def test_the_test_that_the_change_does_not_break_is_named_in_full_where_people_look(self):
        history = ("\n### A test fails that the change doesn't break\n\n- `git_ui tests::меню_🙂`: https://example.invalid/job/7\n"
                   "The reviewer: " + "it hangs. " * 40 + "End.\n")
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="UNRELATED", history=history)
        self.assertEqual(self.publish("failure")["result"], "unrelated")
        said = self.report()
        for told in ("verdict UNRELATED", "git_ui tests::меню_🙂", "https://example.invalid/job/7", "End."):
            self.assertIn(told, said)

    def test_a_round_that_pushes_nothing_says_why_too(self):
        stopped = "\n### The task has to change first\n\nWhich key? 🙂\n"
        cases = [("STOPPED", stopped, "verdict STOPPED", "### The task has to change first Which key? 🙂"),
                 (None, None, "the session left no verdict", "nothing was pushed")]
        for verdict, history, first, then in cases:
            with self.subTest(verdict=verdict):
                self.setUp()
                self.artifact("agent-task-issue-1-1-1", verdict=verdict, history=history)
                self.assertEqual(self.publish(), {})
                said = self.report()
                self.assertIn(first, said)
                self.assertIn(then, said)
        self.setUp()
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")
        self.publish()
        self.assertNotIn("didn't pass", self.said)

    def finished(self):
        self.setUp()
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")

    def test_github_that_never_answers_one_lookup_stops_it_after_three_requests(self):
        bad, reset = "gh: Bad Gateway (HTTP 502)", 'Get "https://api.github.com": connection reset by peer 🙂'
        for kind in ("artifacts", "checks"):
            with self.subTest(kind):
                self.finished()
                self.assertEqual(self.publish(wrong={kind: [bad, reset, bad] * 9}, status=1), {})
                self.assertEqual(self.asked[kind], 3)
                # script/agent-judge knows it by these words.
                self.assertIn("::error::GitHub or the remote didn't answer", self.said)
                self.assertIn(bad, self.said)
                self.assertEqual(len(self.checked), int(kind == "checks"))
        with self.subTest("whether the session still works"):
            self.setUp()
            self.publish(wrong={"jobs": [bad] * 9}, status=1)
            self.assertEqual(self.asked["jobs"], 3)
            self.assertIn("::error::GitHub or the remote didn't answer", self.said)

    def test_an_answer_ends_a_row_of_failures_of_its_own_lookup_only(self):
        bad = "gh: Bad Gateway (HTTP 502)"
        for name, wrong in (("artifacts", {"artifacts": [bad, bad, None] * 3}), ("checks", {"checks": [bad, bad, None] * 3})):
            with self.subTest(name):
                self.finished()
                self.assertEqual(self.publish(wrong=wrong, pending=7)["result"], "success")
        with self.subTest("the artifacts answer, the jobs don't"):
            self.setUp()
            self.publish(wrong={"jobs": [bad] * 9, "artifacts": [None, bad] * 99}, status=1)
            self.assertEqual(self.asked["jobs"], 3)

    def test_checks_that_take_long_are_waited_for(self):
        self.finished()
        self.assertEqual(self.publish(pending=200)["result"], "success")
        self.finished()
        self.assertEqual(self.publish("cancelled", pending=3)["result"], "failure")

    def test_a_result_that_cannot_be_listed_at_once_is_not_taken_for_none(self):
        self.finished()
        # The session has ended, and the look for what it left isn't answered.
        self.artifacts = [f"live-{number}" for number in range(10)] + self.artifacts[1:]
        (self.root / "artifacts" / "1").rename(self.root / "artifacts" / "10")
        said = self.publish(wrong={"artifacts": [None] * 10 + ["gh: Bad Gateway (HTTP 502)", "gh: Bad Gateway (HTTP 502)"]})
        self.assertEqual(said["result"], "success")

    def test_what_github_refuses_is_said_at_once_and_is_no_failure_of_the_service(self):
        for error, requests in (("gh: Resource not accessible by integration (HTTP 403)", 1), ("gh: Bad credentials (HTTP 401)", 1),
                                # A run that was started a moment ago may not be known yet.
                                ("gh: Not Found (HTTP 404)", 3)):
            for kind in ("artifacts", "checks"):
                with self.subTest(error=error, kind=kind):
                    self.finished()
                    self.assertEqual(self.publish(wrong={kind: [error] * 9}, status=1), {})
                    self.assertEqual(self.asked[kind], requests)
                    self.assertIn("::error::GitHub refuses", self.said)
                    self.assertIn(error, self.said)
                    self.assertNotIn("didn't answer", self.said)

    def test_a_limit_of_requests_is_waited_for(self):
        first = "gh: API rate limit exceeded for installation ID 7. (HTTP 403)"
        second = "gh: You have exceeded a secondary rate limit. (HTTP 429)"
        reset = int(time.time()) + 900
        for error, left, least in ((first, 0, 800), (second, 500, 60)):
            with self.subTest(error):
                self.finished()
                limit = {"resources": {"core": {"remaining": left, "reset": reset}}}
                self.assertEqual(self.publish(wrong={"checks": [error]}, limit=limit)["result"], "success")
                self.assertEqual(self.asked["checks"], 2)
                self.assertGreaterEqual(max(self.slept), least)
                self.assertLess(max(self.slept), 1000)

    def test_checks_that_passed_for_the_same_commit_are_used_again(self):
        branch = self.commit("agent/issue-1-7", "code", "done 🙂\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("agent-task-issue-1-1-1", start=branch, verdict="PASS")
        said = self.publish(ref="agent/issue-1-7", passed=[{"id": 41}])
        self.assertEqual((said["commit"], said["checks"], said["result"]), (branch, "41", "success"))
        self.assertEqual(self.checked, [], "no checks were started")

    def test_only_the_result_of_its_own_producer_completes_an_attempt(self):
        old, new = "agent-task-issue-1-1-1", "agent-task-issue-1-1-2"
        reused = {"conclusion": "success", "completed_at": "2027-01-01T09:00:00Z"}
        for order in ((old, new), (new, old)):
            with self.subTest(order=order):
                self.setUp()
                for name in order:
                    self.artifact(name, f"{name}\n", verdict="PASS")
                said = self.publish(attempt="2")
                self.assertEqual((self.code(said["commit"]), said["artifact"]), (f"{new}\n", new))
        # The new writer runs again and has left nothing: the old PASS says nothing about it.
        self.setUp()
        self.artifact(old, "old\n", verdict="PASS")
        self.assertEqual(self.publish(attempt="2", work={"conclusion": "failure"}), {})
        # Only the push runs again, by hand or as the retry: the writer's result is taken as it is.
        for arguments in ({"work": reused}, {"publish_only": "true"}):
            with self.subTest(arguments):
                self.setUp()
                self.artifact(old, "old\n", verdict="PASS")
                self.assertEqual(self.publish(attempt="2", **arguments)["artifact"], old)

    def finished_branch(self):
        self.setUp()
        branch = self.commit("agent/issue-1-7", "code", "done 🙂\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("agent-task-issue-1-1-1", start=branch, verdict="PASS")

    def test_checks_that_run_already_are_joined_and_others_are_not(self):
        cases = [
            ("a queued run", {"status": "queued", "conclusion": None}, "41"),
            ("a running one", {"status": "in_progress", "conclusion": None}, "41"),
            ("a cancelled one", {"conclusion": "cancelled"}, "1"),
            ("a red one", {"conclusion": "failure"}, "1"),
            ("one of another branch", {"head_branch": "agent/other"}, "1"),
            ("one of a pull request", {"event": "pull_request"}, "1"),
        ]
        for name, found, expected in cases:
            with self.subTest(name):
                self.finished_branch()
                said = self.publish(ref="agent/issue-1-7", passed=[{"id": 41} | found])
                self.assertEqual(said["checks"], expected)
                self.assertEqual(len(self.checked), int(expected == "1"))

    def test_a_dispatch_is_never_posted_twice_for_a_lost_answer(self):
        self.finished_branch()
        said = self.publish(ref="agent/issue-1-7", post="lost", wrong={"lookup": [None, "gh: Bad Gateway (HTTP 502)"]})
        self.assertEqual((said["checks"], said["result"], len(self.checked)), ("1", "success", 1))
        for post, words, accepted in (("unseen", "didn't answer", 1), ("refused", "GitHub refuses", 0)):
            with self.subTest(post):
                self.finished_branch()
                self.assertEqual(self.publish(ref="agent/issue-1-7", post=post, status=1), {})
                self.assertIn(words, self.said)
                self.assertEqual(len(self.checked), accepted)

    def test_work_that_was_pushed_before_is_not_pushed_again(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1-1", "new\n", verdict="PASS")
        self.git("checkout", "--quiet", "--detach", self.start)
        (self.origin / "code").write_text("new\n")
        self.git("commit", "--quiet", "--all", "--message", "Agents window: a fix 🙂\n\nAgent-Task: issue-1-1-1-1")
        self.git("branch", "agent/issue-1-7")
        first = self.git("rev-parse", "HEAD")
        self.git("checkout", "--quiet", "main")
        said = self.publish(passed=[{"id": 41}])
        self.assertEqual((said["commit"], said["checks"], said["result"]), (first, "41", "success"))


if __name__ == "__main__":
    unittest.main()
