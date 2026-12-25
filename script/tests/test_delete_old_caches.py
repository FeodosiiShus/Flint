import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
SCRIPT = ROOT / "script/delete-old-caches"
ACTION = ROOT / ".github/actions/delete-old-caches"

# Answers like GitHub: only caches of the requested ref and key prefix, newest first.
GH = r"""#!/usr/bin/env python3
import json, os, subprocess, sys
arguments = sys.argv[1:]
if "DELETE" in arguments:
    with open(os.environ["CALLS"], "a") as calls:
        calls.write(arguments[-1].rsplit("/", 1)[1] + "\n")
    sys.exit()
fields = dict(a.split("=", 1) for a in arguments if "=" in a and not a.startswith("."))
caches = [
    cache for cache in json.loads(os.environ["CACHES"])
    if cache["ref"] == fields["ref"] and cache["key"].startswith(fields["key"])
]
if fields.get("sort") == "created_at" and fields.get("direction") == "desc":
    caches.sort(key=lambda cache: cache["created_at"], reverse=True)
query = arguments[arguments.index("--jq") + 1]
sys.exit(subprocess.run(["jq", "-r", query], input=json.dumps({"actions_caches": caches}), text=True).returncode)
"""


def cache(identifier, name, created_at, ref="refs/heads/main"):
    return {"id": identifier, "key": f"v0-rust-{name}", "created_at": created_at, "ref": ref}


class DeleteOldCachesTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.calls = self.directory / "calls"
        self.calls.touch()
        gh = self.directory / "gh"
        gh.write_text(GH, encoding="utf-8")
        gh.chmod(0o755)

    def run_command(self, command, caches, **environment):
        result = subprocess.run(
            command,
            env={
                **os.environ,
                "PATH": f"{self.directory}:{os.environ['PATH']}",
                "CALLS": str(self.calls),
                "CACHES": json.dumps(caches),
                "GITHUB_REPOSITORY": "owner/repository",
                "GITHUB_REF": "refs/heads/main",
                **environment,
            },
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return self.calls.read_text(encoding="utf-8").split()

    def test_the_newest_cache_is_kept_once_it_is_saved(self):
        caches = [
            cache(1, "linux-tests-Linux-x64-a-1", "2026-12-25T02:00:00Z"),
            cache(3, "linux-tests-Linux-x64-a-3", "2026-12-25T03:00:00Z"),
            cache(2, "linux-tests-Linux-x64-b-2", "2026-12-25T01:00:00Z"),
        ]
        deleted = self.run_command([SCRIPT, "--keep-newest", "linux-tests"], caches)
        self.assertEqual(deleted, ["1", "2"])

    def test_the_old_cache_stays_when_no_new_one_was_saved(self):
        caches = [cache(1, "linux-tests-Linux-x64-a-1", "2026-12-25T02:00:00Z")]
        self.assertEqual(self.run_command([SCRIPT, "--keep-newest", "linux-tests"], caches), [])
        self.assertEqual(self.run_command([SCRIPT, "--keep-newest", "linux-tests"], []), [])

    def test_other_caches_and_branches_are_left_alone(self):
        caches = [
            cache(1, "linux-tests-Linux-x64-a-1", "2026-12-25T02:00:00Z"),
            cache(2, "linux-check-Linux-x64-a-1", "2026-12-25T01:00:00Z"),
            cache(3, "linux-tests-Linux-x64-a-1", "2026-12-25T01:00:00Z", "refs/pull/1/merge"),
        ]
        self.assertEqual(self.run_command([SCRIPT, "linux-tests"], caches), ["1"])

    def test_the_action_deletes_only_after_the_job(self):
        metadata = (ACTION / "action.yml").read_text(encoding="utf-8")
        entry_points = dict(re.findall(r"^  (main|post): (\S+)$", metadata, re.MULTILINE))
        caches = [
            cache(1, "linux-tests-Linux-x64-a-1", "2026-12-25T02:00:00Z"),
            cache(2, "linux-tests-Linux-x64-a-2", "2026-12-25T03:00:00Z"),
        ]
        environment = {"INPUT_CACHE-KEY": "linux-tests", "INPUT_TOKEN": "token"}
        for step, deleted in (("main", []), ("post", ["1"])):
            with self.subTest(step=step):
                command = ["node", ACTION / entry_points[step]]
                self.assertEqual(self.run_command(command, caches, **environment), deleted)

    def test_the_action_comes_before_the_step_that_saves_the_cache(self):
        # GitHub runs what steps do after a job in the opposite order of the steps.
        workflow = (ROOT / ".github/workflows/warm-cache.yml").read_text(encoding="utf-8")
        jobs = re.split(r"^  (?=linux-)", workflow, flags=re.MULTILINE)[1:]
        self.assertEqual(len(jobs), 4)
        for job in jobs:
            name = job.split(":", 1)[0]
            with self.subTest(job=name):
                deletes, saves = (
                    job.index(f"uses: ./.github/actions/{action}")
                    for action in ("delete-old-caches", "setup-rust")
                )
                self.assertLess(deletes, saves)
                self.assertEqual(job.count(f"cache-key: {name}\n"), 2)


if __name__ == "__main__":
    unittest.main()
