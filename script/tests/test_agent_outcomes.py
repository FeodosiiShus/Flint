import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-outcomes"
# Answers of GitHub about the runs of "Agent task" created on 2026-12-31 from 14:38 to 19:29 UTC, shortened.
RECORDED = json.loads((Path(__file__).parent / "fixtures" / "agent_outcomes.json").read_text())

FAKE_GH = """#!/usr/bin/env python3
import json, os, re, sys
arguments = sys.argv[1:]
with open(os.environ["FAKE_GH"]) as file:
    scenario = json.load(file)
call = " ".join(arguments)
if scenario.get("broken") and scenario["broken"] in call:
    print("HTTP 502: Bad Gateway", file=sys.stderr)
    sys.exit(1)
if arguments[:2] == ["run", "list"] and "checks.yml" in arguments:
    print(json.dumps(scenario.get("checks", {}).get(arguments[arguments.index("--branch") + 1], [])))
elif arguments[:2] == ["run", "list"]:
    print(json.dumps(scenario["runs"]))
elif arguments[:2] == ["pr", "list"]:
    print(json.dumps(scenario["pulls"]))
elif "/jobs?" in call:
    jobs = scenario["jobs"].get(re.search("runs/([0-9]+)/", call)[1], [])
    # As GitHub: only the last attempt of each job, unless all are asked for.
    if "filter=all" not in call:
        jobs = [job for job in jobs if job["run_attempt"] == max(other["run_attempt"] for other in jobs)]
    page = {"jobs": jobs}
    print(json.dumps([page] if "--slurp" in arguments else page))
elif "/annotations" in call:
    print(json.dumps(scenario["annotations"].get(re.search("check-runs/([0-9]+)/", call)[1], [])))
else:
    sys.exit(f"Unexpected call: {call}")
"""


def run(number, title, conclusion="success", created="2026-12-31T19:00:00Z"):
    return {"attempt": 1, "conclusion": conclusion, "createdAt": created, "databaseId": number, "displayTitle": title,
            "headSha": "f" * 40, "status": "completed", "url": f"https://github.com/o/r/actions/runs/{number}"}


class Reports(unittest.TestCase):
    def outcomes(self, *options, until="2026-12-31T20:30:00Z", **changes):
        with tempfile.TemporaryDirectory() as folder:
            gh = Path(folder) / "gh"
            gh.write_text(FAKE_GH)
            gh.chmod(0o755)
            scenario = Path(folder) / "scenario"
            scenario.write_text(json.dumps(RECORDED | changes))
            environment = os.environ | {"PATH": f"{folder}{os.pathsep}{os.environ['PATH']}", "FAKE_GH": str(scenario)}
            window = ["--from", "2026-12-31T14:38:00Z", "--to", "2026-12-31T19:29:59Z", "--until", until]
            return subprocess.run(["python3", "-B", str(SCRIPT), *window, *options], env=environment, capture_output=True, text=True)

    def report(self, *options, **changes):
        finished = self.outcomes(*options, **changes)
        self.assertEqual(finished.returncode, 0, finished.stderr)
        return finished.stdout


class AgentOutcomesTests(Reports):
    def rows(self, report):
        """The table by issue: attempts, result, and the whole row."""
        cells = [[cell.strip() for cell in line.split("|")[1:-1]] for line in report.splitlines() if line.startswith("| #")]
        return {cell[0]: (int(cell[1]), cell[5], " | ".join(cell)) for cell in cells}

    def test_recorded_window(self):
        report = self.report()
        rows = self.rows(report)
        self.assertIn("**6 of 8 issues merged**, 11 attempts", report)
        self.assertEqual(
            {issue: row[:2] for issue, row in rows.items()},
            {"#273": (1, "merged"), "#581": (3, "not merged"), "#584": (1, "not merged"), "#749": (2, "merged"),
             "#751": (1, "merged"), "#752": (1, "merged"), "#753": (1, "merged"), "#758": (1, "merged")},
        )
        # The pull request says which run passed, its branch which run began it.
        self.assertIn("#754: body names 52988642063, branch of 52983451870", rows["#749"][2])
        self.assertIn("#733: body names 52983451930", rows["#751"][2])
        self.assertIn("cb01975583", rows["#749"][2])
        self.assertIn("23efc21efd", rows["#749"][2])
        self.assertIn("still running at the end of the observation", rows["#581"][2])
        self.assertIn("Artifact not found", rows["#584"][2])
        cancelled = report.split("## Cancelled")[1].split("##")[0]
        for number in ("52995182260", "52988459054", "52985235657"):
            self.assertIn(number, cancelled)
        self.assertIn("Trial of the review: review-2", report.split("## Trials")[1].split("##")[0])

    def test_merge_after_the_observation_does_not_count(self):
        report = self.report(until="2026-12-31T16:00:00Z")
        attempts, result, row = self.rows(report)["#749"]
        self.assertEqual((attempts, result), (2, "not merged"))
        self.assertIn("#754 merged after the observation", row)
        # The run that was cancelled later was still running then.
        self.assertEqual(self.rows(report)["#584"][0], 1)

    def test_unmerged_pull_request_is_no_merge(self):
        for state in ("CLOSED", "OPEN"):
            with self.subTest(state=state):
                pulls = [pull | {"mergedAt": None, "state": state} if pull["number"] == 762 else pull
                         for pull in RECORDED["pulls"]]
                _, result, row = self.rows(self.report(pulls=pulls))["#273"]
                self.assertEqual(result, "not merged")
                self.assertIn(f"#762 not merged, now {state.lower()}", row)

    def test_runs_outside_the_window_are_left_out(self):
        outside = [run(5, "Agent task: 901", created="2026-12-31T14:37:59Z"),
                   run(6, "Agent task: 902", created="2026-12-31T19:30:00Z")]
        report = self.report(runs=RECORDED["runs"] + outside)
        self.assertIn("**6 of 8 issues merged**, 11 attempts", report)
        self.assertNotIn("Agent task: 90", report)
        self.assertNotIn("#90", report)

    def test_closed_issue_and_green_run_are_no_merge(self):
        pulls = [pull for pull in RECORDED["pulls"] if pull["number"] != 762]
        _, result, row = self.rows(self.report(pulls=pulls))["#273"]
        self.assertEqual(result, "not merged")
        self.assertIn("no pull request names this run", row)

    def test_rerun_is_another_attempt_of_the_same_issue(self):
        jobs = RECORDED["jobs"]["53011004652"]
        # Jobs that were not run again can show up in the later attempt with their old times.
        matrix = RECORDED["jobs"]["53025427115"]
        repeated = [job | {"run_attempt": 2, "id": job["id"] + 1} for job in matrix if job["name"].startswith("issue-752 ")]
        again = [job | {"run_attempt": 2, "id": job["id"] + 2, "started_at": "2026-12-31T20:28:30Z",
                        "completed_at": "2026-12-31T20:29:00Z"} for job in jobs if job["name"].endswith("Merge")]
        both = {"53011004652": jobs + again, "53025427115": matrix + repeated}
        rows = self.rows(self.report(jobs=RECORDED["jobs"] | both))
        self.assertEqual(rows["#584"][:2], (2, "not merged"))
        self.assertEqual(rows["#752"][0], 1)
        self.assertIn("52997817414", rows["#581"][2])

    def test_a_round_that_was_retried_within_a_run_is_no_new_attempt(self):
        names = ("Plan", "issue-901 / Look for a merge", "issue-901 / Round 1 / Write the code", "issue-901 / Round 1 / What next",
                 "issue-901 / Round 1b / Write the code", "issue-901 / Round 1b / What next")
        jobs = [{"id": 80 + place, "name": name, "conclusion": "failure" if name.endswith("Write the code") else "success",
                 "run_attempt": 1, "steps": [], "started_at": "2026-12-31T19:00:00Z",
                 "completed_at": "2026-12-31T19:10:00Z"} for place, name in enumerate(names)]
        annotations = RECORDED["annotations"] | {
            str(job["id"]): [{"annotation_level": "failure", "message": "The hosted runner lost communication with the server."}]
            for job in jobs if job["conclusion"] == "failure"}
        report = self.report(runs=RECORDED["runs"] + [run(7, "Agent task: 901", "failure")],
                             jobs=RECORDED["jobs"] | {"7": jobs}, annotations=annotations)
        attempts, result, row = self.rows(report)["#901"]
        self.assertEqual((attempts, result), (1, "not merged"))
        self.assertEqual(row.count("lost communication"), 2)

    def test_one_session_for_several_issues_is_an_attempt_at_each(self):
        # Older revisions gave several issues to one session, so no job is named after an issue.
        names = ("Plan", "issues-901-902 / Write the code", "issues-901-902 / Open a draft pull request")
        jobs = [{"id": 70 + place, "name": name, "conclusion": "success", "run_attempt": 1, "steps": [],
                 "started_at": "2026-12-31T19:00:00Z", "completed_at": "2026-12-31T19:10:00Z"} for place, name in enumerate(names)]
        report = self.report(runs=RECORDED["runs"] + [run(7, "Agent task: issues-901-902")], jobs=RECORDED["jobs"] | {"7": jobs})
        rows = self.rows(report)
        self.assertEqual([rows["#901"][:2], rows["#902"][:2]], [(1, "not merged")] * 2)

    def test_work_without_an_issue_is_not_in_the_rate(self):
        runs = RECORDED["runs"] + [run(1, "Agent task: pr-740"), run(2, "Trial of the merge: 743"), run(3, "Agent task: watch-silence 🙂"), run(4, "Agent task: 999", "cancelled")]
        report = self.report(runs=runs)
        self.assertIn("**6 of 8 issues merged**, 11 attempts", report)
        self.assertIn("pr-740", report.split("## Pull requests only")[1].split("##")[0])
        self.assertIn("Trial of the merge: 743", report.split("## Trials")[1].split("##")[0])
        self.assertIn("watch-silence 🙂", report.split("## No issue known")[1].split("##")[0])
        self.assertIn("Agent task: 999", report.split("## No job of a task ran")[1])

    def test_runs_that_picked_up_issues_by_themselves_count(self):
        def job(number, name, conclusion="success"):
            return {"id": number, "name": name, "conclusion": conclusion, "run_attempt": 1, "steps": [],
                    "started_at": "2026-12-31T19:00:00Z", "completed_at": "2026-12-31T19:10:00Z"}

        swept = [job(60, "Pick up"), job(61, "Plan"), job(62, "issue-901 / Look for a merge"),
                 job(63, "issue-902 / Look for a merge")]
        labeled = [job(64, "Pick up"), job(65, "Plan"), job(66, "issue-903 / Look for a merge")]
        waiting = [job(67, "Pick up"), job(68, "Plan", "skipped")]
        report = self.report(
            runs=RECORDED["runs"] + [
                run(7, "Agent task: pickup"), run(8, "Agent task: 903"), run(9, "Agent task: 904"),
                run(10, "Agent task: label bug", "skipped")],
            jobs=RECORDED["jobs"] | {"7": swept, "8": labeled, "9": waiting})
        rows = self.rows(report)
        self.assertEqual([rows[issue][0] for issue in ("#901", "#902", "#903")], [1, 1, 1])
        self.assertNotIn("#904", rows)
        self.assertIn("Agent task: 904", report.split("## No job of a task ran")[1])
        self.assertNotIn("label bug", report)

    def test_a_sweep_counts_each_of_its_issues_whoever_has_a_pull_request(self):
        def job(number, name, conclusion="success", started="2026-12-31T19:00:00Z", attempt=1):
            return {"id": number, "name": name, "conclusion": conclusion, "run_attempt": attempt, "started_at": started,
                    "completed_at": started.replace(":00Z", ":30Z"), "steps": [{"name": "Write, review and fix 🙂", "conclusion": conclusion}]}

        merged = [job(61, "Plan"), job(62, "issue-901 / Look for a merge"), job(63, "issue-901 / Merge")]
        failed = [job(64, "issue-902 / Look for a merge"), job(65, "issue-902 / Round 1 / Write the code", "failure")]
        # A re-run of the other job repeats this one with its old times.
        repeated = [one | {"id": one["id"] + 20, "run_attempt": 2} for one in merged[1:]]
        late = [job(90, "issue-902 / Round 1 / Write the code", "failure", "2026-12-31T20:31:00Z", 2)]
        pull = {"number": 950, "state": "MERGED", "mergedAt": "2026-12-31T19:20:00Z", "headRefName": "agent/issue-901-7",
                "body": "", "closingIssuesReferences": [{"number": 901}]}
        # It closes an issue that no job of the sweep had.
        other = pull | {"number": 951, "closingIssuesReferences": [{"number": 901}, {"number": 903}]}
        again = {"8": [job(70, "Plan"), job(71, "issue-902 / Round 1 / Write the code", "failure")]}
        cancelled = [failed[0], failed[1] | {"conclusion": "cancelled"}]
        cases = [
            ("as they come", merged + failed, [pull], {}, {"#901": (1, "merged"), "#902": (1, "not merged")}),
            ("the other way round", failed[::-1] + merged[::-1], [pull], {}, {"#901": (1, "merged"), "#902": (1, "not merged")}),
            ("repeated and too late", merged + failed + repeated + late, [pull], {}, {"#901": (1, "merged"), "#902": (1, "not merged")}),
            ("one of them ran once more", merged + failed, [pull], again, {"#901": (1, "merged"), "#902": (2, "not merged")}),
            ("one without a job", merged, [other], {}, {"#901": (1, "merged")}),
            ("one was cancelled", merged + cancelled, [pull], {}, {"#901": (1, "merged")}),
        ]
        for name, jobs, pulls, more, expected in cases:
            with self.subTest(name):
                runs = [run(7, "Agent task: pickup", "failure"), *[run(int(number), "Agent task: 902", "failure") for number in more]]
                report = self.report(runs=runs, pulls=pulls, jobs={"7": jobs} | more)
                rows = self.rows(report)
                self.assertEqual({issue: row[:2] for issue, row in rows.items()}, expected)
                attempts = sum(row[0] for row in expected.values())
                self.assertIn(f"**1 of {len(expected)} issues merged**, {attempts} attempts", report)
                if "#902" in rows:
                    self.assertIn("Round 1 / Write the code: Write, review and fix 🙂", rows["#902"][2])
                self.assertEqual("#902" in report.partition("## Cancelled")[2], name == "one was cancelled")

    def test_a_change_that_waits_for_a_person_is_told_from_one_that_failed(self):
        def job(number, name, conclusion="success"):
            return {"id": number, "name": f"issue-901 / {name}", "conclusion": conclusion, "run_attempt": 1, "steps": [],
                    "started_at": "2026-12-31T19:00:00Z", "completed_at": "2026-12-31T19:10:00Z"}

        policy = "Human review required: https://github.com/o/r/pull/950 touches files that check or build the code 🙂."
        # What the script said before it had these words.
        older = "The change isn't merged: it touches files that check or build the code. Somebody has to read it."
        pull = {"number": 950, "state": "OPEN", "mergedAt": None, "headRefName": "agent/issue-901-7", "body": "",
                "closingIssuesReferences": [{"number": 901}]}
        by_hand = pull | {"state": "MERGED", "mergedAt": "2026-12-31T19:40:00Z"}
        later = pull | {"state": "MERGED", "mergedAt": "2026-12-31T20:31:00Z"}
        waits, opened = "waits for a person", "only a pull request was asked for"
        cases = [
            ("it waits", "Merge", policy, pull, "not merged", waits),
            ("it waits after a retry", "Merge again", policy, pull, "not merged", waits),
            ("an older run", "Merge", older, pull, "not merged", waits),
            ("somebody merged it", "Merge", policy, by_hand, "merged", waits),
            ("somebody merged it later", "Merge", policy, later, "not merged", waits),
            ("a merge that GitHub refused", "Merge", "Pull request is not mergeable", pull, "not merged", "Pull request is not mergeable"),
            ("a lost runner", "Merge", "The hosted runner lost communication", pull, "not merged", "lost communication"),
            ("no proof", "Merge", "No proof of the bug fix", None, "not merged", "No proof of the bug fix"),
            ("no round passed", "Merge", "Nothing to merge.", None, "not merged", "Nothing to merge."),
            ("without a merge", "Merge", None, pull, "not merged", opened),
        ]
        for name, title, message, linked, result, reason in cases:
            with self.subTest(name):
                jobs = [job(62, "Round 1 / Write the code"), job(63, title, "failure" if message else "success")]
                notes = {"63": [{"annotation_level": "failure", "message": "Process completed with exit code 1."},
                                {"annotation_level": "failure", "message": message}]} if message else {}
                report = self.report(runs=[run(7, "Agent task: 901", "failure" if message else "success")],
                                     pulls=[linked] if linked else [], jobs={"7": jobs}, annotations=notes)
                attempts, found, row = self.rows(report)["#901"]
                self.assertEqual((attempts, found), (1, result))
                self.assertIn(reason, row)
                for other in {waits, opened} - {reason}:
                    self.assertNotIn(other, row)
                self.assertIn(f"**{int(result == 'merged')} of 1 issues merged**", report)

    def test_a_round_that_did_not_pass_gives_the_reason_instead_of_the_empty_merge(self):
        def job(number, name, conclusion="success", failed=None):
            steps = [{"name": failed, "conclusion": "failure"}] if failed else []
            return {"id": number, "name": f"issue-901 / {name}", "conclusion": conclusion, "run_attempt": 1, "steps": steps,
                    "started_at": "2026-12-31T19:00:00Z", "completed_at": "2026-12-31T19:10:00Z"}

        def note(message, level="warning"):
            return [{"annotation_level": level, "message": message}]

        first = "The round didn't pass: verdict FAIL. first"
        second = "The round didn't pass: verdict FAIL. ### Review: FAIL a | b 🙂"
        push = "Push it and run the checks"
        empty = "Find the round that passed"
        second_round = job(62, f"Round 2 / {push}") | {"started_at": "2026-12-31T19:05:00Z"}
        jobs = [job(61, f"Round 1 / {push}"), second_round, job(63, "Merge", "failure", empty)]
        exit_code = note("Process completed with exit code 5.", "failure")
        cases = [
            ("both rounds", {"61": note(first), "62": note(second), "63": exit_code}, jobs, "a \\| b 🙂", [first, empty]),
            ("only the first says it", {"61": note(first), "63": exit_code}, jobs, first, [empty]),
            ("an older run", {"63": exit_code}, jobs, f"Merge: {empty}", ["didn't pass"]),
            # A round passed and the merge failed for a reason of its own.
            ("a refused merge", {"61": note(first), "63": note("Pull request is not mergeable", "failure")}, jobs,
             "Pull request is not mergeable", [first]),
        ]
        for name, notes, of_run, reason, missing in cases:
            with self.subTest(name):
                report = self.report(runs=[run(7, "Agent task: 901", "failure")], pulls=[], jobs={"7": of_run}, annotations=notes)
                row = next(line for line in report.splitlines() if line.startswith("| #901"))
                self.assertIn(reason, row)
                for other in missing:
                    self.assertNotIn(other, row)

    def test_failed_call_stops_the_report(self):
        for broken in ("run list", "pr list", "/jobs?", "/annotations"):
            with self.subTest(broken=broken):
                finished = self.outcomes(broken=broken)
                self.assertNotEqual(finished.returncode, 0)
                self.assertEqual(finished.stdout, "")
                self.assertIn("502", finished.stderr)


def clock(minute):
    """A time of 2026-12-31, counted in minutes from 19:00."""
    return None if minute is None else f"2026-12-31T{19 + minute // 60}:{minute % 60:02}:00Z"


def timed(number, name, start, end, conclusion="success", attempt=1, work=None):
    """A job from one minute to another. `work` is when its session wrote, if the job has such a step."""
    steps = [{"name": "Set up Rust", "conclusion": "success", "started_at": clock(start), "completed_at": clock(start)}]
    if work:
        steps.append({"name": "Write, review and fix", "conclusion": "success",
                      "started_at": clock(work[0]), "completed_at": clock(work[1])})
    return {"id": number, "name": name, "conclusion": conclusion, "run_attempt": attempt, "steps": steps,
            "started_at": clock(start), "completed_at": clock(end)}


class TimingTests(Reports):
    """Where the time of the attempts went, in minutes."""

    def timing(self, jobs, runs=None, until="2026-12-31T20:30:00Z", **changes):
        runs = runs or [run(7, "Agent task: 901")]
        report = self.report("--timing", until=until, runs=runs, jobs=jobs, **({"pulls": []} | changes))
        before, found, timing = report.partition("\n## Timing\n")
        self.assertTrue(found, report)
        self.assertEqual(before.rstrip(), self.report(until=until, runs=runs, jobs=jobs, **({"pulls": []} | changes)).rstrip())
        return timing

    def table(self, text, first):
        """The rows of the table whose first column has this name, each as a dictionary by column."""
        lines = text[text.index(f"| {first} |"):].split("\n\n")[0].splitlines()
        names, _, *rows = [[cell.strip() for cell in line.split("|")[1:-1]] for line in lines]
        return [dict(zip(names, row, strict=True)) for row in rows]

    def test_a_writer_and_its_publisher_share_their_time(self):
        jobs = [timed(1, "Plan", 0, 1), timed(2, "issue-901 / Round 1 / Write the code", 2, 12, work=(5, 11)),
                timed(3, "issue-901 / Round 1 / Push it and run the checks", 2, 14), timed(4, "issue-901 / Merge", 15, 17)]
        checks = {"agent/issue-901-7": [{"createdAt": clock(13)}, {"createdAt": clock(9)}]}
        timing = self.timing({"7": jobs}, checks=checks)
        row = self.table(timing, "Issue")[0]
        expected = {"Elapsed": "15", "Sum of jobs": "24", "Round 1": "12", "Setup": "3", "Work": "6", "Overlap": "10",
                    "Round 2": "–", "Tail": "5", "First checks": "7", "Attempt": "first", "Result": "not merged"}
        self.assertEqual({name: row[name] for name in expected}, expected)
        self.assertIn("model, builds and tests", timing)

    def test_a_partial_rerun_counts_once(self):
        first = [timed(1, "issue-901 / Round 1 / Write the code", 0, 20, work=(5, 19)), timed(2, "issue-901 / Merge", 21, 23, "failure")]
        again = [first[0] | {"id": 11, "run_attempt": 2}, timed(12, "issue-901 / Merge", 40, 44, attempt=2)]
        rows = self.table(self.timing({"7": first + again}), "Issue")
        self.assertEqual([(row["Attempt"], row["Elapsed"], row["Work"]) for row in rows], [("first", "23", "14"), ("repeat", "4", "–")])

    def test_issues_of_a_sweep_have_their_own_time(self):
        jobs = [timed(1, "Pick up", 0, 1), timed(2, "issue-901 / Round 1 / Write the code", 2, 12, work=(3, 12)),
                timed(3, "issue-902 / Round 1 / Write the code", 2, 32, work=(3, 32)),
                timed(4, "issue-902 / Round 2 / Write the code", 33, 43, work=(35, 43))]
        later = [timed(5, "issue-902 / Round 1 / Write the code", 50, 60, work=(51, 60))]
        runs = [run(7, "Agent task: pickup"), run(8, "Agent task: 902", created=clock(20)) | {"headSha": "e" * 40}]
        timing = self.timing({"7": jobs, "8": later}, runs)
        self.assertEqual([(row["Issue"], row["Attempt"], row["Elapsed"], row["Round 2"]) for row in self.table(timing, "Issue")],
                         [("#901", "first", "10", "–"), ("#902", "first", "41", "10"), ("#902", "repeat", "10", "–")])
        measures = {row["Minutes"]: row for row in self.table(timing, "Minutes")}
        self.assertEqual(measures["Elapsed"], {"Minutes": "Elapsed", "First attempts": "n=2, p50 10, p90 41", "Repeats": "n=1, p50 10, p90 10"})
        self.assertEqual(measures["Round 2"]["Repeats"], "n=0")
        revisions = {row["Revision"]: row for row in self.table(timing, "Revision")}
        self.assertEqual(revisions["f" * 10]["Elapsed, first"], "n=2, p50 10, p90 41")
        self.assertEqual(revisions["f" * 10]["Elapsed, repeats"], "n=0")
        self.assertEqual(revisions["e" * 10]["Elapsed, repeats"], "n=1, p50 10, p90 10")

    def test_one_session_for_two_issues_is_counted_once(self):
        jobs = [timed(1, "issues-901-902 / Write the code", 0, 10)]
        timing = self.timing({"7": jobs}, [run(7, "Agent task: issues-901-902")])
        self.assertEqual([row["Issue"] for row in self.table(timing, "Issue")], ["#901 #902"])
        self.assertIn("| Elapsed | n=1, p50 10, p90 10 |", timing)

    def test_work_that_still_runs_is_cut_and_not_in_the_percentiles(self):
        for end in (None, 120):
            with self.subTest(end=end):
                jobs = [timed(1, "issue-901 / Round 1 / Write the code", 60, end, None if end is None else "success", work=(70, end))]
                timing = self.timing({"7": jobs}, until=clock(90))
                row = self.table(timing, "Issue")[0]
                self.assertEqual([row[name] for name in ("Elapsed", "Sum of jobs", "Setup", "Work", "Tail", "Result")],
                                 ["≥30", "≥30", "10", "≥20", "–", "still running"])
                measures = {row["Minutes"]: row["First attempts"] for row in self.table(timing, "Minutes")}
                self.assertEqual((measures["Elapsed"], measures["Setup"]), ("n=0", "n=1, p50 10, p90 10"))

    def test_what_github_does_not_say_is_unknown_and_not_zero(self):
        broken = timed(1, "issue-901 / Round 1 / Write the code", 0, 4, "failure")
        broken["steps"].append({"name": "Write, review and fix", "conclusion": "skipped", "started_at": clock(4), "completed_at": clock(4)})
        # The checks belong to another branch, so nobody can say when this attempt had its first.
        timing = self.timing({"7": [broken]}, checks={"agent/issue-901-77": [{"createdAt": clock(2)}]})
        row = self.table(timing, "Issue")[0]
        self.assertEqual([row[name] for name in ("Elapsed", "Setup", "Work", "Overlap", "First checks")], ["4", "–", "–", "–", "–"])
        measures = {row["Minutes"]: row["First attempts"] for row in self.table(timing, "Minutes")}
        self.assertEqual((measures["Work"], measures["First checks"]), ("n=0", "n=0"))

    def test_checks_count_for_the_attempt_that_started_them(self):
        first = [timed(1, "issue-901 / Round 1 / Write the code", 0, 20, work=(5, 19))]
        again = [timed(2, "issue-901 / Round 1 / Write the code", 30, 50, attempt=2, work=(35, 49))]
        checks = {"agent/issue-901-7": [{"createdAt": clock(minute)} for minute in (42, 12, 8)]}
        rows = self.table(self.timing({"7": first + again}, checks=checks), "Issue")
        self.assertEqual([row["First checks"] for row in rows], ["8", "12"])

    def test_checks_that_a_run_started_twice_for_a_commit_are_counted(self):
        jobs = [timed(1, "issue-901 / Round 1 / Write the code", 0, 20)]

        def checks(minute, commit, event="workflow_dispatch"):
            return {"createdAt": clock(minute), "headSha": commit * 40, "event": event}

        # Twice for "a" and three times for "b"; one of a person's pull request and one of an earlier time don't count.
        started = [checks(2, "a"), checks(3, "a"), checks(5, "b"), checks(6, "b"), checks(7, "b"), checks(8, "c"),
                   checks(9, "c", "pull_request"), checks(50, "c")]
        timing = self.timing({"7": jobs}, checks={"agent/issue-901-7": started})
        self.assertEqual(self.table(timing, "Issue")[0]["Duplicate checks"], "3")
        self.assertIn("Duplicate starts of Checks: 3, in 1 of 1 attempts that have checks of their own branch.", timing)
        timing = self.timing({"7": jobs})
        self.assertEqual(self.table(timing, "Issue")[0]["Duplicate checks"], "–", "nothing is known, which is not zero")
        self.assertIn("Duplicate starts of Checks: 0, in 0 of 1 attempts", timing)

    def test_runs_by_hand_and_by_pickup_are_not_compared_with_each_other(self):
        def jobs(number, issue, end):
            return [timed(number, f"issue-{issue} / Round 1 / Write the code", 0, end)]

        runs = [run(7, "Agent task: 901") | {"event": "workflow_dispatch"},
                run(8, "Agent task: pickup") | {"event": "workflow_dispatch"},
                run(9, "Agent task: 903") | {"event": "issues"}]
        timing = self.timing({"7": jobs(1, 901, 10), "8": jobs(2, 902, 20), "9": jobs(3, 903, 30)}, runs)
        self.assertEqual({row["Issue"]: row["Started"] for row in self.table(timing, "Issue")},
                         {"#901": "by hand", "#902": "pickup", "#903": "pickup"})
        groups = {(row["Revision"], row["Started"]): row["Elapsed, first"] for row in self.table(timing, "Revision")}
        self.assertEqual(groups, {("f" * 10, "by hand"): "n=1, p50 10, p90 10", ("f" * 10, "pickup"): "n=2, p50 20, p90 30"})

    def test_the_handoffs_of_the_whole_window_are_counted(self):
        def job(number, issue, name, conclusion="success"):
            return timed(number, f"issue-{issue} / {name}", 0, 10, conclusion)

        jobs = {"7": [job(1, 901, "Merge", "failure")], "8": [job(2, 902, "Merge", "failure")], "9": [job(3, 903, "Merge")]}
        note = [{"annotation_level": "failure", "message": "Human review required: it touches the checks 🙂."}]
        pull = {"number": 950, "state": "MERGED", "mergedAt": clock(40), "headRefName": "agent/issue-901-7", "body": "",
                "closingIssuesReferences": [{"number": 901}]}
        runs = [run(7, "Agent task: 901"), run(8, "Agent task: 902"), run(9, "Agent task: 903")]
        timing = self.timing(jobs, runs, pulls=[pull], annotations={"1": note, "2": note})
        # One that a person merged and one that still waits.
        self.assertIn("Manual handoffs: 2 of 3 attempts, 1 of them merged since.", timing)

    def test_a_handoff_is_no_merge(self):
        jobs = [timed(1, "issue-901 / Round 1 / Write the code", 0, 20), timed(2, "issue-901 / Merge", 21, 22, "failure")]
        notes = {"2": [{"annotation_level": "failure", "message": "Human review required: it touches the checks 🙂."}]}
        pull = {"number": 950, "state": "OPEN", "mergedAt": None, "headRefName": "agent/issue-901-7", "body": "",
                "closingIssuesReferences": [{"number": 901}]}
        merged = pull | {"state": "MERGED", "mergedAt": clock(40)}
        for linked, results in ((pull, "waits for a person"), (merged, "merged, after a person took it over")):
            with self.subTest(results):
                timing = self.timing({"7": jobs}, pulls=[linked], annotations=notes)
                self.assertEqual(self.table(timing, "Issue")[0]["Result"], results)
        timing = self.timing({"7": jobs[:1]}, pulls=[merged])
        self.assertEqual(self.table(timing, "Issue")[0]["Result"], "merged")


if __name__ == "__main__":
    unittest.main()
