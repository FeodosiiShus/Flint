import contextlib
import io
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from script_loader import SCRIPT_DIRECTORY, load_script

ci_measure_main = load_script("ci-measure-main")

WORKFLOWS = SCRIPT_DIRECTORY.parent / ".github" / "workflows"


def artifact(name, is_expired=False, from_fork=False):
    return json.dumps(
        {
            "name": name,
            "expired": is_expired,
            "workflow_run": {"repository_id": 1, "head_repository_id": 2 if from_fork else 1},
        }
    )


class NeededTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.output = Path(directory.name) / "output"
        environment = mock.patch.dict(
            os.environ, {"GITHUB_OUTPUT": str(self.output), "GITHUB_REPOSITORY": "owner/app"}
        )
        environment.start()
        self.addCleanup(environment.stop)

    def needed(self, *arguments, artifacts=(), is_listing_broken=False):
        listing = "".join(f"{line}\n" for line in artifacts)
        side_effect = subprocess.CalledProcessError(1, "gh") if is_listing_broken else None
        with (
            mock.patch.object(
                ci_measure_main, "list_artifacts", return_value=listing, side_effect=side_effect
            ),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(ci_measure_main.main(list(arguments)), 0)
        return self.output.read_text().splitlines()[-1]

    def test_code_without_numbers_is_measured(self):
        others = [artifact("performance-bbb-env"), artifact("performance-aaaa-env")]
        self.assertEqual(
            self.needed("--code", "aaa", "--base-code", "bbb", artifacts=others), "needed=true"
        )

    def test_numbers_of_the_merged_pull_request_are_enough(self):
        self.assertEqual(
            self.needed(
                "--code", "aaa", "--base-code", "bbb", artifacts=[artifact("performance-aaa-env")]
            ),
            "needed=false",
        )

    def test_expired_numbers_and_numbers_from_forks_do_not_count(self):
        unusable = [
            artifact("performance-aaa-env", is_expired=True),
            artifact("performance-aaa-env", from_fork=True),
        ]
        self.assertEqual(
            self.needed("--code", "aaa", "--base-code", "bbb", artifacts=unusable), "needed=true"
        )

    def test_a_push_that_leaves_the_measured_code_alone_is_left_to_the_push_before_it(self):
        self.assertEqual(self.needed("--code", "aaa", "--base-code", "aaa"), "needed=false")

    def test_an_unknown_base_is_measured(self):
        self.assertEqual(self.needed("--code", "aaa", "--base-code", ""), "needed=true")

    def test_nothing_to_measure(self):
        self.assertEqual(self.needed("--code", "", "--base-code", ""), "needed=false")

    def test_a_listing_that_fails_measures(self):
        self.assertEqual(
            self.needed("--code", "aaa", "--base-code", "bbb", is_listing_broken=True),
            "needed=true",
        )

    def test_a_forced_measurement_ignores_what_exists(self):
        self.assertEqual(
            self.needed(
                "--code",
                "aaa",
                "--base-code",
                "aaa",
                "--force",
                artifacts=[artifact("performance-aaa-env")],
            ),
            "needed=true",
        )


class WorkflowTest(unittest.TestCase):
    """Numbers measured on main are only found, and only comparable, if they are made the same way
    as those of a pull request."""

    def setUp(self):
        self.checks = (WORKFLOWS / "checks.yml").read_text()
        self.measure = (WORKFLOWS / "measure-main.yml").read_text()

    def found(self, pattern, text):
        matches = set(re.findall(pattern, text))
        self.assertTrue(matches, pattern)
        return matches

    def test_both_build_with_the_same_settings_and_tools(self):
        for pattern in (
            r"CARGO_PROFILE_RELEASE_FAST_DEBUG: \S+",
            r"gungraun/setup-gungraun@\w+",
            r"cache-key: linux-performance",
            r'script/ci-performance build "\$\{RUNNER_TEMP\}/head"',
        ):
            with self.subTest(pattern):
                self.assertLessEqual(
                    self.found(pattern, self.measure), self.found(pattern, self.checks)
                )

    def test_the_numbers_get_the_name_that_pull_requests_look_for(self):
        self.assertIn("name: performance-${{ needs.plan.outputs.measured-base-code }}-", self.checks)
        self.assertIn("name: performance-${{ needs.plan.outputs.code }}-", self.measure)
        self.assertIn('script/ci-performance environment "${RUNNER_TEMP}/head"', self.measure)

    def test_it_runs_after_every_push_to_main(self):
        trigger = self.measure.split("\npermissions:")[0]
        self.assertRegex(trigger, r"  push:\n    branches:\n      - main\n  pull_request:")


if __name__ == "__main__":
    unittest.main()
