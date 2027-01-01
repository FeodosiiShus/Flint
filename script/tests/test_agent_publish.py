import json
import os
import shutil
import subprocess
import tempfile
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
path = next(argument for argument in arguments if argument.startswith("repos/"))
scenario = json.loads((root / "scenario").read_text())
if path.endswith("/zip"):
    number = path.split("/")[-2]
    shutil.make_archive(str(root / "sent"), "zip", root / "artifacts" / number)
    sys.stdout.buffer.write((root / "sent.zip").read_bytes())
    sys.exit()
if path.endswith("/dispatches"):
    branch = next(argument[4:] for argument in arguments if argument.startswith("ref="))
    commit = subprocess.run(["git", "ls-remote", "origin", f"refs/heads/{branch}"], capture_output=True, text=True).stdout[:40]
    with open(root / "checked", "a") as checked:
        checked.write(commit + "\\n")
    answer = {"workflow_run_id": len((root / "checked").read_text().splitlines())}
elif "/artifacts?" in path:
    looks = root / "looks"
    shown = int(looks.read_text()) + 1 if looks.exists() else 1
    looks.write_text(str(shown))
    # The newest one comes first.
    answer = {"artifacts": [{"name": name, "id": number} for number, name in enumerate(scenario["artifacts"][:shown])][::-1]}
elif "/jobs?" in path:
    answer = {"jobs": [{"name": "issue-1 / Round 1 / Write the code", "status": "completed"}]}
elif "/workflows/checks.yml/runs?" in path:
    answer = {"workflow_runs": scenario.get("passed", [])}
else:
    answer = {"conclusion": scenario["conclusion"]}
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

    def artifact(self, name, code=None, start=None, merged=None, verdict=None):
        """What the session left: the code as a patch on top of the commits it names."""
        start = start or self.start
        folder = self.root / "artifacts" / str(len(self.artifacts))
        folder.mkdir(parents=True)
        self.artifacts.append(name)
        (folder / "start").write_text(f"{start}\n")
        if verdict:
            (folder / "verdict").write_text(f"{verdict}\n")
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

    def publish(self, conclusion="success", ref="main", status=0, passed=(), fetch_failures=0):
        self.git("checkout", "--quiet", "--detach")
        clone = self.root / "clone"
        self.git("clone", "--quiet", str(self.origin), str(clone), cwd=self.root)
        programs = self.root / "bin"
        programs.mkdir()
        (programs / "gh").write_text(FAKE_GH)
        (programs / "gh").chmod(0o755)
        # Stands in for a remote that doesn't answer the first fetches.
        (programs / "git").write_text(f"""#!/usr/bin/env bash
if [ "$1" = fetch ] && [ "$(cat "{self.root}/fetches" 2> /dev/null | wc -l)" -lt {fetch_failures} ]; then
    echo failed >> "{self.root}/fetches"
    echo "fatal: unable to access the remote" >&2
    exit 128
fi
exec "{shutil.which('git')}" "$@"
""")
        (programs / "git").chmod(0o755)
        (self.root / "scenario").write_text(json.dumps(
            {"artifacts": self.artifacts, "conclusion": conclusion, "passed": list(passed)}))
        output = self.root / "output"
        output.touch()
        environment = os.environ | {
            "PATH": f"{programs}:{os.environ['PATH']}", "FAKE_GH": str(self.root), "GITHUB_REPOSITORY": "o/r",
            "GITHUB_RUN_ID": "7", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_OUTPUT": str(output), "GITHUB_STEP_SUMMARY": str(self.root / "summary"), "LOOK_SECONDS": "0.01", "RETRY_SECONDS": "0",
            "LABEL": "issue-1", "ROUND": "1", "REF": ref,
        }
        result = subprocess.run([str(SCRIPT), str(self.root / "downloads")], cwd=clone, env=environment, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        self.said = result.stdout
        checked = self.root / "checked"
        self.checked = checked.read_text().split() if checked.exists() else []
        return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def code(self, commit):
        return self.git("show", f"{commit}:code") + "\n"

    def test_each_candidate_replaces_the_one_before_and_is_checked_at_once(self):
        self.artifact("candidate-issue-1-1-1-1", "first\n")
        self.artifact("candidate-issue-1-1-1-2", "second 🙂\n")
        self.artifact("agent-task-issue-1-1", "second 🙂\n", verdict="PASS")
        said = self.publish()
        self.assertEqual([self.code(commit) for commit in self.checked], ["first\n", "second 🙂\n"], "the end is no third run")
        self.assertEqual(said, {"branch": "agent/issue-1-7", "commit": self.checked[1], "checks": "2", "result": "success"})
        self.assertEqual(self.git("rev-parse", "agent/issue-1-7"), self.checked[1])
        self.assertEqual(self.git("rev-parse", f"{self.checked[1]}~1"), self.start)
        message = self.git("log", "-1", "--format=%B", self.checked[1])
        self.assertEqual(message, "Agents window: a fix 🙂\n\nAgent-Task: issue-1-1-1-2")

    def test_only_a_change_that_passed_both_is_a_success(self):
        cases = [("PASS", "failure", 1, "failure"), ("FAIL", "success", 1, "failure"),
                 # A bug fix without proof is checked, is never a success, and asks for no further round.
                 ("UNPROVEN", "success", 1, "unproven"), ("UNPROVEN", "failure", 1, "failure")]
        for verdict, conclusion, runs, expected in cases:
            with self.subTest(verdict=verdict, conclusion=conclusion):
                self.setUp()
                self.artifact("candidate-issue-1-1-1-1", "new\n")
                self.artifact("agent-task-issue-1-1", "new\n", verdict=verdict)
                self.assertEqual(self.publish(conclusion)["result"], expected)
                self.assertEqual(len(self.checked), runs)

    def test_what_came_after_the_last_candidate_is_checked_too(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1", "newer\n", verdict="PASS")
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
                self.artifact("agent-task-issue-1-1", "second\n", verdict="PASS")
                self.assertEqual(self.publish(status=1), {})
                self.assertIn(blocked, self.said)
                self.assertEqual(len(self.checked), runs)
                branch = self.git("branch", "--list", "agent/*")
                self.assertEqual(bool(branch), bool(before))
                if before:
                    self.assertEqual(self.code("agent/issue-1-7"), "first\n")

    def test_a_task_that_cannot_be_done_leaves_nothing(self):
        self.artifact("agent-task-issue-1-1", verdict="STOPPED")
        self.assertEqual(self.publish(), {})
        self.assertEqual(self.git("branch", "--list", "agent/*"), "")

    def test_a_commit_that_is_not_ours_is_refused(self):
        foreign = self.commit("foreign", "code", "of somebody else\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("candidate-issue-1-1-1-1", "new\n", start=foreign)
        self.artifact("agent-task-issue-1-1", "new\n", start=foreign, verdict="PASS")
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
                self.artifact("agent-task-issue-1-1", "second 🙂\n", verdict=verdict)
                folder = self.root / "artifacts" / str(len(self.artifacts) - 1)
                if damage == "patch":
                    patch = folder / "agent-task.patch"
                    patch.write_text(patch.read_text().replace("-old", "-other"))
                elif damage == "start":
                    (folder / "start").write_text(f"{foreign}\n")
                else:
                    (folder / "agent-task.patch").write_text("")
                self.assertEqual(self.publish(status=1), {}, "nobody can merge the first one")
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
                self.artifact("agent-task-issue-1-1")
                said = self.publish()
                self.assertEqual(said.get("result"), "failure" if before else None)

    def test_a_result_that_takes_everything_back_is_what_is_checked(self):
        branch = self.commit("agent/issue-1-7", "code", "done 🙂\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("candidate-issue-1-1-1-1", "worse\n", start=branch)
        self.artifact("agent-task-issue-1-1", start=branch, verdict="PASS")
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
        self.artifact("agent-task-issue-1-1", "new\n", verdict="PASS")
        main = self.commit("main", ".github/workflows/checks.yml", "on: push\n")
        said = self.publish()
        self.assertEqual(len(self.checked), 1)
        self.assertEqual(self.git("merge-base", main, said["commit"]), main)
        self.assertEqual(self.code(said["commit"]), "new\n")

    def test_a_fetch_that_fails_once_is_made_again(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1", "new\n", verdict="PASS")
        self.assertEqual(self.publish(fetch_failures=1)["result"], "success")

    def test_a_remote_that_does_not_answer_is_said_and_stops(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1", "new\n", verdict="PASS")
        self.assertEqual(self.publish(fetch_failures=9, status=1), {})
        self.assertIn("::error::GitHub or the remote didn't answer", self.said)

    def test_checks_that_passed_for_the_same_commit_are_used_again(self):
        branch = self.commit("agent/issue-1-7", "code", "done 🙂\n")
        self.git("checkout", "--quiet", "main")
        self.artifact("agent-task-issue-1-1", start=branch, verdict="PASS")
        said = self.publish(ref="agent/issue-1-7", passed=[{"id": 41}])
        self.assertEqual((said["commit"], said["checks"], said["result"]), (branch, "41", "success"))
        self.assertEqual(self.checked, [], "no checks were started")

    def test_work_that_was_pushed_before_is_not_pushed_again(self):
        self.artifact("candidate-issue-1-1-1-1", "new\n")
        self.artifact("agent-task-issue-1-1", "new\n", verdict="PASS")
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
