import unittest
from datetime import datetime, timedelta, timezone

from script_loader import load_script

ci_watch = load_script("ci-watch")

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


def run(status="in_progress", conclusion=None):
    return {"id": 1, "status": status, "conclusion": conclusion}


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


class BuildTest(unittest.TestCase):
    def state(self, run_, jobs):
        return ci_watch.build_state(run_, jobs, NOW)

    def test_waits_a_while_for_a_runner(self):
        jobs = [job("Version"), job("Build", status="queued", runner=0, minutes_ago=5, steps=0)]
        self.assertEqual(self.state(run("queued"), jobs), ci_watch.State.WAITING)

    def test_restarts_when_no_runner_took_the_job(self):
        jobs = [job("Version"), job("Build", status="queued", runner=0, minutes_ago=20, steps=0)]
        self.assertEqual(self.state(run("queued"), jobs), ci_watch.State.NO_RUNNER)

    def test_a_job_that_waits_for_another_job_has_no_runner_problem(self):
        jobs = [
            job("Build", status="in_progress", minutes_ago=60),
            job("Release", status="queued", runner=0, minutes_ago=60, steps=0),
        ]
        self.assertEqual(self.state(run(), jobs), ci_watch.State.WAITING)

    def test_restarts_when_github_gave_up_on_finding_a_runner(self):
        for conclusion in ("failure", "cancelled"):
            jobs = [job("Version"), job("Build", conclusion=conclusion, runner=0, steps=0)]
            self.assertEqual(
                self.state(run("completed", conclusion), jobs), ci_watch.State.NO_RUNNER
            )

    def test_a_failed_build_is_not_restarted(self):
        jobs = [job("Version"), job("Build", conclusion="failure"), job("Release", conclusion="skipped", runner=0, steps=0)]
        self.assertEqual(self.state(run("completed", "failure"), jobs), ci_watch.State.FAILED)

    def test_a_published_build_passes(self):
        self.assertEqual(
            self.state(run("completed", "success"), [job("Build")]), ci_watch.State.PASSED
        )


class ExcerptTest(unittest.TestCase):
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
