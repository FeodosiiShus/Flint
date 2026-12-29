import contextlib
import io
import json
import unittest
from unittest import mock

from script_loader import load_script

ci_watch = load_script("ci-watch")
merge_train = ci_watch.merge_train

PREFIX = "repos/owner/name/"


class FakeGitHub:
    """A repository with pull requests, branches, commits and runs. A tree is the set of changes."""

    def __init__(self):
        self.commits, self.branches, self.pulls = {}, {}, {}
        self.runs, self.jobs, self.labels, self.comments, self.files = [], {}, {}, {}, {}
        self.performance, self.conflicts, self.train_runs, self.calls = {}, set(), [], []
        self.merged_by_api, self.foreign_change = [], None
        self.branches["main"] = self.commit("main0", [], {"main0"})

    def commit(self, sha, parents, tree, message=""):
        self.commits[sha] = {
            "sha": sha,
            "parents": [{"sha": parent} for parent in parents],
            "commit": {"message": message, "tree": {"sha": "+".join(sorted(tree))}},
        }
        return sha

    def tree(self, sha):
        return set(self.commits[sha]["commit"]["tree"]["sha"].split("+"))

    def open_pull(self, number, queued=True, files=("a.rs",)):
        head = self.commit(f"head{number}", [self.branches["main"]], {"main0", f"change{number}"})
        self.pulls[number] = {
            "number": number,
            "state": "open",
            "draft": False,
            "merged": False,
            "base": {"ref": "main"},
            "head": {"sha": head},
        }
        self.files[number] = list(files)
        if queued:
            self.labels[number] = len(self.labels) + 1
        self.add_run(f"pull_request&head_sha={head}", head, "success", "Plan (merge x)")

    def add_run(self, query, head, conclusion, plan):
        run = {
            "id": len(self.runs) + 100,
            "query": query,
            "head_sha": head,
            "head_branch": "merge-train",
            "run_attempt": 1,
            "status": "completed" if conclusion else "in_progress",
            "conclusion": conclusion,
            "html_url": f"https://example.com/{len(self.runs) + 100}",
        }
        self.runs.append(run)
        results = [("Checks result", conclusion)] if conclusion == "success" else []
        self.jobs[run["id"]] = [self.job(plan, "success"), *(self.job(*result) for result in results)]
        return run

    def job(self, name, conclusion):
        return {
            "id": 7,
            "name": name,
            "conclusion": conclusion,
            "status": "completed" if conclusion else "in_progress",
            "html_url": "https://example.com/job",
        }

    def train_checks(self):
        return [run for run in self.runs if run["query"] == "train"]

    def end_checks(self, conclusion):
        run = self.train_checks()[-1]
        run.update(status="completed", conclusion=conclusion)
        name, result = ("Checks result", "success") if conclusion == "success" else ("Clippy", conclusion)
        self.jobs[run["id"]].append(self.job(name, result))

    def members(self):
        return [member.number for member in merge_train.read_train(repository()).members]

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

    def answer_pulls(self, method, parts, query, fields):
        if not parts:
            return [
                {**pull, "labels": [{"name": "merge-queue"}] if number in self.labels else []}
                for number, pull in self.pulls.items()
                if pull["state"] == "open"
            ]
        number = int(parts[0])
        pull = self.pulls[number]
        if parts[1:] == ["files"]:
            return [{"filename": name} for name in self.files[number]]
        if parts[1:] == ["merge"]:
            if pull["merged"] or fields["sha"] != pull["head"]["sha"]:
                raise RuntimeError("Pull Request is not mergeable (HTTP 405)")
            main = self.branches["main"]
            tree = self.tree(main) | self.tree(fields["sha"])
            if self.foreign_change:
                tree.add(self.foreign_change)
            merge = self.commit(f"merged{number}", [main, fields["sha"]], tree)
            self.branches["main"] = merge
            pull.update(state="closed", merged=True, merge_commit_sha=merge)
            self.labels.pop(number, None)
            self.merged_by_api.append(number)
            return {"sha": merge}
        labels = [{"name": "merge-queue"}] if number in self.labels else []
        return {**pull, "labels": labels}

    def answer_issues(self, method, parts, query, fields):
        number = int(parts[0])
        if parts[1] == "events":
            return [
                {"event": "labeled", "label": {"name": "merge-queue"}, "created_at": f"{self.labels[number]:03}"}
            ]
        if parts[1] == "labels":
            if method == "DELETE":
                self.labels.pop(number)
            else:
                self.labels[number] = len(self.labels) + 1
            return []
        if method == "POST":
            self.comments.setdefault(number, []).append(fields["body"])
        return [{"body": body} for body in self.comments.get(number, [])]

    def answer_git(self, method, parts, query, fields):
        if parts[0] == "matching-refs":
            branch = "/".join(parts[2:])
            found = self.branches.get(branch)
            return [{"ref": f"refs/heads/{branch}", "object": {"sha": found}}] if found else []
        if parts[0] == "commits":
            commit = self.commits[parts[1]]
            return {**commit, "tree": commit["commit"]["tree"]}
        branch = fields["ref"].removeprefix("refs/heads/") if method == "POST" else "/".join(parts[2:])
        self.branches[branch] = fields["sha"]
        return {}

    def answer_commits(self, method, parts, query, fields):
        start = dict(item.split("=") for item in query.split("&"))["sha"]
        found, waiting = [], [self.branches.get(start, start)]
        while waiting:
            sha = waiting.pop(0)
            if self.commits[sha] not in found:
                found.append(self.commits[sha])
                waiting += [parent["sha"] for parent in self.commits[sha]["parents"]]
        return found

    def answer_merges(self, method, parts, query, fields):
        base, head = self.branches[fields["base"]], fields["head"]
        if head in self.conflicts:
            raise RuntimeError("Merge conflict (HTTP 409)")
        sha = f"train{len(self.commits)}"
        self.commit(sha, [base, head], self.tree(base) | self.tree(head), fields["commit_message"])
        self.branches[fields["base"]] = sha
        return {"sha": sha}

    def answer_compare(self, method, parts, query, fields):
        return {"files": [{"filename": "shared.rs"}]}

    def answer_actions(self, method, parts, query, fields):
        if parts[0] == "workflows" and parts[2] == "dispatches":
            if parts[1] == "train.yml":
                self.train_runs.append({"status": "queued", "conclusion": None, "id": len(self.train_runs)})
            else:
                head = self.branches[fields["ref"]]
                self.add_run("train", head, None, f"Plan (train {fields['inputs[base]']})")
            return ""
        if parts[0] == "workflows":
            if parts[1] == "train.yml":
                return {"workflow_runs": self.train_runs[-1:]}
            if parts[1] == "performance.yml":
                sha = query.rsplit("=", 1)[1]
                return {"workflow_runs": [self.performance[sha]] if sha in self.performance else []}
            if "event=workflow_dispatch" in query:
                found = [run for run in self.train_checks() if run["head_sha"] == query.rsplit("=", 1)[1]]
            else:
                found = [run for run in self.runs if run["query"] == query.split("event=")[1]]
            return {"workflow_runs": found[-1:]}
        if parts[0] == "jobs":
            return "error: the reason"
        if parts[2:] == ["cancel"]:
            return ""
        return {"jobs": self.jobs[int(parts[1])]}


def repository():
    return ci_watch.Repository("owner/name")


class TrainTest(unittest.TestCase):
    def setUp(self):
        self.github = FakeGitHub()
        self.output = io.StringIO()
        for patch in (
            mock.patch.object(ci_watch, "github", self.github),
            mock.patch.object(ci_watch.time, "sleep"),
            contextlib.redirect_stdout(self.output),
        ):
            patch.__enter__()
            self.addCleanup(patch.__exit__, None, None, None)

    def build(self):
        merge_train.build(repository())
        for run in self.github.train_runs:
            run.update(status="completed", conclusion="success")

    def waiter(self, number):
        return merge_train.Waiter(repository(), number, self.github.pulls[number]["head"]["sha"])

    def open_pulls(self, *numbers, **options):
        for number in numbers:
            self.github.open_pull(number, **options)

    def test_an_empty_queue_builds_nothing(self):
        self.build()
        self.assertNotIn("merge-train", self.github.branches)
        self.assertEqual(self.github.train_checks(), [])

    def test_one_train_has_everything_that_waits_in_the_order_of_the_labels(self):
        self.open_pulls(2, 1)
        self.build()
        train = merge_train.read_train(repository())
        self.assertEqual(self.github.members(), [2, 1])
        self.assertEqual(train.base, "main0")
        self.assertEqual([member.commit for member in train.members], ["head2", "head1"])
        self.assertEqual(len(self.github.train_checks()), 1)

    def test_a_running_train_is_left_alone_and_new_members_wait(self):
        self.open_pulls(1)
        self.build()
        self.open_pulls(2)
        self.build()
        self.assertIsNone(self.waiter(2).step())
        self.assertEqual(self.github.members(), [1])
        self.assertEqual(len(self.github.train_checks()), 1)
        self.assertEqual(self.github.merged(), [])

    def test_a_green_train_is_merged_in_order(self):
        self.open_pulls(1, 2)
        self.build()
        self.github.end_checks("success")
        self.assertIs(self.waiter(2).step(), ci_watch.Merge.DONE)
        self.assertEqual(self.github.merged_by_api, [1, 2])
        self.assertEqual(self.github.tree(self.github.branches["main"]), {"main0", "change1", "change2"})

    def test_a_member_learns_that_another_waiter_merged_it(self):
        self.open_pulls(1, 2)
        self.build()
        first, second = self.waiter(1), self.waiter(2)
        self.assertIsNone(first.step())
        self.github.end_checks("success")
        second.step()
        self.assertIs(first.step(), ci_watch.Merge.DONE)

    def test_a_red_member_alone_is_taken_out_with_its_log(self):
        self.open_pulls(1)
        self.build()
        self.github.end_checks("failure")
        waiter = self.waiter(1)
        self.assertIsNone(waiter.step())
        self.build()
        self.assertIs(waiter.step(), ci_watch.Merge.REFUSED)
        self.assertNotIn(1, self.github.labels)
        self.assertIn("Clippy", self.output.getvalue())
        self.assertIn("error: the reason", self.output.getvalue())

    def test_a_red_train_is_split_until_the_red_member_is_alone(self):
        self.open_pulls(1, 2, 3, 4)
        self.build()
        self.github.end_checks("failure")
        self.build()
        self.assertEqual(self.github.members(), [1, 2])
        self.github.end_checks("success")
        self.waiter(1).step()
        self.build()
        self.assertEqual(self.github.members(), [3, 4])
        self.github.end_checks("failure")
        self.build()
        self.assertEqual(self.github.members(), [3])
        self.assertEqual(list(self.github.labels), [3, 4])

    def test_acts_at_the_first_failed_job(self):
        self.open_pulls(1, 2)
        self.build()
        run = self.github.train_checks()[-1]
        self.github.jobs[run["id"]].append(self.github.job("Clippy", "failure"))
        self.build()
        self.assertEqual(self.github.members(), [1])

    def test_a_conflict_with_main_takes_the_member_out_and_names_the_files(self):
        self.open_pulls(1, 2)
        self.github.conflicts.add("head1")
        self.build()
        self.assertEqual(self.github.members(), [2])
        self.assertIs(self.waiter(1).step(), ci_watch.Merge.REFUSED)
        self.assertIn("shared.rs", self.output.getvalue())

    def test_a_conflict_with_an_earlier_member_waits_for_the_next_train(self):
        self.open_pulls(1, 2)
        self.github.conflicts.add("head2")
        self.build()
        self.assertEqual(self.github.members(), [1])
        self.assertIn(2, self.github.labels)

    def test_a_cancelled_run_is_started_again(self):
        self.open_pulls(1)
        self.build()
        self.github.end_checks("cancelled")
        self.build()
        self.assertEqual(len(self.github.train_checks()), 2)
        self.assertEqual(self.github.members(), [1])

    def test_a_train_is_built_again_when_main_moved_outside_the_queue(self):
        self.open_pulls(1)
        self.build()
        self.github.end_checks("success")
        self.github.branches["main"] = self.github.commit("other", ["main0"], {"main0", "other"})
        self.assertIsNone(self.waiter(1).step())
        self.assertEqual(self.github.merged(), [])
        self.build()
        self.assertEqual(merge_train.read_train(repository()).base, "other")

    def test_a_member_with_a_new_commit_leaves_the_queue(self):
        self.open_pulls(1, 2)
        self.build()
        waiter = self.waiter(1)
        self.github.pulls[1]["head"]["sha"] = self.github.commit("newer", ["head1"], {"main0", "new"})
        self.assertIs(waiter.step(), ci_watch.Merge.REFUSED)
        self.assertNotIn(1, self.github.labels)
        self.github.end_checks("success")
        self.assertIsNone(self.waiter(2).step())
        self.assertEqual(self.github.merged(), [])

    def test_drafts_and_red_performance_leave_the_queue(self):
        self.open_pulls(1, 2, 3)
        self.github.pulls[1]["draft"] = True
        self.github.performance["head2"] = {
            "status": "completed",
            "conclusion": "failure",
            "html_url": "https://example.com/slow",
        }
        self.build()
        self.assertEqual(self.github.members(), [3])
        self.assertEqual(list(self.github.labels), [3])

    def test_a_half_merged_train_is_resumed(self):
        self.open_pulls(1, 2)
        self.build()
        self.github.end_checks("success")
        repository().write("PUT", "pulls/1/merge", sha="head1")
        self.build()
        self.assertEqual(len(self.github.train_checks()), 1)
        self.assertIs(self.waiter(2).step(), ci_watch.Merge.DONE)
        self.assertEqual(self.github.merged_by_api, [1, 2])

    def test_two_waiters_that_start_together_build_and_merge_once(self):
        self.open_pulls(1, 2)
        first, second = self.waiter(1), self.waiter(2)
        first.step()
        second.step()
        self.assertEqual(len(self.github.train_runs), 1)
        self.build()
        self.build()
        self.assertEqual(len(self.github.train_checks()), 1)
        self.github.end_checks("success")
        first.step()
        second.step()
        self.assertEqual(self.github.merged_by_api, [1, 2])

    def test_another_tree_than_the_tested_one_is_exit_status_4(self):
        self.open_pulls(1, 2)
        self.build()
        self.github.end_checks("success")
        self.github.foreign_change = "foreign"
        self.assertIs(self.waiter(1).step(), ci_watch.Merge.INTO_ANOTHER_MAIN)
        self.assertEqual(self.github.merged_by_api, [1])

    def test_any_other_waiter_goes_on_when_the_one_that_drove_died(self):
        self.open_pulls(1, 2)
        dead, alive = self.waiter(1), self.waiter(2)
        dead.step()
        self.build()
        self.github.end_checks("success")
        self.assertIs(alive.step(), ci_watch.Merge.DONE)

    def test_gives_up_when_the_workflow_that_builds_the_train_keeps_failing(self):
        self.open_pulls(1)
        waiter = self.waiter(1)
        results = []
        for _ in range(5):
            results.append(waiter.step())
            self.github.train_runs[-1].update(status="completed", conclusion="failure")
        self.assertIn(ci_watch.Merge.REFUSED, results)

    def test_twenty_waiters_stay_below_2000_requests_per_hour(self):
        self.open_pulls(*range(1, 21))
        self.build()
        self.github.calls.clear()
        self.waiter(20).step()
        requests = len(self.github.calls)
        self.assertLess(20 * requests * 3600 / merge_train.poll_seconds(20), 2000)
        self.assertLess(3 * requests * 3600 / merge_train.poll_seconds(3), 2000)

    def test_waits_until_merged(self):
        self.open_pulls(1)
        self.build()

        def finish(_):
            self.github.end_checks("success")

        with mock.patch.object(ci_watch.time, "sleep", finish):
            result = merge_train.wait(repository(), 1, "head1")
        self.assertIs(result, ci_watch.Merge.DONE)


if __name__ == "__main__":
    unittest.main()
