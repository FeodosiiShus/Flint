import contextlib
import io
import json
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from script_loader import load_script

ci_watch = load_script("ci-watch")

OLD, NEW = "a" * 40, "b" * 40
MERGE, MAIN = "d" * 40, "e" * 40
PLAN = f"Plan (merge {MERGE})"
FULL, DRAFT = "Checks result", "Draft checks result"
NOW = datetime(2026, 1, 1, 12, 0, tzinfo=timezone.utc)


def job(name, status="completed", conclusion="success", runner=1, minutes_ago=0, steps=1):
    return {
        "id": 7,
        "name": name,
        "status": status,
        "conclusion": conclusion if status == "completed" else None,
        "runner_id": runner,
        "created_at": (NOW - timedelta(minutes=minutes_ago)).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "steps": [{}] * steps,
        "html_url": "https://example.com",
    }


def run(
    status="in_progress",
    conclusion=None,
    attempt=1,
    commit=OLD,
    branch="topic",
    id=1,
    event="pull_request",
):
    return {
        "event": event,
        "id": id,
        "status": status,
        "conclusion": conclusion,
        "run_attempt": attempt,
        "head_sha": commit,
        "head_branch": branch,
        "html_url": f"https://example.com/{id}",
    }


class FakeGitHub:
    """Answers with one snapshot of the run and its jobs after another."""

    def __init__(
        self, snapshots, head=OLD, newest=None, draft=True, mergeable=True, performance=None
    ):
        self.snapshots = snapshots
        self.head = head
        self.newest = newest
        self.draft = draft
        self.mergeable = mergeable
        self.performance = performance
        self.posts = []

    def __call__(self, *arguments):
        path = arguments[-1]
        if "POST" in arguments:
            self.posts.append(path.rsplit("/", 1)[1])
            self.snapshots.pop(0)
            return ""
        current, jobs = self.snapshots[0]
        if "matching-refs" in path:
            references = [{"ref": "refs/heads/topic-2", "object": {"sha": "f" * 40}}]
            if self.head:
                references.append({"ref": "refs/heads/topic", "object": {"sha": self.head}})
            return json.dumps(references)
        if "/commits/" in path:
            # The checks of a pull request that is ready appear a moment later.
            if not self.draft and len(self.snapshots) > 1:
                self.snapshots.pop(0)
            pull = {"number": 5, "state": "open", "draft": self.draft, "head": {"sha": OLD}}
            return json.dumps([pull])
        if path.endswith("/pulls/5"):
            return json.dumps({"mergeable": self.mergeable})
        if "/workflows/" in path:
            if "performance.yml" in path:
                runs = [self.performance] if self.performance else []
            else:
                runs = [self.newest or current]
            return json.dumps({"workflow_runs": runs})
        if "/jobs?" in path:
            if len(self.snapshots) > 1 and current["status"] != "completed":
                self.snapshots.pop(0)
            return json.dumps({"jobs": jobs})
        if path.endswith("/logs"):
            return "error: the reason"
        return json.dumps(current)


def watch(command, github):
    output = io.StringIO()
    with (
        mock.patch.object(ci_watch, "github", github),
        mock.patch.object(ci_watch.time, "sleep"),
        contextlib.redirect_stdout(output),
    ):
        result = command(ci_watch.Repository("owner/name"))
    return result, output.getvalue()


class ChecksTest(unittest.TestCase):
    def test_reports_the_first_failure_while_other_jobs_still_run(self):
        jobs = [job("Clippy", conclusion="failure"), job("Tests", status="in_progress")]
        self.assertEqual(ci_watch.checks_state(run(), jobs), ci_watch.State.FAILED)

    def test_waits_while_nothing_failed(self):
        jobs = [job("Clippy"), job("Tests", status="in_progress")]
        self.assertEqual(ci_watch.checks_state(run(), jobs), ci_watch.State.WAITING)

    def test_passes_only_when_the_whole_run_succeeded(self):
        self.assertEqual(
            ci_watch.checks_state(run("completed", "success"), [job("Clippy")]),
            ci_watch.State.PASSED,
        )
        self.assertEqual(
            ci_watch.checks_state(run("completed", "failure"), [job("Clippy")]),
            ci_watch.State.FAILED,
        )

    def test_a_run_replaced_by_a_newer_push_is_not_a_failure(self):
        jobs = [job("Clippy", conclusion="cancelled"), job("Checks result", conclusion="failure")]
        self.assertEqual(
            ci_watch.checks_state(run("completed", "cancelled"), jobs), ci_watch.State.CANCELLED
        )


class ReportTest(unittest.TestCase):
    def checks(self, snapshots, **options):
        return watch(lambda repository: repository.wait_for_checks(OLD), FakeGitHub(snapshots, **options))

    def build(self, github):
        return watch(lambda repository: repository.wait_for_build(1), github)

    def test_a_pass_names_the_commit_to_merge(self):
        state, output = self.checks([(run(), []), (run("completed", "success"), [job(FULL)])])
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn(
            "Result: passed, commit aaaaaaa (the latest commit of topic), run 1, attempt 1", output
        )
        self.assertIn(f"Next: script/ci-watch merge <pull request> merges commit {OLD}", output)

    def test_a_pass_of_a_draft_does_not_offer_the_merge(self):
        state, output = self.checks([(run("completed", "success"), [job(DRAFT)])])
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn("Result: passed (draft checks only), commit aaaaaaa", output)
        self.assertIn("mark the pull request as ready", output)
        self.assertNotIn("script/ci-watch merge", output)

    def test_waits_for_the_full_checks_of_a_pull_request_that_is_ready(self):
        draft = (run("completed", "success"), [job(DRAFT)])
        full = (run("completed", "success", id=2), [job(FULL)])
        state, output = self.checks([draft, full], draft=False)
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn("Result: passed, commit aaaaaaa (the latest commit of topic), run 2", output)

    def test_follows_the_newer_run_of_the_same_commit(self):
        full = (run("completed", "success", id=2), [job(FULL)])
        state, output = self.checks([(run(), []), full])
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn("run 2, attempt 1", output)

    def test_draft_checks_do_not_pass_when_the_full_ones_never_start(self):
        with mock.patch.object(ci_watch, "RUN_START_TIMEOUT", timedelta(0)):
            state, output = self.checks([(run("completed", "success"), [job(DRAFT)])], draft=False)
        self.assertEqual(state, ci_watch.State.FAILED)
        self.assertIn("no full checks started", output)

    def test_says_at_once_that_a_conflict_keeps_the_checks_from_starting(self):
        draft = (run("completed", "success"), [job(DRAFT)])
        for snapshot, is_draft in (((None, []), True), (draft, False)):
            state, output = self.checks([snapshot], draft=is_draft, mergeable=False)
            self.assertEqual(state, ci_watch.State.FAILED)
            self.assertIn("#5 conflicts with its base", output)
            self.assertIn("Next: merge origin/main into the branch and push", output)

    def test_status_tells_a_turn_from_a_runner(self):
        jobs = [job("Plan"), job("Full checks / Clippy", status="pending", runner=0, steps=0)]
        _, output = watch(lambda repository: repository.show_status("topic"), FakeGitHub([(run(), jobs)]))
        self.assertIn("1 waiting for the turn of this run", output)
        self.assertNotIn("waiting for a runner", output)

    def test_status_names_the_checks_of_a_draft(self):
        github = FakeGitHub([(run("completed", "success"), [job(DRAFT)])])
        _, output = watch(lambda repository: repository.show_status("topic"), github)
        self.assertIn("Checks: passed (draft checks only), commit aaaaaaa", output)

    def test_a_failure_shows_the_log_and_the_next_step(self):
        state, output = self.checks([(run(), [job("Clippy", conclusion="failure")])])
        self.assertEqual(state, ci_watch.State.FAILED)
        self.assertIn("error: the reason", output)
        self.assertIn("Next: fix the cause, push", output)

    def test_checks_does_not_wait_for_performance_and_mentions_it(self):
        performance = run("in_progress", commit=OLD, id=3)
        state, output = self.checks(
            [(run("completed", "success"), [job(FULL)])], performance=performance
        )
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn("Performance: in_progress, https://example.com/3", output)

    def test_a_push_during_the_run_makes_every_result_out_of_date(self):
        jobs = [job("Clippy", conclusion="failure"), job("Checks result", conclusion="failure")]
        for conclusion in ("success", "failure", "cancelled"):
            state, output = self.checks([(run("completed", conclusion), jobs)], head=NEW)
            self.assertEqual(state, ci_watch.State.REPLACED)
            self.assertIn("commit aaaaaaa (OUT OF DATE, topic is now at bbbbbbb)", output)
            self.assertIn("Failed in the replaced run: Clippy.", output)
            self.assertIn(f"script/ci-watch checks --commit {NEW}", output)
            self.assertNotIn("error: the reason", output)

    def test_a_deleted_branch_does_not_replace_its_run(self):
        state, output = self.checks([(run("completed", "success"), [job(FULL)])], head=None)
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertIn("topic no longer exists", output)

    def test_a_run_cancelled_by_hand_is_not_called_replaced(self):
        state, output = self.checks([(run("completed", "cancelled"), [])])
        self.assertEqual(state, ci_watch.State.CANCELLED)
        self.assertIn("cancelled by hand", output)

    def test_a_restarted_build_keeps_its_run_and_says_the_new_attempt(self):
        no_runner = [job("Version"), job("Build", conclusion="cancelled", runner=0, steps=0)]
        github = FakeGitHub(
            [
                (run("completed", "failure"), no_runner),
                (run("completed", "success", attempt=2), [job("Build")]),
            ]
        )
        state, output = self.build(github)
        self.assertEqual(state, ci_watch.State.PASSED)
        self.assertEqual(github.posts, ["rerun-failed-jobs"])
        self.assertIn("Starting attempt 2 of the same run.", output)
        self.assertIn("run 1, attempt 2", output)

    def test_a_build_that_was_cancelled_is_not_started_again(self):
        jobs = [job("Version"), job("Build", conclusion="cancelled", runner=0, steps=0)]
        cancelled = (run("completed", "cancelled"), jobs)
        github = FakeGitHub([cancelled])
        self.assertEqual(self.build(github)[0], ci_watch.State.CANCELLED)
        self.assertEqual(github.posts, [])

        github = FakeGitHub([cancelled], head=NEW, newest=run(commit=NEW, id=2))
        state, output = self.build(github)
        self.assertEqual(state, ci_watch.State.REPLACED)
        self.assertEqual(github.posts, [])
        self.assertIn("script/ci-watch build --run 2", output)

    def test_status_says_whether_a_run_is_out_of_date(self):
        waiting = job("Tests", status="queued", runner=0, steps=0)
        github = FakeGitHub([(run(), [job("Clippy", conclusion="failure"), waiting])], head=NEW)
        _, output = watch(lambda repository: repository.show_status("topic"), github)
        self.assertIn("topic is at bbbbbbb on GitHub.", output)
        self.assertIn("Checks: failed, commit aaaaaaa (OUT OF DATE, topic is now at bbbbbbb)", output)
        self.assertIn("failed: Clippy; 0 passed; 0 running; 1 waiting for a runner", output)


class MergeTest(unittest.TestCase):
    def merge(self, *runs, state="open", draft=False, base="main", jobs=(job(PLAN), job(FULL)), **main):
        """`main` has the main that was tested, the current ones, and what has to be repeated."""
        tested = main.get("tested", MAIN)
        current = list(main.get("current", [MAIN]))
        self.compared = []

        def repeat(*commits):
            self.compared.append(commits)
            answer = main.get("repeat", [])
            if isinstance(answer, Exception):
                raise answer
            return answer

        pull = {
            "state": state,
            "draft": draft,
            "base": {"ref": base},
            "head": {"sha": NEW, "ref": "topic"},
        }
        merges = []
        self.joined, self.waited = [], []

        def wait(repository, number, commit):
            self.waited.append((number, commit))
            return ci_watch.Merge.REFUSED

        def github(*arguments):
            path = next(argument for argument in arguments if argument.startswith("repos/"))
            if path.endswith("/issues/5/labels"):
                self.joined.append(arguments)
                return "[]"
            if path.endswith("/pulls?state=open&per_page=100"):
                return json.dumps(main.get("queue", []))
            if path.endswith("/files?per_page=100"):
                return json.dumps([{"filename": name} for name in main.get("files", ["a.rs"])])
            if path.endswith("/merge"):
                merges.append(arguments)
                return json.dumps({"sha": "c" * 40})
            if path.endswith(f"/git/commits/{MERGE}"):
                parents = [{"sha": tested}, {"sha": main.get("head", NEW)}]
                return json.dumps({"parents": parents})
            if path.endswith(f"/git/commits/{'c' * 40}"):
                parents = [{"sha": main.get("onto", current[0])}, {"sha": NEW}]
                return json.dumps({"parents": parents})
            if "matching-refs" in path:
                commit = current.pop(0) if len(current) > 1 else current[0]
                return json.dumps([{"ref": "refs/heads/main", "object": {"sha": commit}}])
            if "/pulls/" in path:
                return json.dumps(pull)
            if "/jobs?" in path:
                self.assertIn("filter=latest", path)
                measured = "/runs/2/" in path
                return json.dumps({"jobs": main["performance_jobs"] if measured else list(jobs)})
            self.assertIn(f"head_sha={NEW}", path)
            self.assertIn("event=pull_request", path)
            if "performance.yml" in path:
                if merges and main.get("performance_is_unreachable"):
                    raise RuntimeError("no answer")
                performance = main.get("performance")
                found = [performance] if performance else []
            else:
                found = [run_ for run_ in runs if run_["event"] == "pull_request"]
            return json.dumps({"workflow_runs": found})

        with (
            mock.patch.object(ci_watch, "checks_to_repeat", repeat),
            mock.patch.object(ci_watch.merge_train, "wait", wait),
        ):
            self.result, output = watch(lambda repository: repository.merge(5), github)
        self.assertEqual(self.result is ci_watch.Merge.REFUSED, not merges)
        return bool(merges), merges, output

    def test_merges_exactly_the_commit_whose_checks_passed(self):
        merged, merges, output = self.merge(run("completed", "success", commit=NEW))
        self.assertTrue(merged)
        self.assertEqual(len(merges), 1)
        self.assertIn(f"sha={NEW}", merges[0])
        self.assertIn("merged #5", output)
        self.assertNotIn("WARNING", output)
        self.assertEqual(self.result.value, 0)

    def test_never_merges_without_green_checks_of_the_latest_commit(self):
        for run_ in (
            None,
            run("queued"),
            run("in_progress"),
            run("completed", "failure"),
            run("completed", "cancelled"),
        ):
            merged, merges, output = self.merge(*([run_] if run_ else []))
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("not merged", output)

    def test_never_merges_after_a_run_without_the_full_result(self):
        green = run("completed", "success", commit=NEW)
        for jobs in (
            [],
            [job("Plan"), job(DRAFT)],
            [job(DRAFT), job(FULL, conclusion="skipped")],
            [job(FULL, conclusion="cancelled")],
            [job(FULL, status="queued")],
        ):
            merged, merges, output = self.merge(green, jobs=jobs)
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("only the draft checks ran", output)

    def test_an_older_green_run_does_not_replace_the_newest_one(self):
        green = run("completed", "success", commit=NEW)
        for newest in (
            run("queued", commit=NEW, id=2),
            run("in_progress", commit=NEW, id=2),
            run("completed", "cancelled", commit=NEW, id=2),
            run("completed", "failure", commit=NEW, id=2),
        ):
            merged, merges, output = self.merge(newest, green)
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("are not green", output)

    def test_names_the_checks_that_the_current_main_makes_necessary_again(self):
        green = run("completed", "success", commit=NEW)
        merged, merges, output = self.merge(green, tested=OLD, repeat=["clippy", "tests of ui"])
        self.assertFalse(merged)
        self.assertEqual(merges, [])
        self.assertEqual(self.compared, [(OLD, NEW, MAIN)])
        self.assertIn("joins the merge queue", output)
        self.assertIn("To repeat: clippy, tests of ui", output)
        self.assertEqual(self.waited, [(5, NEW)])
        self.assertIn("labels[]=merge-queue", self.joined[0])

    def test_waits_behind_those_that_are_queued_already(self):
        green = run("completed", "success", commit=NEW)
        queued = [{"number": 8, "labels": [{"name": "merge-queue"}]}]
        merged, _, output = self.merge(green, queue=queued)
        self.assertFalse(merged)
        self.assertIn("others wait in the queue", output)
        self.assertEqual(self.waited, [(5, NEW)])

    def test_a_change_of_a_workflow_can_not_be_part_of_a_train(self):
        green = run("completed", "success", commit=NEW)
        merged, _, output = self.merge(
            green, tested=OLD, repeat=["clippy"], files=[".github/workflows/checks.yml"]
        )
        self.assertFalse(merged)
        self.assertEqual(self.waited, [])
        self.assertIn("Merge origin/main into the branch", output)

    def test_merges_when_main_moved_without_changing_an_input(self):
        green = run("completed", "success", commit=NEW)
        merged, merges, _ = self.merge(green, tested=OLD)
        self.assertTrue(merged)
        self.assertEqual(len(merges), 1)

    def test_refuses_to_merge_when_the_performance_workflow_failed(self):
        green = run("completed", "success", commit=NEW)
        performance = run("completed", "failure", commit=NEW, id=2)
        merged, merges, output = self.merge(green, performance=performance)
        self.assertFalse(merged)
        self.assertEqual(merges, [])
        self.assertIn("not merged", output)
        self.assertIn(performance["html_url"], output)
        self.assertIn("Fix the slowdown", output)
        self.assertIn("slower on purpose", output)
        self.assertIn("what the user decided", output)
        self.assertEqual(self.result, ci_watch.Merge.REFUSED)

    def test_merges_when_performance_is_not_known_yet_and_says_so(self):
        green = run("completed", "success", commit=NEW)
        cases = (
            ("running", run("in_progress", commit=NEW, id=2)),
            ("queued", run("queued", commit=NEW, id=2)),
            ("cancelled", run("completed", "cancelled", commit=NEW, id=2)),
            ("missing", None),
        )
        unfinished = [job("Memory and redraws"), job("Performance (editor)", status="in_progress")]
        for name, performance in cases:
            with self.subTest(name):
                merged, merges, output = self.merge(
                    green, performance=performance, performance_jobs=unfinished
                )
                self.assertTrue(merged)
                self.assertEqual(len(merges), 1)
                self.assertIn("Performance is not known yet", output)
                self.assertIn("afterwards", output)
                if performance:
                    self.assertIn(performance["html_url"], output)

    def test_refuses_to_merge_when_one_measurement_failed_and_another_still_runs(self):
        green = run("completed", "success", commit=NEW)
        performance = run("in_progress", commit=NEW, id=2)
        merged, merges, output = self.merge(
            green,
            performance=performance,
            performance_jobs=[
                job("Memory and redraws", conclusion="failure"),
                job("Performance (editor)", status="in_progress"),
            ],
        )
        self.assertFalse(merged)
        self.assertEqual(merges, [])
        self.assertIn(performance["html_url"], output)

    def test_an_unknown_performance_after_the_merge_hides_no_other_main(self):
        green = run("completed", "success", commit=NEW)
        merged, _, output = self.merge(green, onto="d" * 40, performance_is_unreachable=True)
        self.assertTrue(merged)
        self.assertIn("WARNING", output)
        self.assertIn("Performance is not known yet", output)
        self.assertEqual(self.result, ci_watch.Merge.INTO_ANOTHER_MAIN)

    def test_merges_without_a_performance_warning_when_performance_passed(self):
        green = run("completed", "success", commit=NEW)
        merged, _, output = self.merge(
            green, performance=run("completed", "success", commit=NEW, id=2)
        )
        self.assertTrue(merged)
        self.assertNotIn("Performance is not known yet", output)

    def test_never_merges_when_the_inputs_can_not_be_compared(self):
        green = run("completed", "success", commit=NEW)
        failed_fetch = ci_watch.subprocess.CalledProcessError(1, "git", stderr="no such commit")
        for error in (RuntimeError("conflict"), ValueError("no JSON"), OSError("gone"), failed_fetch):
            merged, merges, output = self.merge(green, repeat=error)
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("can't be compared", output)
            self.assertEqual(self.waited, [(5, NEW)])

    def test_compares_again_when_main_moves_before_the_merge(self):
        green = run("completed", "success", commit=NEW)
        merged, _, _ = self.merge(green, current=[OLD, MAIN])
        self.assertTrue(merged)
        self.assertEqual(self.compared, [(MAIN, NEW, OLD), (MAIN, NEW, MAIN)])

        merged, merges, output = self.merge(green, current=[OLD, MAIN] * 9)
        self.assertFalse(merged)
        self.assertEqual(merges, [])
        self.assertIn("main keeps moving", output)

    def test_warns_when_the_merge_went_into_another_main(self):
        green = run("completed", "success", commit=NEW)
        merged, _, output = self.merge(green, onto=OLD)
        self.assertTrue(merged)
        self.assertIn(f"WARNING: this was merged into main at {OLD}", output)
        self.assertIn("stop merging", output)
        self.assertNotIn(self.result.value, (0, 1))

    def test_never_merges_when_the_run_does_not_say_what_it_tested(self):
        green = run("completed", "success", commit=NEW)
        for options in ({"jobs": [job("Plan"), job(FULL)]}, {"head": OLD}):
            merged, merges, output = self.merge(green, **options)
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("don't say which main they tested", output)

    def test_a_run_started_by_hand_does_not_allow_a_merge(self):
        by_hand = run("completed", "success", commit=NEW, event="workflow_dispatch")
        merged, merges, output = self.merge(by_hand)
        self.assertFalse(merged)
        self.assertEqual(merges, [])
        self.assertIn("no checks ran", output)

    def test_a_partial_rerun_counts_only_once_its_result_is_there(self):
        repeated = [job(PLAN), job("Clippy"), job("Tests (editor)")]
        running = run("in_progress", attempt=2, commit=NEW)
        self.assertFalse(self.merge(running, jobs=[*repeated, job(FULL)])[0])
        finished = run("completed", "success", attempt=2, commit=NEW)
        self.assertFalse(self.merge(finished, jobs=repeated)[0])
        self.assertTrue(self.merge(finished, jobs=[*repeated, job(FULL)])[0])

    def test_never_merges_a_closed_pull_request_a_draft_or_another_base(self):
        green = run("completed", "success", commit=NEW)
        for options in ({"state": "closed"}, {"draft": True}, {"base": "release"}):
            merged, merges, output = self.merge(green, **options)
            self.assertFalse(merged)
            self.assertEqual(merges, [])
            self.assertIn("not merged", output)


class ComparisonTest(unittest.TestCase):
    def repeat(self, planner_on_main):
        def git(*arguments):
            return planner_on_main if arguments[0] == "show" else ""

        answer = mock.Mock(returncode=0, stdout='["clippy"]', stderr="")
        with (
            mock.patch.object(ci_watch, "git", git),
            mock.patch.object(ci_watch.subprocess, "run", return_value=answer) as run_planner,
        ):
            try:
                return ci_watch.checks_to_repeat(OLD, NEW, MAIN), run_planner
            except RuntimeError as error:
                return str(error), run_planner

    def test_compares_with_the_planner_of_main(self):
        planner = (Path(ci_watch.__file__).with_name("ci-plan")).read_text(encoding="utf-8")
        repeat, run_planner = self.repeat(planner.strip())
        self.assertEqual(repeat, ["clippy"])
        self.assertEqual(
            run_planner.call_args.args[0][1:],
            ["repeat", "--tested-base", OLD, "--head", NEW, "--base", MAIN],
        )

    def test_refuses_to_compare_with_another_planner(self):
        error, run_planner = self.repeat("an older planner")
        self.assertIn("not the one of main", error)
        run_planner.assert_not_called()

    def test_nothing_is_compared_when_main_has_not_moved(self):
        self.assertEqual(ci_watch.checks_to_repeat(MAIN, NEW, MAIN), [])


class BuildTest(unittest.TestCase):
    def state(self, run_, jobs):
        return ci_watch.build_state(run_, jobs)

    def test_leaves_giving_up_on_a_runner_to_github(self):
        jobs = [job("Version"), job("Build", status="queued", runner=0, minutes_ago=20, steps=0)]
        self.assertEqual(self.state(run("queued"), jobs), ci_watch.State.WAITING)

    def test_restarts_when_github_gave_up_on_finding_a_runner(self):
        for conclusion in ("failure", "cancelled"):
            jobs = [job("Version"), job("Build", conclusion=conclusion, runner=0, steps=0)]
            self.assertEqual(
                self.state(run("completed", "failure"), jobs), ci_watch.State.NO_RUNNER
            )

    def test_a_failed_build_is_not_restarted(self):
        jobs = [job("Version"), job("Build", conclusion="failure"), job("Release", conclusion="skipped", runner=0, steps=0)]
        self.assertEqual(self.state(run("completed", "failure"), jobs), ci_watch.State.FAILED)

    def test_a_published_build_passes(self):
        self.assertEqual(
            self.state(run("completed", "success"), [job("Build")]), ci_watch.State.PASSED
        )


class CallsToGitHubTest(unittest.TestCase):
    REFUSAL = (
        "the response contains terminal escape sequences; "
        "pass --allow-escape-sequences to output it anyway"
    )

    def call(self, *answers):
        with mock.patch.object(ci_watch.subprocess, "run", side_effect=answers) as run:
            try:
                return ci_watch.github("jobs/7/logs"), [call.args[0] for call in run.call_args_list]
            except RuntimeError as error:
                return error, [call.args[0] for call in run.call_args_list]

    def test_reads_a_log_with_colors_that_gh_holds_back(self):
        answer, commands = self.call(
            mock.Mock(returncode=1, stdout="", stderr=self.REFUSAL),
            mock.Mock(returncode=0, stdout="\x1b[31merror: the reason\x1b[0m", stderr=""),
        )
        self.assertEqual(answer, "\x1b[31merror: the reason\x1b[0m")
        self.assertEqual(
            commands,
            [
                ["gh", "api", "jobs/7/logs"],
                ["gh", "api", "--allow-escape-sequences", "jobs/7/logs"],
            ],
        )

    def test_does_not_pass_the_option_to_a_gh_that_needs_none(self):
        answer, commands = self.call(mock.Mock(returncode=0, stdout="log", stderr=""))
        self.assertEqual(answer, "log")
        self.assertEqual(commands, [["gh", "api", "jobs/7/logs"]])

    def test_reports_any_other_error(self):
        answer, commands = self.call(mock.Mock(returncode=1, stdout="", stderr="HTTP 404"))
        self.assertEqual(str(answer), "HTTP 404")
        self.assertEqual(len(commands), 1)


class ExcerptTest(unittest.TestCase):
    def test_takes_out_everything_a_terminal_would_act_on(self):
        log = "\x1b[1;31merror: \x1b]0;a title\x07the\x1b[2K \x1b]8;;https://example.com\x1b\\reason\x1b[0m\x1b"
        self.assertEqual(ci_watch.failure_excerpt(log), "error: the reason")

    def test_prefers_the_failure_summary(self):
        log = "\n".join(
            [
                "2026-01-01T00:00:00.0000000Z noise",
                "2026-01-01T00:00:01.0000000Z === Failure summary (Tests) ===",
                "2026-01-01T00:00:02.0000000Z --- engine::starts",
                "2026-01-01T00:00:03.0000000Z Total failing tests reported: 1",
                "2026-01-01T00:00:04.0000000Z cleanup",
            ]
        )
        excerpt = ci_watch.failure_excerpt(log)
        self.assertIn("--- engine::starts", excerpt)
        self.assertNotIn("noise", excerpt)
        self.assertNotIn("cleanup", excerpt)

    def test_shows_compiler_errors_without_the_noise_after_them(self):
        lines = ["compiling"] * 300 + ["\x1b[31merror[E0425]\x1b[0m: cannot find value", "  --> src/a.rs:1:1"]
        lines += ["##[error]Process completed with exit code 101."] + ["cleanup"] * 200
        excerpt = ci_watch.failure_excerpt("\n".join(f"2026-01-01T00:00:00.0000000Z {line}" for line in lines))
        self.assertIn("error[E0425]: cannot find value", excerpt)
        self.assertIn("src/a.rs:1:1", excerpt)
        self.assertNotIn("cleanup", excerpt)

    def test_leaves_out_the_tests_that_passed(self):
        lines = ["        FAIL [   1.0s] (1/300) engine starts", "     engine: no fuel"]
        lines += [f"        \x1b[32mPASS\x1b[0m [   0.1s] ({index}/300) engine other" for index in range(2, 301)]
        lines += ["error: test run failed", "##[error]Process completed with exit code 100."]
        excerpt = ci_watch.failure_excerpt("\n".join(lines))
        self.assertIn("engine: no fuel", excerpt)
        self.assertNotIn("PASS", excerpt)


if __name__ == "__main__":
    unittest.main()
