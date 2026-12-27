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
            self.needed("--code", "aaa", artifacts=others), "needed=true"
        )

    def test_numbers_of_the_merged_pull_request_are_enough(self):
        self.assertEqual(
            self.needed(
                "--code", "aaa", artifacts=[artifact("performance-aaa-env")]
            ),
            "needed=false",
        )

    def test_numbers_of_only_one_part_are_not_enough(self):
        editor = artifact("performance-aaa-editor-env")
        window = artifact("performance-aaa-agents_and_window-other")
        self.assertEqual(self.needed("--code", "aaa", artifacts=[editor]), "needed=true")
        self.assertEqual(self.needed("--code", "aaa", artifacts=[editor, window]), "needed=false")

    def test_expired_numbers_and_numbers_from_forks_do_not_count(self):
        unusable = [
            artifact("performance-aaa-env", is_expired=True),
            artifact("performance-aaa-env", from_fork=True),
        ]
        self.assertEqual(
            self.needed("--code", "aaa", artifacts=unusable), "needed=true"
        )

    def test_nothing_to_measure(self):
        self.assertEqual(self.needed("--code", ""), "needed=false")

    def test_a_listing_that_fails_measures(self):
        self.assertEqual(
            self.needed("--code", "aaa", is_listing_broken=True),
            "needed=true",
        )

    def test_a_forced_measurement_ignores_what_exists(self):
        self.assertEqual(
            self.needed(
                "--code",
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
        self.performance = (WORKFLOWS / "performance.yml").read_text()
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
                    self.found(pattern, self.measure), self.found(pattern, self.performance)
                )

    def test_every_push_is_looked_up_by_its_own_code(self):
        # The code of HEAD^1 that ci-plan names is built with the settings of HEAD, so it equals
        # the code of HEAD after a push that only changes those.
        self.assertNotIn("measured-base-code", self.measure)

    def test_the_numbers_get_the_name_that_pull_requests_look_for(self):
        self.assertIn(
            "name: performance-${{ needs.plan.outputs.measured-code }}-", self.performance
        )
        self.assertIn(
            "name: performance-${{ needs.plan.outputs.measured-base-code }}-", self.performance
        )
        self.assertIn("name: performance-${{ needs.plan.outputs.code }}-", self.measure)
        self.assertIn('script/ci-performance environment "${RUNNER_TEMP}/head"', self.measure)
        self.assertIn('script/ci-performance environment "${RUNNER_TEMP}/head"', self.performance)

    def test_only_one_push_to_main_waits_and_a_started_one_finishes(self):
        # GitHub keeps one waiting run for each group and replaces it with a newer one.
        self.assertIn(
            "group: ${{ github.workflow }}-${{ github.event_name == 'push' && 'main' || github.ref }}",
            self.measure,
        )
        self.assertIn("cancel-in-progress: ${{ github.event_name == 'pull_request' }}", self.measure)

    def test_the_measuring_job_is_named_after_the_code_that_pull_requests_wait_for(self):
        self.assertIn("name: Measure ${{ needs.plan.outputs.code }}", self.measure)
        self.assertIn('--wait-for "$MEASURED_BASE_CODE"', self.performance)

    def test_every_scenario_is_measured_in_one_of_the_parts(self):
        scenarios = "crates/performance_checks/benches/foreground.rs"
        source = (SCRIPT_DIRECTORY.parent / scenarios).read_text()
        groups = re.search(r"library_benchmark_groups = \[(.+)\]", source)[1].split(", ")
        parts = re.findall(r"GUNGRAUN_FILTER: foreground::(\w+)::\*", self.performance)
        self.assertEqual(sorted(parts), sorted(groups))
        self.assertEqual(sorted(parts), sorted(ci_measure_main.PARTS))
        for part in parts:
            self.assertIn(f"name: Performance ({part})", self.performance)
            self.assertIn(f"GUNGRAUN_FILTER: foreground::{part}::*", self.performance)
            self.assertIn(f"MEASURED_PART: {part}", self.performance)

    def test_the_programs_are_built_once_and_downloaded_by_the_measurements(self):
        build = re.search(r"\n  build:\n(.*?)(?=\n  [\w-]+:\n)", self.performance, re.DOTALL)[1]
        self.assertIn(
            'script/ci-performance build "${RUNNER_TEMP}/head" --programs foreground memory frames',
            build,
        )
        self.assertIn("tar --create", build)
        self.assertIn("name: performance-programs", build)
        memory = re.search(r"\n  memory:\n(.*?)(?=\n  [\w-]+:\n|\Z)", self.performance, re.DOTALL)[1]
        self.assertIn("name: performance-programs", memory)
        self.assertNotIn('script/ci-performance build "${RUNNER_TEMP}/head"', memory)
        self.assertNotIn("cargo test", memory)
        self.assertNotIn("uses: ./.github/actions/setup-rust", memory)
        editor = re.search(r"\n  editor:\n(.*?)(?=\n  [\w-]+:\n|\Z)", self.performance, re.DOTALL)[1]
        self.assertIn("steps: &performance_steps", editor)
        self.assertIn("name: performance-programs", editor)
        self.assertEqual(editor.count("${{ env.MEASURED_PART }}"), 2)
        self.assertNotIn('script/ci-performance build "${RUNNER_TEMP}/head"', editor)
        self.assertNotIn("cargo test", editor)
        self.assertRegex(
            editor,
            r"if: .*steps\.base\.outputs\.found == 'false'[\s\S]*?uses: \./\.github/actions/setup-rust",
        )
        agents = re.search(
            r"\n  agents_and_window:\n(.*?)(?=\n  [\w-]+:\n|\Z)", self.performance, re.DOTALL
        )[1]
        self.assertIn("steps: *performance_steps", agents)
        self.assertNotIn("steps: &performance_steps", agents)

    def test_it_runs_after_every_push_to_main(self):
        trigger = self.measure.split("\npermissions:")[0]
        self.assertRegex(trigger, r"  push:\n    branches:\n      - main\n  pull_request:")


if __name__ == "__main__":
    unittest.main()
