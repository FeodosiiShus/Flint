import contextlib
import io
import json
import os
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from script_loader import load_script

ci_watch = load_script("ci-watch")
merge_train = ci_watch.merge_train

PREFIX = "repos/owner/name/"


class FakeGitHub:
    """Pull requests, runs and labels, with their commits in a real git repository."""

    def __init__(self, directory):
        self.directory = directory
        self.pulls, self.labels, self.comments, self.performance = {}, {}, {}, {}
        self.runs, self.jobs, self.calls, self.merged_by_api, self.refs = [], {}, [], [], []
        self.foreign_change = False
        self.git("init", "--quiet", "--initial-branch=main")
        self.commit("main", {"shared": "one\n", ".github/workflows/checks.yml": "checks\n"})

    def git(self, *arguments):
        identity = ("-c", "user.name=test", "-c", "user.email=test@localhost")
        return subprocess.run(
            ["git", *identity, *arguments],
            cwd=self.directory,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def commit(self, branch, files):
        if self.git("branch", "--list", branch):
            self.git("checkout", "--quiet", "-f", branch)
        elif branch != "main":
            self.git("checkout", "--quiet", "-b", branch, "main")
        for name, content in files.items():
            path = Path(self.directory, name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", branch)
        return self.head(branch)

    def head(self, branch="main"):
        return self.git("rev-parse", branch)

    def tree(self, commit="main"):
        return self.git("rev-parse", f"{commit}^{{tree}}")

    def open_pull(self, number, files=None, queued=True):
        head = self.commit(f"topic{number}", files or {f"file{number}": "new\n"})
        self.pulls[number] = {
            "number": number,
            "state": "open",
            "draft": False,
            "merged": False,
            "base": {"ref": "main"},
            "head": {"sha": head, "ref": f"topic{number}", "repo": {"full_name": "owner/name"}},
        }
        if queued:
            self.labels[number] = len(self.labels) + 1
        self.add_run(f"pull_request&head_sha={head}", "pull request", "success")

    def add_run(self, query, title, conclusion):
        run = {
            "id": len(self.runs) + 100,
            "query": query,
            "display_title": title,
            "head_sha": "",
            "status": "completed" if conclusion else "in_progress",
            "conclusion": conclusion,
            "run_attempt": 1,
            "html_url": f"https://example.com/{len(self.runs) + 100}",
        }
        self.runs.append(run)
        self.jobs[run["id"]] = [self.job("Checks result", conclusion)] if conclusion else []
        return run

    def job(self, name, conclusion):
        return {
            "id": 7,
            "name": name,
            "conclusion": conclusion,
            "status": "completed",
            "html_url": "https://example.com/job",
        }

    def trains(self):
        return [run for run in self.runs if run["query"] == "train"]

    def members(self):
        pulls = self.trains()[-1]["display_title"].split()[2:]
        return [int(entry.split("@")[0]) for entry in pulls]

    def end(self, conclusion):
        run = self.trains()[-1]
        run.update(status="completed", conclusion=conclusion)
        name = "Checks result" if conclusion == "success" else "Clippy"
        self.jobs[run["id"]].append(self.job(name, conclusion))

    def merged(self):
        return [number for number, pull in self.pulls.items() if pull["merged"]]

    def __call__(self, *arguments):
        path = next(argument for argument in arguments if argument.startswith(PREFIX))
        path = path.removeprefix(PREFIX)
        method = arguments[arguments.index("--method") + 1] if "--method" in arguments else "GET"
        fields = dict(
            arguments[index + 1].split("=", 1)
            for index, argument in enumerate(arguments)
            if argument in ("--raw-field", "--field")
        )
        self.calls.append((method, path))
        route, _, query = path.partition("?")
        parts = route.split("/")
        answer = getattr(self, f"answer_{parts[0]}")(method, parts[1:], query, fields)
        return answer if isinstance(answer, str) else json.dumps(answer)

    def labels_of(self, number):
        return [{"name": "merge-queue"}] if number in self.labels else []

    def answer_pulls(self, method, parts, query, fields):
        if not parts:
            state = dict(item.split("=") for item in query.split("&"))["state"]
            return [
                {**pull, "labels": self.labels_of(number)}
                for number, pull in self.pulls.items()
                if pull["state"] == state
            ]
        number = int(parts[0])
        pull = self.pulls[number]
        if parts[1:] != ["merge"]:
            return {**pull, "labels": self.labels_of(number)}
        if pull["merged"] or fields["sha"] != pull["head"]["sha"]:
            raise RuntimeError("Pull Request is not mergeable (HTTP 405)")
        self.git("checkout", "--quiet", "-f", "main")
        self.git("merge", "--quiet", "--no-ff", "-m", f"merge {number}", fields["sha"])
        if self.foreign_change:
            Path(self.directory, "foreign").write_text("foreign\n")
            self.git("add", "-A")
            self.git("commit", "--quiet", "--amend", "--no-edit")
        when = f"{len(self.merged_by_api):03}"
        pull.update(state="closed", merged=True, merged_at=when, merge_commit_sha=self.head())
        self.merged_by_api.append(number)
        return {"sha": self.head()}

    def answer_issues(self, method, parts, query, fields):
        number = int(parts[0])
        if parts[1] == "events":
            label = {"name": "merge-queue"}
            return [{"event": "labeled", "label": label, "created_at": f"{self.labels[number]:03}"}]
        if parts[1] == "labels":
            if method == "DELETE":
                self.labels.pop(number)
            else:
                self.labels[number] = len(self.labels) + 1
            return []
        if method == "POST":
            # The proxy of cloud sessions adds a footer.
            footer = "\n\n---\n_Generated by a tool_"
            self.comments.setdefault(number, []).append(fields["body"] + footer)
        return [{"body": body} for body in self.comments.get(number, [])]

    def answer_git(self, method, parts, query, fields):
        if parts[0] == "matching-refs":
            branch = "/".join(parts[2:])
            if not self.git("branch", "--list", branch):
                return []
            return [{"ref": f"refs/heads/{branch}", "object": {"sha": self.head(branch)}}]
        return {"tree": {"sha": self.tree(parts[1])}}

    def answer_actions(self, method, parts, query, fields):
        if parts[0] == "workflows" and parts[2] == "dispatches":
            self.refs.append(fields["ref"])
            title = f"Train {fields['inputs[base]']} {fields['inputs[pulls]']}"
            self.add_run("train", title, None)
            return ""
        if parts[0] == "workflows":
            if parts[1] == "performance.yml":
                sha = query.rsplit("=", 1)[1]
                return {"workflow_runs": [self.performance[sha]] if sha in self.performance else []}
            if query.startswith("event=workflow_dispatch"):
                return {"workflow_runs": self.trains()[::-1]}
            found = [run for run in self.runs if run["query"] == query.split("event=")[1]]
            return {"workflow_runs": found[-1:]}
        if parts[0] == "jobs":
            return "error: the reason"
        if parts[2:] == ["cancel"]:
            run = self.runs[int(parts[1]) - 100]
            run.update(status="completed", conclusion="cancelled")
            return ""
        return {"jobs": self.jobs[int(parts[1])]}


def repository():
    return ci_watch.Repository("owner/name")


class TrainTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.github = FakeGitHub(temporary.name)
        self.output = io.StringIO()
        for patch in (
            mock.patch.object(ci_watch, "github", self.github),
            mock.patch.object(ci_watch.time, "sleep"),
            mock.patch.object(merge_train, "DIRECTORY", Path(temporary.name)),
            contextlib.redirect_stdout(self.output),
        ):
            patch.__enter__()
            self.addCleanup(patch.__exit__, None, None, None)

    def open_pulls(self, *numbers, **options):
        for number in numbers:
            self.github.open_pull(number, **options)

    def waiter(self, number):
        return merge_train.Waiter(repository(), number, self.github.pulls[number]["head"]["sha"])

    def step(self, number):
        return self.waiter(number).step()

    def test_one_train_has_everything_that_waits_in_the_order_of_the_labels(self):
        self.open_pulls(2, 1)
        self.step(1)
        self.assertEqual(self.github.members(), [2, 1])
        self.assertEqual(self.github.trains()[0]["display_title"].split()[1], self.github.head())
        self.assertEqual(self.github.refs, ["topic2"])

    def test_the_jobs_of_a_train_check_out_the_tree_that_the_waiter_computed(self):
        self.open_pulls(1, 2)
        self.step(1)
        _, base, pulls = self.github.trains()[0]["display_title"].split(" ", 2)
        self.github.git("checkout", "--quiet", "--detach", base)
        merge_train.check_out_train(base, pulls)
        self.assertTrue(Path(self.github.directory, "file1").exists())
        self.assertTrue(Path(self.github.directory, "file2").exists())
        self.assertTrue(self.github.tree("HEAD").startswith(pulls.rsplit("@", 1)[1]))

    def test_the_jobs_of_a_train_fail_on_another_tree(self):
        self.open_pulls(1)
        head = self.github.pulls[1]["head"]["sha"]
        with self.assertRaisesRegex(RuntimeError, "another tree"):
            merge_train.check_out_train(self.github.head(), f"1@{head}@000000000000")

    def test_a_running_train_is_left_alone_and_new_members_wait(self):
        self.open_pulls(1)
        self.step(1)
        self.open_pulls(2)
        self.assertIsNone(self.step(2))
        self.assertEqual(len(self.github.trains()), 1)
        self.assertEqual(self.github.merged(), [])

    def test_a_green_train_is_merged_in_order(self):
        self.open_pulls(1, 2)
        self.step(1)
        self.github.end("success")
        self.assertIs(self.step(2), ci_watch.Merge.DONE)
        self.assertEqual(self.github.merged_by_api, [1, 2])

    def test_a_member_learns_that_another_waiter_merged_it(self):
        self.open_pulls(1, 2)
        first = self.waiter(1)
        first.step()
        first.step()
        self.github.end("success")
        self.step(2)
        self.assertIs(first.step(), ci_watch.Merge.DONE)

    def test_a_red_member_alone_is_taken_out_with_its_log(self):
        self.open_pulls(1)
        waiter = self.waiter(1)
        waiter.step()
        self.github.end("failure")
        self.assertIsNone(waiter.step())
        self.assertIs(waiter.step(), ci_watch.Merge.REFUSED)
        self.assertNotIn(1, self.github.labels)
        self.assertNotIn("Generated by", self.output.getvalue().split("Result:")[1])
        self.assertIn("Clippy", self.output.getvalue())
        self.assertIn("error: the reason", self.output.getvalue())

    def test_a_red_train_is_split_until_the_red_member_is_alone(self):
        self.open_pulls(1, 2, 3, 4)
        self.step(4)
        self.github.end("failure")
        self.step(4)
        self.assertEqual(self.github.members(), [1, 2])
        self.github.end("success")
        self.step(4)
        self.step(4)
        self.assertEqual(self.github.members(), [3, 4])
        self.github.end("failure")
        self.step(4)
        self.assertEqual(self.github.members(), [3])
        self.assertEqual(sorted(self.github.labels), [1, 2, 3, 4])

    def test_acts_at_the_first_failed_job_and_cancels_the_run(self):
        self.open_pulls(1, 2)
        self.step(1)
        run = self.github.trains()[0]
        self.github.jobs[run["id"]].append(self.github.job("Clippy", "failure"))
        self.step(1)
        self.assertEqual(self.github.members(), [1])
        self.assertEqual(run["conclusion"], "cancelled")

    def test_a_conflict_with_main_takes_the_member_out_and_names_the_files(self):
        self.open_pulls(1, files={"shared": "mine\n"})
        self.open_pulls(2)
        self.github.commit("main", {"shared": "theirs\n"})
        self.step(2)
        self.assertEqual(self.github.members(), [2])
        self.assertIs(self.step(1), ci_watch.Merge.REFUSED)
        self.assertIn("Conflicting files: shared", self.output.getvalue())

    def test_a_conflict_with_an_earlier_member_waits_for_the_next_train(self):
        self.open_pulls(1, files={"shared": "first\n"})
        self.open_pulls(2, files={"shared": "second\n"})
        self.step(1)
        self.assertEqual(self.github.members(), [1])
        self.assertIn(2, self.github.labels)

    def test_a_cancelled_run_is_started_again(self):
        self.open_pulls(1)
        self.step(1)
        self.github.end("cancelled")
        self.github.jobs[self.github.trains()[0]["id"]] = []
        self.step(1)
        self.assertEqual(len(self.github.trains()), 2)
        self.assertEqual(self.github.members(), [1])

    def test_a_train_is_built_again_when_main_moved_outside_the_queue(self):
        self.open_pulls(1)
        self.step(1)
        self.github.end("success")
        other = self.github.commit("main", {"other": "other\n"})
        self.assertIsNone(self.step(1))
        self.assertEqual(self.github.merged(), [])
        self.assertEqual(self.github.trains()[-1]["display_title"].split()[1], other)

    def test_a_member_with_a_new_commit_leaves_the_queue(self):
        self.open_pulls(1, 2)
        waiter = self.waiter(1)
        waiter.step()
        self.github.pulls[1]["head"]["sha"] = self.github.commit("topic1", {"more": "more\n"})
        self.assertIs(waiter.step(), ci_watch.Merge.REFUSED)
        self.assertNotIn(1, self.github.labels)
        self.github.end("success")
        self.assertIsNone(self.step(2))
        self.assertEqual(self.github.merged(), [])

    def test_drafts_forks_and_red_performance_leave_the_queue(self):
        self.open_pulls(1, 2, 3, 5)
        self.github.pulls[1]["draft"] = True
        self.github.pulls[2]["head"]["repo"]["full_name"] = "someone/fork"
        self.github.performance[self.github.pulls[3]["head"]["sha"]] = {
            "status": "completed",
            "conclusion": "failure",
            "html_url": "https://example.com/slow",
        }
        self.step(5)
        self.assertEqual(self.github.members(), [5])
        self.assertEqual(list(self.github.labels), [5])

    def test_starts_on_a_branch_with_the_workflows_of_main(self):
        self.open_pulls(1)
        self.github.commit("main", {".github/workflows/checks.yml": "newer\n"})
        self.open_pulls(2)
        self.step(2)
        self.assertEqual(self.github.members(), [1, 2])
        self.assertEqual(self.github.refs, ["topic2"])

    def test_a_train_starts_on_the_branch_that_changes_its_workflows(self):
        self.open_pulls(1)
        self.open_pulls(2, files={".github/workflows/checks.yml": "changed\n"})
        self.open_pulls(3, files={".github/workflows/run-checks.yml": "changed\n"})
        self.step(1)
        self.assertEqual(self.github.members(), [1, 2])
        self.assertEqual(self.github.refs, ["topic2"])

    def test_a_change_of_a_workflow_that_lacks_the_newer_ones_of_main_leaves_the_queue(self):
        self.open_pulls(1, files={".github/workflows/checks.yml": "changed\n"})
        self.open_pulls(2)
        self.github.commit("main", {".github/workflows/run-checks.yml": "newer\n"})
        self.step(2)
        self.assertEqual(self.github.trains(), [])
        self.assertEqual(list(self.github.labels), [2])

    def merge_alone(self, number, files):
        self.github.open_pull(number, files=files, queued=False)
        head = self.github.pulls[number]["head"]["sha"]
        repository().write("PUT", f"pulls/{number}/merge", sha=head)

    def test_without_a_leading_member_a_merged_branch_with_the_workflows_of_main_leads(self):
        self.open_pulls(1, 2)
        self.merge_alone(3, {".github/workflows/checks.yml": "newer\n"})
        self.merge_alone(4, {"unrelated": "change\n"})
        self.step(2)
        self.assertEqual(self.github.members(), [1, 2])
        # The one merged last, which has them too.
        self.assertEqual(self.github.refs, ["topic4"])

    def test_a_merged_branch_that_is_gone_or_older_does_not_lead(self):
        self.open_pulls(1)
        self.merge_alone(2, {"unrelated": "change\n"})
        self.merge_alone(3, {".github/workflows/checks.yml": "newer\n"})
        self.merge_alone(4, {"other": "change\n"})
        self.github.git("checkout", "--quiet", "-f", "main")
        self.github.git("branch", "--quiet", "-D", "topic4")
        self.step(1)
        self.assertEqual(self.github.refs, ["topic3"])

    def test_a_half_merged_train_is_resumed(self):
        self.open_pulls(1, 2)
        self.step(1)
        self.github.end("success")
        repository().write(
            "PUT", "pulls/1/merge", sha=self.github.pulls[1]["head"]["sha"]
        )
        self.assertIs(self.step(2), ci_watch.Merge.DONE)
        self.assertEqual(self.github.merged_by_api, [1, 2])
        self.assertEqual(len(self.github.trains()), 1)

    def test_of_two_trains_started_at_the_same_moment_the_earlier_one_goes_on(self):
        self.open_pulls(1, 2)
        self.step(1)
        first = self.github.trains()[0]
        self.github.add_run("train", first["display_title"], None)
        self.step(2)
        self.assertEqual(first["status"], "in_progress")
        self.assertEqual(self.github.trains()[1]["conclusion"], "cancelled")
        self.assertEqual(len(self.github.trains()), 2)

    def test_another_tree_than_the_tested_one_is_exit_status_4(self):
        self.open_pulls(1, 2)
        self.step(1)
        self.github.end("success")
        self.github.foreign_change = True
        self.assertIs(self.step(1), ci_watch.Merge.INTO_ANOTHER_MAIN)
        self.assertEqual(self.github.merged_by_api, [1])

    def test_gives_up_when_the_queue_keeps_failing(self):
        self.open_pulls(1)

        def fail(*_):
            raise RuntimeError("HTTP 422")

        with mock.patch.object(merge_train, "start_train", fail):
            result = merge_train.wait(repository(), 1, self.github.pulls[1]["head"]["sha"])
        self.assertIs(result, ci_watch.Merge.REFUSED)

    def test_twenty_waiters_stay_below_2000_requests_per_hour(self):
        self.open_pulls(*range(1, 21))
        self.step(1)
        self.github.calls.clear()
        self.step(20)
        requests = len(self.github.calls)
        self.assertLess(20 * requests * 3600 / merge_train.poll_seconds(20), 2000)
        self.assertLess(3 * requests * 3600 / merge_train.poll_seconds(3), 2000)

    def test_waits_until_merged(self):
        self.open_pulls(1)

        def finish(_):
            if self.github.trains()[-1]["status"] != "completed":
                self.github.end("success")

        with mock.patch.object(ci_watch.time, "sleep", finish):
            result = merge_train.wait(repository(), 1, self.github.pulls[1]["head"]["sha"])
        self.assertIs(result, ci_watch.Merge.DONE)


class PassedTest(unittest.TestCase):
    """What the plan of a train takes over from the runs of its members."""

    MEMBERS = "1@aaa@111 2@bbb@222"

    def setUp(self):
        self.runs, self.files = {}, {}

    def add_run(self, identity, keys, query, **fields):
        run = {"id": identity, "head_repository": {"full_name": "owner/name"}, **fields}
        self.runs.setdefault(query, []).append(run)
        if keys is not None:
            self.files[identity] = keys

    def gh(self, path):
        self.assertTrue(path.startswith("repos/owner/name/actions/"), path)
        route = path.removeprefix("repos/owner/name/actions/")
        if route.startswith("workflows/checks.yml/runs?"):
            query = route.split("?")[1].removesuffix("&per_page=30")
            return json.dumps({"workflow_runs": self.runs.get(query, [])}).encode()
        if route.startswith("runs/"):
            identity = int(route.split("/")[1])
            found = [{"id": identity, "expired": False}] if identity in self.files else []
            return json.dumps({"artifacts": found}).encode()
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as writer:
            keys = self.files[int(route.split("/")[1])]
            writer.writestr("passed-checks.json", json.dumps(keys))
        return archive.getvalue()

    def collect(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory, "passed.json")
            with (
                mock.patch.object(merge_train, "gh", self.gh),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                merge_train.collect_passed("owner/name", output, self.MEMBERS, own_run=9)
            return json.loads(output.read_text())

    def test_takes_the_newest_record_of_each_member_at_the_head_that_rides(self):
        self.add_run(1, None, "event=pull_request&head_sha=aaa")
        self.add_run(2, ["one"], "event=pull_request&head_sha=aaa")
        self.add_run(3, ["old"], "event=pull_request&head_sha=aaa")
        self.add_run(4, ["two"], "event=pull_request&head_sha=bbb")
        self.assertEqual(self.collect(), ["one", "two"])

    def test_takes_nothing_from_a_fork(self):
        fork = {"full_name": "someone/name"}
        self.add_run(1, ["forged"], "event=pull_request&head_sha=aaa", head_repository=fork)
        self.assertEqual(self.collect(), [])

    def test_takes_the_record_of_an_earlier_train_that_had_these_heads(self):
        query = "event=workflow_dispatch"
        self.add_run(9, ["own"], query, display_title="Train x 1@aaa@1 2@bbb@2")
        self.add_run(8, ["other head"], query, display_title="Train x 1@ccc@1 2@bbb@2")
        self.add_run(7, ["half"], query, display_title="Train x 1@aaa@1")
        self.add_run(6, ["failed"], query, display_title="Train x 1@aaa@1 2@bbb@2 3@ddd@3")
        self.assertEqual(self.collect(), ["failed"])


class ShallowCloneTest(unittest.TestCase):
    """The checkout of a job has almost no history."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.origin = Path(temporary.name, "origin")
        self.clone = Path(temporary.name, "clone")
        self.origin.mkdir()
        self.github = FakeGitHub(self.origin)
        for key in ("uploadpack.allowFilter", "uploadpack.allowAnySHA1InWant"):
            self.github.git("config", key, "true")
        for index in range(4):
            self.github.commit("main", {"old": f"{index}\n"})
        self.head = self.github.commit("topic", {"changed": "by the branch\n"})
        self.github.git("update-ref", "refs/pull/1/head", self.head)
        for index in range(8):
            self.main = self.github.commit("main", {"new": f"{index}\n"})
        url = self.origin.as_uri()
        self.github.git("clone", "--quiet", "--depth=1", "--branch=main", url, str(self.clone))

    def merge(self):
        merged, _ = merge_train.merge_commit(self.head, self.main)
        tree = merge_train.tree_of(merged)
        output = contextlib.redirect_stdout(io.StringIO())
        with mock.patch.object(merge_train, "DIRECTORY", self.clone), output:
            merge_train.check_out_train(self.main, f"1@{self.head}@{tree[:12]}")

    def test_an_old_branch_is_merged_without_the_files_of_the_history(self):
        with mock.patch.object(merge_train, "DIRECTORY", self.origin):
            self.merge()
        self.assertEqual(Path(self.clone, "changed").read_text(), "by the branch\n")
        self.assertEqual(Path(self.clone, "new").read_text(), "7\n")
        config = Path(self.clone, ".git", "config").read_text()
        self.assertIn("partialclonefilter = blob:none", config)

    def test_fetches_more_when_the_branch_starts_below_the_first_depth(self):
        with (
            mock.patch.object(merge_train, "HISTORY_STEP", 2),
            mock.patch.object(merge_train, "DIRECTORY", self.origin),
        ):
            self.merge()
        self.assertEqual(Path(self.clone, "changed").read_text(), "by the branch\n")


if __name__ == "__main__":
    unittest.main()
