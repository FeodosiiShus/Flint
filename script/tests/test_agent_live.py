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
  prefix: "To 7/issue-1: ", since: "2026-01-01T12:00:00Z", seconds: 0.01, log() {} });
console.log(JSON.stringify(calls));
"""


class AgentLiveTest(unittest.TestCase):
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
