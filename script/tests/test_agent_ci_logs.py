"""script/agent-ci-logs fetches what the failed checks of a commit say, for the next round of "Agent task"."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Stands in for gh: the runs of a commit, their failed jobs, logs and annotations come from world.json.
FAKE_GH = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

arguments = sys.argv[1:]
root = Path(os.environ["FAKE_WORLD"])
world = json.loads((root / "world.json").read_text())


def fails(what):
    counter = root / ("tries-" + what)
    tries = int(counter.read_text()) if counter.exists() else 0
    counter.write_text(str(tries + 1))
    return tries < world.get("fails", {}).get(what, 0)


if arguments[:2] == ["run", "list"]:
    assert arguments[arguments.index("--commit") + 1] == "abc"
    for run in world["runs"]:
        print(run["id"], run["status"], run["conclusion"])
elif arguments[:2] == ["run", "view"]:
    for job, name in world["jobs"].get(arguments[2], []):
        print(job, name)
elif arguments[1].endswith("/logs"):
    job = arguments[1].split("/")[-2]
    if fails(job) or job not in world["logs"]:
        sys.exit("gh: Server Error (HTTP 502)")
    print("2027-01-01T00:00:00.0000000Z " + world["logs"][job])
elif arguments[1].endswith("/annotations"):
    for line in world.get("annotations", {}).get(arguments[1].split("/")[-2], []):
        print(line)
"""


def run(identifier, conclusion, status="completed"):
    return {"id": identifier, "status": status, "conclusion": conclusion}


class CiLogsTest(unittest.TestCase):
    def fetch(self, runs, jobs, logs=None, **world):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "world.json").write_text(json.dumps(world | {"runs": runs, "jobs": jobs, "logs": logs or {}}))
        (root / "gh").write_text(FAKE_GH)
        (root / "gh").chmod(0o755)
        environment = dict(
            os.environ, PATH=f"{root}{os.pathsep}{os.environ['PATH']}", FAKE_WORLD=str(root),
            GITHUB_REPOSITORY="owner/name", RETRY_SECONDS="0",
        )
        result = subprocess.run(
            [str(SCRIPT_DIRECTORY / "agent-ci-logs"), "abc", str(root / "checks")],
            env=environment, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        checks = root / "checks"
        found = {path.name: path.read_text() for path in checks.iterdir()} if checks.is_dir() else {}
        self.jobs = {name: found.pop(name) for name in list(found) if name.endswith(".url")}
        return found

    def test_the_newest_red_run_is_read_and_a_download_that_fails_once_recovers(self):
        found = self.fetch(
            [run(3, "cancelled"), run(2, "failure"), run(1, "failure")],
            {"2": [[20, "Checks / Tests (editor)"]], "1": [[10, "Checks / Old"]]},
            {"20": "error: меню 🙂", "10": "error: old"},
            fails={"20": 1},
        )
        self.assertEqual(found, {"Checks - Tests (editor).log": "error: меню 🙂\n"})
        self.assertEqual(self.jobs, {"Checks - Tests (editor).url": "https://github.com/owner/name/actions/runs/2/job/20\n"})

    def test_nothing_older_than_a_success_is_read(self):
        self.assertEqual(self.fetch([run(2, "success"), run(1, "failure")], {"1": [[10, "Tests"]]}, {"10": "error"}), {})

    def test_without_a_log_the_annotations_stand_in_and_a_job_without_both_is_named(self):
        found = self.fetch(
            [run(2, "failure")],
            {"2": [[20, "Tests"], [21, "Clippy"], [22, "Dylint"]]},
            {"20": "error: kept"},
            annotations={"21": ["a.rs:1: redundant clone"], "22": ["x:1: Process completed with exit code 1."]},
        )
        self.assertEqual(sorted(found), ["Clippy.log", "Tests.log", "unavailable.md"])
        self.assertIn("a.rs:1: redundant clone", found["Clippy.log"])
        self.assertIn("Dylint: https://github.com/owner/name/actions/runs/2/job/22", found["unavailable.md"])
        self.assertNotIn("Tests", found["unavailable.md"])


if __name__ == "__main__":
    unittest.main()
