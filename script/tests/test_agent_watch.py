import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-watch"

# Stands in for gh: each look at the run (each call for its status) moves to the next round of the
# scenario, and the other calls of that look answer for that round. A round is
# {"status": ..., "jobs": [{"name": ..., "status": ..., "conclusion": ...}],
#  "artifacts": [{"id": ..., "name": ..., "log": ...}]}. An artifact whose log is null can't be
# downloaded, as one that was just replaced.
FAKE_GH = """#!/usr/bin/env python3
import io
import json
import os
import sys
import zipfile

scenario = json.load(open(os.environ["FAKE_GH_SCENARIO"]))
current_path = os.environ["FAKE_GH_CURRENT"]
counter_path = os.environ["FAKE_GH_COUNTER"]
arguments = sys.argv[1:]
endpoint = next(argument for argument in arguments if argument.startswith("repos/"))


def current_round():
    if os.path.exists(current_path):
        return scenario[min(int(open(current_path).read()), len(scenario) - 1)]
    return scenario[0]


if endpoint.endswith("/zip"):
    artifact_id = endpoint.split("/")[-2]
    for artifact in current_round()["artifacts"]:
        if str(artifact["id"]) == artifact_id:
            if artifact["log"] is None:
                sys.exit("gh: Not Found (HTTP 404)")
            buffer = io.BytesIO()
            with zipfile.ZipFile(buffer, "w") as archive:
                archive.writestr("live.log", artifact["log"])
            sys.stdout.buffer.write(buffer.getvalue())
            break
elif "/jobs" in endpoint:
    for job in current_round()["jobs"]:
        if job["status"] != "queued" and job.get("conclusion") != "skipped":
            print(f"=== {job['name']}: {job.get('conclusion') or job['status']}")
elif "/artifacts" in endpoint:
    for artifact in current_round()["artifacts"]:
        if artifact["name"].startswith("live-"):
            print(f"{artifact['id']} {artifact['name']}")
else:
    looks = int(open(counter_path).read()) if os.path.exists(counter_path) else 0
    with open(counter_path, "w") as counter:
        counter.write(str(looks + 1))
    with open(current_path, "w") as current:
        current.write(str(looks))
    print(scenario[min(looks, len(scenario) - 1)]["status"])
"""


def job(name, status="in_progress", conclusion=None):
    return {"name": name, "status": status, "conclusion": conclusion}


def artifact(artifact_id, round_number, log, label="issue-12"):
    return {"id": artifact_id, "name": f"live-{label}-{round_number}", "log": log}


class AgentWatchTest(unittest.TestCase):
    def run_watch(self, rounds, silent_seconds=180, watch_seconds=0, options=()):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        tools = root / "tools"
        tools.mkdir()
        (tools / "gh").write_text(FAKE_GH)
        (tools / "gh").chmod(0o755)
        scenario = root / "scenario.json"
        scenario.write_text(json.dumps(rounds))
        environment = dict(
            os.environ,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            FAKE_GH_SCENARIO=str(scenario),
            FAKE_GH_COUNTER=str(root / "counter"),
            FAKE_GH_CURRENT=str(root / "current"),
            WATCH_SECONDS=str(watch_seconds),
            SILENT_SECONDS=str(silent_seconds),
        )
        return subprocess.run(
            [str(SCRIPT), *options, "123"], env=environment, capture_output=True, text=True, timeout=60
        )

    def test_a_line_is_printed_once_although_every_artifact_holds_the_whole_log(self):
        running = "issue-12 / Round 1 / Write the code"
        first = "первая строка 🙂\n"
        result = self.run_watch([
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(1, 1, first)]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(2, 1, first + "second\n")]},
            {"status": "completed", "jobs": [job(running, "completed", "success")],
             "artifacts": [artifact(3, 1, first + "second\n")]},
        ])
        self.assertEqual(result.returncode, 0, result.stderr)
        # The run has ended, so the script ends.
        self.assertEqual(result.stdout.count("issue-12-1 первая строка 🙂"), 1, result.stdout)
        self.assertEqual(result.stdout.count("issue-12-1 second"), 1, result.stdout)
        self.assertIn(f"=== {running}: in_progress", result.stdout)
        self.assertNotIn("silent for", result.stdout)

    def test_a_silent_session_is_named_once_for_each_silence(self):
        running = "issue-12 / Round 1 / Write the code"
        done = job(running, "completed", "success")
        result = self.run_watch([
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(1, 1, "one\n")]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(2, 1, "one\n")]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(3, 1, "one\n")]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(4, 1, "one\ntwo\n")]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(5, 1, "one\ntwo\n")]},
            {"status": "completed", "jobs": [done], "artifacts": [artifact(6, 1, "one\ntwo\n")]},
        ], silent_seconds=1, watch_seconds=1)
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        silent = "=== issue-12-1: silent for 3 minutes"
        self.assertEqual(lines.count(silent), 2, result.stdout)
        # Once per silence: nothing more while it stays silent, and again after new output.
        self.assertLess(lines.index("issue-12-1 one"), lines.index(silent))
        self.assertLess(lines.index(silent), lines.index("issue-12-1 two"))
        self.assertLess(lines.index("issue-12-1 two"), lines.index(silent, lines.index(silent) + 1))

    def test_no_silence_is_named_when_the_job_has_ended_or_is_another_round(self):
        cases = [
            ("the job has ended", job("issue-12 / Round 1 / Write the code", "completed", "success"), 1),
            ("the job writes another round", job("issue-12 / Round 3 / Write the code"), 2),
            ("the job is not the one that writes", job("issue-12 / Round 1 / Push it and run the checks"), 1),
        ]
        for name, the_job, round_number in cases:
            with self.subTest(name):
                result = self.run_watch([
                    {"status": "in_progress", "jobs": [the_job], "artifacts": [artifact(1, round_number, "one\n")]},
                    {"status": "in_progress", "jobs": [the_job], "artifacts": [artifact(2, round_number, "one\n")]},
                    {"status": "completed", "jobs": [the_job], "artifacts": [artifact(3, round_number, "one\n")]},
                ], silent_seconds=1, watch_seconds=1)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertNotIn("silent for", result.stdout)

    def test_a_silent_session_of_a_later_round_is_named(self):
        running = "issue-12 / Round 2 / Write the code"
        result = self.run_watch([
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(1, 2, "one\n")]},
            {"status": "in_progress", "jobs": [job(running)], "artifacts": [artifact(2, 2, "one\n")]},
            {"status": "completed", "jobs": [job(running, "completed", "success")],
             "artifacts": [artifact(3, 2, "one\n")]},
        ], silent_seconds=1, watch_seconds=1)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.count("=== issue-12-2: silent for 3 minutes"), 1, result.stdout)

    def test_stages_shows_once_what_the_harness_did_in_each_task(self):
        usage = '{"input_tokens":12,"output_tokens":3}'
        long = "=== A message for the session: " + "ы🙂" * 100
        first = [
            "10:00:00 === write (effort medium)",
            "10:00:01 Сначала прочитаю файл 🙂",
            '10:00:02 → Bash {"command":"echo \'=== review (effort high)\'"}',
            "10:00:03 error_action: self=[self] vis=",
            "10:00:04 === PendingWork ===",
            f"10:01:31 success after 91s, {usage}",
            "10:01:31 === step write: fixes 0 of 3, not counted 0, corrections 0",
            "10:01:32 [task] === review (effort high)",
            "10:01:33 [task] Смотрю тесты 🙂 === not at the start",
            f"10:02:00 [task] success after 27s, {usage}",
            f"10:02:01 {long}",
        ]
        second = [
            "10:00:00 === write (effort medium)",
            "10:00:05 API Error: 529 Overloaded",
            f"10:00:06 error_during_execution after 5s, {usage}",
            "10:25:00 The time of this stage is over. What it wrote goes on.",
            "10:25:01 === The writer gives up without an edit and is asked once more",
        ]
        writes = [job("issue-12 / Round 1 / Write the code"), job("issue-7 / Round 2 / Write the code")]
        result = self.run_watch([{
            "status": "in_progress",
            "jobs": writes,
            "artifacts": [
                artifact(1, 1, "\n".join(first) + "\n"),
                artifact(2, 2, "\n".join(second) + "\n", label="issue-7"),
            ],
        }], watch_seconds=600, options=["--stages"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), [
            "=== issue-12 / Round 1 / Write the code: in_progress",
            "=== issue-7 / Round 2 / Write the code: in_progress",
            "--- live-issue-12-1",
            "10:00:00 === write (effort medium)",
            "10:01:31 success after 91s",
            "10:01:31 === step write: fixes 0 of 3, not counted 0, corrections 0",
            "10:01:32 [task] === review (effort high)",
            "10:02:00 [task] success after 27s",
            f"10:02:01 {long}"[:160],
            "--- live-issue-7-2",
            "10:00:00 === write (effort medium)",
            "10:00:05 API Error: 529 Overloaded",
            "10:00:06 error_during_execution after 5s",
            "10:25:00 The time of this stage is over. What it wrote goes on.",
            "10:25:01 === The writer gives up without an edit and is asked once more",
        ])

    def test_stages_names_a_log_that_cannot_be_downloaded_and_goes_on(self):
        running = "issue-12 / Round 1 / Write the code"
        result = self.run_watch([{
            "status": "in_progress",
            "jobs": [job(running)],
            "artifacts": [
                artifact(1, 1, None),
                artifact(2, 1, "10:00:00 === write (effort medium)\n", label="issue-7"),
            ],
        }], options=["--stages"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), [
            f"=== {running}: in_progress",
            "--- live-issue-12-1: can't be downloaded right now",
            "--- live-issue-7-1",
            "10:00:00 === write (effort medium)",
        ])


if __name__ == "__main__":
    unittest.main()
