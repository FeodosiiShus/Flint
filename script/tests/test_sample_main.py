import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "sample-main"
SHA = "a" * 40
RUN = "https://github.com/o/r/actions/runs/7"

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
elif arguments[:2] == ["run", "download"]:
    folder = arguments[arguments.index("--dir") + 1]
    with open(os.path.join(folder, "sample.json"), "w") as file:
        json.dump(scenario["samples"][arguments[2]], file)
elif "/jobs?" in call:
    print(json.dumps([{"jobs": scenario["jobs"]}]))
elif re.search("actions/runs/[0-9]+/artifacts", call):
    number = re.search("runs/([0-9]+)/", call)[1]
    names = [{"name": "plan"}] + ([{"name": "main-sample-x"}] if number in scenario["samples"] else [])
    print(json.dumps({"artifacts": names}))
elif "name=main-sample-" in call:
    print(json.dumps({"artifacts": scenario["artifacts"]}))
elif "name=test-timings" in call:
    print(json.dumps({"artifacts": []}))
else:
    sys.exit(f"Unexpected call: {call}")
"""


def artifact(branch="main", expired=False):
    return {"expired": expired, "workflow_run": {"head_branch": branch}}


def junit(*cases):
    """A report of nextest: (package, test, child element) for each test case."""
    written = "".join(f'<testcase classname="{package}" name="{name}" time="1">{child}</testcase>'
                      for package, name, child in cases)
    return f"<testsuites><testsuite>{written}</testsuite></testsuites>"


PASSING = junit(("editor", "test_one", ""), ("editor", "test_two", ""), ("editor", "test_left_out", "<skipped/>"))
FAILING = junit(("gpui", "test_three", ""), ("gpui", "tests::test_кириллица_🎉", "<failure/>"))


class SampleMainTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    def script(self, *arguments, **scenario):
        gh = self.folder / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        scenario_file = self.folder / "scenario"
        scenario_file.write_text(json.dumps({"jobs": [], "artifacts": [], "runs": [], "samples": {}} | scenario))
        environment = os.environ | {"PATH": f"{self.folder}{os.pathsep}{os.environ['PATH']}",
                                    "FAKE_GH": str(scenario_file), "GITHUB_REPOSITORY": "o/r"}
        return subprocess.run(["python3", "-B", str(SCRIPT), *arguments], env=environment,
                              capture_output=True, text=True)

    def test_only_a_complete_sample_of_main_counts(self):
        cases = {"none": ([], "true"), "sampled": ([artifact()], "false"),
                 "expired": ([artifact(expired=True)], "true"),
                 "made by a branch": ([artifact(branch="other")], "true")}
        for case, (artifacts, needed) in cases.items():
            with self.subTest(case):
                finished = self.script("check", "--commit", SHA, "--timings", str(self.folder / "timings.json"),
                                       artifacts=artifacts)
                self.assertEqual(finished.returncode, 0, finished.stderr)
                self.assertEqual(finished.stdout, f"needed={needed}\n")

    def test_a_lookup_that_fails_is_not_taken_for_an_answer(self):
        finished = self.script("check", "--commit", SHA, "--timings", str(self.folder / "timings.json"),
                               broken="name=main-sample-")
        self.assertNotEqual(finished.returncode, 0)
        self.assertNotIn("needed=", finished.stdout)
        self.assertIn("HTTP 502", finished.stderr)

    def sample(self, *shards):
        """One (exit code, report) for each planned shard; None where nothing was uploaded."""
        folder = Path(tempfile.mkdtemp(dir=self.folder))
        reports = folder / "reports"
        for index, (exit_code, report) in enumerate(shards):
            of_shard = reports / f"junit-{index}"
            of_shard.mkdir(parents=True)
            if exit_code is not None:
                (of_shard / f"exit-code-{index}").write_text(f"{exit_code}\n")
            if report is not None:
                (of_shard / f"junit-{index}.xml").write_text(report)
        plan = folder / "plan.json"
        plan.write_text(json.dumps({"shards": [{"name": f"shard {index}"} for index in range(len(shards))]}))
        output = folder / "sample.json"
        jobs = [{"name": f"Sample / Tests (shard {index})", "html_url": f"{RUN}/job/{index}"}
                for index in range(len(shards))]
        finished = self.script("result", "--commit", SHA, "--plan", str(plan), "--reports", str(reports),
                               "--run", "7", "--started", "0", "--output", str(output), jobs=jobs)
        return finished, json.loads(output.read_text()) if output.exists() else None

    def test_a_passing_sample_counts_the_tests_that_ran(self):
        finished, record = self.sample((0, PASSING), (0, PASSING))
        self.assertEqual(finished.returncode, 0, finished.stdout + finished.stderr)
        self.assertEqual((record["commit"], record["tests"], record["failures"]), (SHA, 4, []))
        self.assertGreater(record["seconds"], 0)
        self.assertIn("**Passed**: 4 tests executed", finished.stdout)
        self.assertIn(SHA, finished.stdout)

    def test_a_failed_test_is_a_complete_sample_with_a_link(self):
        finished, record = self.sample((0, PASSING), (100, FAILING))
        self.assertEqual(finished.returncode, 1, finished.stderr)
        self.assertEqual(record["tests"], 4)
        self.assertEqual(record["failures"], [{"test": "gpui tests::test_кириллица_🎉", "job": f"{RUN}/job/1"}])
        self.assertIn(f"gpui tests::test_кириллица_🎉 ([job]({RUN}/job/1))", finished.stdout)

    def test_what_did_not_run_to_the_end_is_no_sample(self):
        cases = {"job cancelled or timed out": [(0, PASSING), (None, None)],
                 "build failed": [(101, None)],
                 "doctest failed after the tests passed": [(101, PASSING)],
                 "no report of one shard": [(0, PASSING), (0, None)],
                 "failed without a failed test": [(100, PASSING)],
                 "no test executed": [(0, junit())],
                 "nothing planned": []}
        for case, shards in cases.items():
            with self.subTest(case):
                finished, record = self.sample(*shards)
                self.assertEqual(finished.returncode, 1, finished.stderr)
                self.assertIsNone(record)
                self.assertIn("**Not a sample**", finished.stdout)

    def test_the_window_keeps_the_groups_apart(self):
        runs = [{"databaseId": number, "headSha": str(number) * 40, "conclusion": conclusion,
                 "createdAt": "2027-01-02T00:00:00Z", "url": f"https://github.com/o/r/actions/runs/{number}"}
                for number, conclusion in ((1, "failure"), (2, "success"))]
        sample = {"commit": "1" * 40, "tests": 9, "seconds": 600, "run": runs[0]["url"],
                  "failures": [{"test": "gpui test_three", "job": f"{RUN}/job/1"}]}
        finished = self.script("window", "--from", "2027-01-01T00:00:00Z", "--to", "2027-01-08T00:00:00Z",
                               runs=runs, samples={"1": sample})
        self.assertEqual(finished.returncode, 0, finished.stderr)
        report = finished.stdout
        self.assertIn("2027-01-01T00:00:00Z to 2027-01-08T00:00:00Z", report)
        tested, rest = report.split("## Runs without a sample")
        self.assertIn(f"| {'1' * 40} | 9 | 10 min | 1 failed |", tested)
        self.assertIn("2" * 40, rest)
        confirmed, unknown = rest.split("## Unknown")
        self.assertNotIn("gpui test_three", confirmed)
        self.assertIn("gpui test_three", unknown)
        self.assertIn("## Confirmed to come from combining changes", confirmed)
        self.assertIn("## Unrelated", confirmed)


if __name__ == "__main__":
    unittest.main()
