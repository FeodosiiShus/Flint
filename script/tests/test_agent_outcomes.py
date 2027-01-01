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
if arguments[:2] == ["run", "list"]:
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


class AgentOutcomesTests(unittest.TestCase):
    def outcomes(self, until="2026-12-31T20:30:00Z", **changes):
        with tempfile.TemporaryDirectory() as folder:
            gh = Path(folder) / "gh"
            gh.write_text(FAKE_GH)
            gh.chmod(0o755)
            scenario = Path(folder) / "scenario"
            scenario.write_text(json.dumps(RECORDED | changes))
            environment = os.environ | {"PATH": f"{folder}{os.pathsep}{os.environ['PATH']}", "FAKE_GH": str(scenario)}
            window = ["--from", "2026-12-31T14:38:00Z", "--to", "2026-12-31T19:29:59Z", "--until", until]
            return subprocess.run(["python3", "-B", str(SCRIPT), *window], env=environment, capture_output=True, text=True)

    def report(self, **changes):
        finished = self.outcomes(**changes)
        self.assertEqual(finished.returncode, 0, finished.stderr)
        return finished.stdout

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

    def test_failed_call_stops_the_report(self):
        for broken in ("run list", "pr list", "/jobs?", "/annotations"):
            with self.subTest(broken=broken):
                finished = self.outcomes(broken=broken)
                self.assertNotEqual(finished.returncode, 0)
                self.assertEqual(finished.stdout, "")
                self.assertIn("502", finished.stderr)


if __name__ == "__main__":
    unittest.main()
