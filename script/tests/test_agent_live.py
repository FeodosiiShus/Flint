import json
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# Runs the script against an imitation of GitHub, which ends the work after the second look.
DRIVER = """
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { live } from "%s";
const [work] = process.argv.slice(2);
const calls = [];
let looks = 0, stored = false;
const artifact = {
  async deleteArtifact() { if (!stored) throw new Error("nothing to delete"); stored = false; },
  async uploadArtifact(name, files) {
    if (stored) throw new Error("the name is taken");
    if (looks === 0) { looks += 1; throw new Error("the service is down"); }
    stored = true;
    calls.push(readFileSync(files[0], "utf8"));
  },
};
const run = (id, display_title, created_at = "2026-01-02T00:00:00Z") => ({ id, display_title, created_at });
const github = {
  async request(route, options) {
    looks += 1;
    appendFileSync(`${work}/live.log`, `, look ${looks}`);
    if (looks === 4) writeFileSync(`${work}/done`, "");
    if (options.headers["if-none-match"]) throw Object.assign(new Error("not modified"), { status: 304 });
    return { headers: { etag: "tag" }, data: { workflow_runs: [
      run(4, "To 7/issue-1: second"), run(3, "To 7/issue-12: for another task"),
      run(2, "To 7/issue-1: first: \\u{1F642}"), run(1, "To 7/issue-1: old", "2026-01-01T00:00:00Z"),
    ] } };
  },
};
await live(github, artifact, { owner: "o", repo: "r", name: "live", work, done: `${work}/done`,
  candidate: "candidate-", branch: "b", keys: ["synthetic-canary-0123456789"], staging: `${work}/staging`, blocked: "blocked", prefix: "To 7/issue-1: ", since: "2026-01-01T12:00:00Z", seconds: 0.01, log() {} });
console.log(JSON.stringify(calls));
"""


# The checks of the second candidate, one step further with each look at their jobs.
CHECKS = """
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { live } from "%s";
const [work, scenario] = process.argv.slice(2);
const { runs, jobs, patience } = JSON.parse(scenario);
const uploads = [];
let looks = 0;
const artifact = { async uploadArtifact(name, files) { uploads.push(`${name}: ${files.map((file) => readFileSync(file, "utf8")).join()}`); } };
const github = {
  async request(route, options) {
    if (route.includes("agent-message")) return { headers: {}, data: { workflow_runs: [] } };
    if (route.includes("checks.yml")) return { headers: {}, data: { workflow_runs: runs.map(([id, message, created_at = "2026-01-02T00:00:00Z"]) => ({ id, created_at, head_commit: { message } })) } };
    if (route.endsWith("/logs")) return { data: "2026-01-02T00:00:00.1Z error: the emoji 🙂\\n2026-01-02T00:00:00.2Z   at line 2\\n" };
    if (options.run_id !== 8) throw new Error("the wrong run");
    const now = jobs[Math.min(looks++, jobs.length - 1)];
    return { data: { jobs: Object.entries(now).map(([name, conclusion], id) => ({ id, name, conclusion, html_url: "https://example.invalid/job", status: conclusion ? "completed" : "in_progress" })) } };
  },
};
const ended = setInterval(() => { if (existsSync(`${work}/ci/2/result`)) { writeFileSync(`${work}/done`, ""); clearInterval(ended); } }, 5);
await live(github, artifact, { owner: "o", repo: "r", name: "live", work, done: `${work}/done`, prefix: "To", since: "2026-01-01T12:00:00Z",
  candidate: "candidate-issue-1-1-1-", branch: "b", keys: ["synthetic-canary-0123456789"], staging: `${work}/staging`, blocked: "blocked", seconds: 0.01, patience, log: console.error });
console.log(JSON.stringify({ uploads, looks }));
"""


# A session that ends as soon as CI has said something about its candidate, or else after some looks.
BLOCKED = """
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { live } from "%s";
const [work, keysJson] = process.argv.slice(2);
const keys = JSON.parse(keysJson);
const uploads = {};
let looks = 0;
const artifact = {
  async deleteArtifact() {},
  async uploadArtifact(name, files, root) {
    if (files.some((file) => !file.startsWith(root) || !root.startsWith(`${work}/staging/`))) throw new Error("an original");
    uploads[name] = files.map((file) => readFileSync(file, "utf8")).join();
  },
};
const github = {
  async request() {
    if (++looks === 4) writeFileSync(`${work}/done`, "");
    return { headers: {}, data: { workflow_runs: [] } };
  },
};
await live(github, artifact, { owner: "o", repo: "r", name: "live", work, done: `${work}/done`, prefix: "To", since: "",
  candidate: "candidate-", branch: "b", keys, staging: `${work}/staging`, blocked: "blocked", seconds: 0.01, patience: 0, log() {} });
console.log(JSON.stringify(uploads));
"""

KEY = "synthetic-canary-0123456789"
KEYS = [KEY, "command-canary-0123456789-abcdefghij", "vercel-canary-0123456789-abcdefghij"]


class AgentLiveTest(unittest.TestCase):
    def run_blocked(self, work, log, patch, keys):
        (work / "candidate/1").mkdir(parents=True)
        (work / "candidate/1/agent-task.patch").write_text(patch)
        (work / "live.log").write_text(log)
        (work / "driver.mjs").write_text(BLOCKED % (SCRIPT_DIRECTORY / "agent-live.mjs").as_uri())
        ran = subprocess.run(["node", str(work / "driver.mjs"), str(work), json.dumps(keys)], capture_output=True, text=True, timeout=30)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        return json.loads(ran.stdout)

    def test_nothing_with_a_key_of_a_provider_is_uploaded(self):
        clean, dirty = "Привет 🙂", f"Bearer {KEYS[0]}"
        cases = [
            ("both are clean", clean, clean, KEYS, {"live": clean, "candidate-1": clean}, None),
            ("the log has a key", dirty, clean, KEYS, {}, "live.log"),
            ("there is no key to search for", clean, clean, [], {}, "there is no key"),
        ]
        for name, log, patch, keys, uploaded, reason in cases:
            with self.subTest(name), tempfile.TemporaryDirectory() as folder:
                work = Path(folder).resolve()
                said = self.run_blocked(work, log, patch, keys)
                told = said.pop("blocked", None)
                self.assertEqual(said, uploaded)
                if reason:
                    self.assertIn(reason, told)
                    for leaked in keys:
                        self.assertNotIn(leaked, told)
                        self.assertNotIn(leaked[:20], told)
                    # The session doesn't wait for a candidate that never runs.
                    self.assertEqual((work / "ci/1/result").read_text(), "never started\n")
                else:
                    self.assertIsNone(told)

    def test_each_provider_key_blocks_the_candidate_upload(self):
        clean = "Привет 🙂"
        for canary in KEYS:
            with self.subTest(canary[:12]), tempfile.TemporaryDirectory() as folder:
                work = Path(folder).resolve()
                said = self.run_blocked(work, clean, f"Bearer {canary}", KEYS)
                told = said.pop("blocked", None)
                self.assertEqual(said, {"live": clean})
                self.assertIn("agent-task.patch", told)
                self.assertNotIn(canary, told)
                self.assertNotIn(canary[:20], told)
                self.assertNotIn(canary[-20:], told)

    def test_ci_says_what_is_wrong_with_the_last_candidate(self):
        runs = [[9, "Fix\n\nAgent-Task: issue-1-1-1-1"], [8, "Fix\n\nAgent-Task: issue-1-1-1-2"]]
        clippy, tests, end = "Checks / Clippy", "Checks / Tests (editor 1/2)", "Checks result"
        cases = [
            ("all passed", runs, [{clippy: None}, {clippy: "success", tests: None}, {clippy: "success", tests: "success", end: "success"}],
             "success", [], 3),
            ("a linter failed and the tests still run", runs, [{clippy: "failure", tests: None}], "failure", ["Checks - Clippy.log"], 1),
            ("tests failed and others still run", runs, [{clippy: "success", tests: "failure", end: None}, {clippy: "success", tests: "failure", end: "failure"}],
             "failure", ["Checks - Tests (editor 1-2).log"], 2),
            ("nobody runs them", runs[:1], [{}], "never started", [], 0),
            # A run of the workflow that went on with the same branch before gave its candidates the same names.
            ("only an earlier run had them", [[8, runs[1][1], "2026-01-01T00:00:00Z"]], [{end: "failure"}], "never started", [], 0),
        ]
        for name, runs, jobs, result, logs, looks in cases:
            with self.subTest(name), tempfile.TemporaryDirectory() as folder:
                work = Path(folder)
                for number in ("1", "2"):
                    (work / "candidate" / number).mkdir(parents=True)
                    (work / "candidate" / number / "agent-task.patch").write_text(f"patch {number}")
                (work / "driver.mjs").write_text(CHECKS % (SCRIPT_DIRECTORY / "agent-live.mjs").as_uri())
                scenario = json.dumps({"runs": runs, "jobs": jobs, "patience": 0.2 if result == "never started" else 60})
                ran = subprocess.run(["node", str(work / "driver.mjs"), str(work), scenario], capture_output=True, text=True, timeout=30)
                self.assertEqual(ran.returncode, 0, ran.stderr)
                said = json.loads(ran.stdout)
                self.assertEqual(said["uploads"], ["candidate-issue-1-1-1-1: patch 1", "candidate-issue-1-1-1-2: patch 2"])
                self.assertEqual(said["looks"], looks)
                self.assertEqual((work / "ci/2/result").read_text(), result + "\n")
                found = {path.name: path.read_text() for path in (work / "ci/2").glob("*.log")}
                self.assertEqual(found, {log: "error: the emoji 🙂\n  at line 2\n" for log in logs})
                where = {path.with_suffix(".log").name: path.read_text() for path in (work / "ci/2").glob("*.url")}
                self.assertEqual(where, {log: "https://example.invalid/job\n" for log in logs})

    def test_the_log_goes_out_and_the_messages_come_in(self):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            (work / "inbox").mkdir()
            (work / "live.log").write_text("the start")
            (work / "driver.mjs").write_text(DRIVER % (SCRIPT_DIRECTORY / "agent-live.mjs").as_uri())
            result = subprocess.run(
                ["node", str(work / "driver.mjs"), str(work)], capture_output=True, text=True, timeout=30
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            # An upload that failed is made up for, and the last one has the end of the log.
            self.assertEqual(json.loads(result.stdout), [
                "the start, look 2",
                "the start, look 2, look 3",
                "the start, look 2, look 3, look 4",
            ])
            messages = {path.name: path.read_text() for path in (work / "inbox").iterdir()}
            self.assertEqual(messages, {"2": "first: 🙂", "4": "second"})


if __name__ == "__main__":
    unittest.main()
