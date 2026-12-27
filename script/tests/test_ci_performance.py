import contextlib
import io
import json
import os
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from script_loader import load_script

ci_performance = load_script("ci-performance")

NUMBERS = "foreground/file/open_file.lines_1k/callgrind.open_file.lines_1k"

REGRESSED = """foreground::file::open_file lines_1k:(1_000)
  Baselines:                 head|base
  Instructions:              1207|607   (+98.8468%) [+1.98847x]

Regressions:

  foreground::file::open_file lines_1k:
    Callgrind: Instructions (607 -> 1207): +98.8468% exceeds limit of +10.0000%
  foreground::diff::open_diff files_10:
    Callgrind: Instructions (100 -> 200): +100.000% exceeds limit of +10.0000%

Gungraun result: Regressed. 1 without regressions; 2 regressed; 0 filtered
"""


class PerformanceTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.executable = self.directory / "foreground"
        self.summary = self.directory / "summary"
        environment = mock.patch.dict(
            os.environ,
            {
                "GITHUB_STEP_SUMMARY": str(self.summary),
                "GITHUB_REPOSITORY": "owner/app",
                "GITHUB_OUTPUT": str(self.directory / "output"),
            },
        )
        environment.start()
        self.addCleanup(environment.stop)

    def program(self, body):
        self.executable.write_text(f"#!/usr/bin/env bash\nset -eu\n{body}\n")
        self.executable.chmod(0o755)
        return self.executable

    def numbers(self, name, content, scenario=NUMBERS):
        directory = self.directory / name
        for kind in ("out", "log"):
            file = directory / f"{scenario}.{kind}.base@measured"
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(content)
        return directory

    def run_script(self, *arguments):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            status = ci_performance.main([str(argument) for argument in arguments])
        return status, output.getvalue()

    def compare(self, body, head=None, base=None):
        return self.run_script(
            "compare",
            self.program(body),
            "--head",
            head or self.numbers("head", "new"),
            "--base",
            base or self.numbers("base", "old"),
        )


class CompareTest(PerformanceTest):
    def test_each_side_is_compared_under_its_own_name(self):
        status, output = self.compare(
            f'echo "$* $(cat "$GUNGRAUN_HOME/{NUMBERS}.out.base@head") '
            f'$(cat "$GUNGRAUN_HOME/{NUMBERS}.out.base@base")"'
        )
        self.assertEqual(status, 0)
        self.assertIn("--bench --load-baseline=head --baseline=base new old", output)

    def test_every_slower_scenario_gets_its_own_error(self):
        status, output = self.compare(f"cat <<'END'\n{REGRESSED}END\nexit 3")
        self.assertEqual(status, 1)
        self.assertIn(
            "::error title=Slower::file::open_file lines_1k: Instructions (607 -> 1207): "
            "+98.8468% exceeds limit of +10.0000%",
            output,
        )
        self.assertIn("::error title=Slower::diff::open_diff files_10: ", output)
        self.assertIn("file::open_file lines_1k", self.summary.read_text())

    def test_a_comparison_that_breaks_is_an_error(self):
        status, output = self.compare("echo broken; exit 1")
        self.assertEqual(status, 1)
        self.assertIn("::error::The comparison ended with status 1", output)

    def test_missing_numbers_of_the_base_branch_are_an_error(self):
        status, output = self.compare("true", base=self.directory / "missing")
        self.assertEqual(status, 1)
        self.assertIn("::error::The two versions have no scenario in common", output)

    def test_numbers_without_a_common_scenario_are_an_error(self):
        other = self.numbers("base", "old", NUMBERS.replace("open_file", "other"))
        status, output = self.compare("true", base=other)
        self.assertEqual(status, 1)
        self.assertIn("::error::The two versions have no scenario in common", output)

    def test_a_new_scenario_needs_no_number_of_the_base(self):
        head = self.numbers("head", "new")
        self.numbers("head", "new", NUMBERS.replace("open_file", "other"))
        self.assertEqual(self.compare("true", head=head)[0], 0)


class MeasureTest(PerformanceTest):
    def test_all_scenarios_run_at_the_same_time_and_the_numbers_are_kept(self):
        numbers = self.directory / "numbers"
        status, output = self.run_script(
            "measure",
            self.program('echo "$*"; touch "$GUNGRAUN_HOME/a.out.base@measured"'),
            "--numbers",
            numbers,
        )
        self.assertEqual(status, 0)
        self.assertIn("--bench --save-baseline=measured --parallel=auto", output)
        self.assertTrue((numbers / "a.out.base@measured").exists())

    def test_only_the_totals_are_kept(self):
        numbers = self.directory / "numbers"
        profile = "version: 1\nevents: Ir\nsummary: 70\n\nfn=(1) draw\n0 60\n\ntotals: 70\n"
        self.run_script(
            "measure",
            self.program(f"printf '{profile}' > \"$GUNGRAUN_HOME/a.out.base@measured\""),
            "--numbers",
            numbers,
        )
        self.assertEqual(
            (numbers / "a.out.base@measured").read_text(),
            "version: 1\nevents: Ir\nsummary: 70\n\ntotals: 70\n",
        )

    def test_a_scenario_that_crashes_fails_the_measurement(self):
        status, output = self.run_script(
            "measure", self.program("exit 1"), "--numbers", self.directory / "numbers"
        )
        self.assertEqual(status, 1)
        self.assertIn("::error::", output)


class BuildTest(PerformanceTest):
    def program_file(self, name):
        path = self.directory / "target" / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(f"#!/usr/bin/env bash\necho {name}\n")
        path.chmod(0o755)
        return path

    def run_build(self, programs, messages):
        commands = []

        def run(command, **options):
            commands.append(command)
            return subprocess.CompletedProcess(
                command, 0, "\n".join(json.dumps(message) for message in messages).encode()
            )

        with mock.patch.object(ci_performance.subprocess, "run", side_effect=run):
            status, output = self.run_script("build", self.directory / "head", "--programs", *programs)
        self.assertEqual(status, 0, output)
        self.assertEqual(len(commands), 1)
        return commands[0]

    def test_all_programs_are_built_with_one_cargo_command(self):
        files = {name: self.program_file(name) for name in ci_performance.PROGRAMS}
        messages = [
            {
                "reason": "compiler-artifact",
                "target": {"name": name},
                "executable": str(files[name]),
            }
            for name in ci_performance.PROGRAMS
        ]
        command = self.run_build(list(ci_performance.PROGRAMS), messages)
        self.assertEqual(
            command,
            [
                "cargo",
                "build",
                "--locked",
                "--package",
                "performance_checks",
                "--features",
                "bench-support",
                "--profile",
                "release-fast",
                "--bench",
                "foreground",
                "--test",
                "memory",
                "--test",
                "frames",
                "--message-format=json-render-diagnostics",
            ],
        )
        for name, target in (
            ("foreground", self.directory / "head"),
            ("memory", self.directory / "memory"),
            ("frames", self.directory / "frames"),
        ):
            self.assertEqual(target.read_text(), files[name].read_text())
            self.assertTrue(os.access(target, os.X_OK))

    def test_the_default_builds_only_the_benchmark(self):
        foreground = self.program_file("foreground")
        command = self.run_build(
            ["foreground"],
            [
                {
                    "reason": "compiler-artifact",
                    "target": {"name": "foreground"},
                    "executable": str(foreground),
                }
            ],
        )
        self.assertEqual(command.count("--bench"), 1)
        self.assertNotIn("--test", command)
        self.assertTrue((self.directory / "head").exists())
        self.assertFalse((self.directory / "memory").exists())


class RunTest(PerformanceTest):
    def test_a_program_runs_in_the_package_with_the_manifest_path(self):
        result = self.directory / "result"
        program = self.program(
            f'printf "%s\\n%s\\n" "$PWD" "$CARGO_MANIFEST_DIR" > "{result}"'
        )
        status, _ = self.run_script("run", program)
        self.assertEqual(status, 0)
        package = ci_performance.REPOSITORY_ROOT / "crates" / "performance_checks"
        self.assertEqual(result.read_text().splitlines(), [str(package), str(package)])

    def test_a_failing_program_fails_the_step(self):
        status, _ = self.run_script("run", self.program("exit 3"))
        self.assertEqual(status, 3)


class RunnerVersionTest(unittest.TestCase):
    def test_the_version_comes_from_cargo_lock(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.lock").write_text(
                'version = 4\n\n[[package]]\nname = "gungraun"\nversion = "0.20.2"\n'
            )
            output = io.StringIO()
            with mock.patch.object(ci_performance, "REPOSITORY_ROOT", root):
                with contextlib.redirect_stdout(output):
                    status = ci_performance.main(["runner-version"])
        self.assertEqual(status, 0)
        self.assertEqual(output.getvalue().strip(), "0.20.2")


class FindTest(PerformanceTest):
    def artifact(self, identifier, created_at, expired=False, head_repository=1):
        return {
            "id": identifier,
            "created_at": created_at,
            "expired": expired,
            "workflow_run": {"repository_id": 1, "head_repository_id": head_repository},
        }

    def find(self, artifacts, downloadable=True):
        downloads = []

        def github(path):
            if path.endswith("/zip"):
                downloads.append(path.split("/")[-2])
                if not downloadable:
                    raise subprocess.CalledProcessError(1, "gh")
                content = io.BytesIO()
                with zipfile.ZipFile(content, "w") as archive:
                    archive.writestr(f"{NUMBERS}.out.base@measured", "old")
                return content.getvalue()
            self.assertIn("name=performance-key", path)
            return json.dumps({"artifacts": artifacts}).encode()

        numbers = self.directory / "numbers"
        with mock.patch.object(ci_performance, "github", github):
            status, output = self.run_script("find", "performance-key", "--numbers", numbers)
        self.assertEqual(status, 0)
        return output, downloads, numbers

    def test_the_newest_numbers_of_this_repository_are_used(self):
        output, downloads, numbers = self.find(
            [
                self.artifact(1, "2026-01-01T00:00:00Z"),
                self.artifact(2, "2026-01-03T00:00:00Z"),
                self.artifact(3, "2026-01-04T00:00:00Z", expired=True),
                self.artifact(4, "2026-01-05T00:00:00Z", head_repository=2),
            ]
        )
        self.assertEqual(downloads, ["2"])
        self.assertIn("found=true", output)
        self.assertEqual((numbers / f"{NUMBERS}.out.base@measured").read_text(), "old")

    def test_missing_numbers_are_measured_again(self):
        self.assertIn("found=false", self.find([])[0])

    def test_numbers_of_all_parts_are_used_when_the_part_has_none(self):
        searches = []

        def github(path):
            if path.endswith("/zip"):
                content = io.BytesIO()
                with zipfile.ZipFile(content, "w") as archive:
                    archive.writestr(f"{NUMBERS}.out.base@measured", "old")
                return content.getvalue()
            searches.append(path.partition("name=")[2].partition("&")[0])
            usable = [self.artifact(1, "2026-01-01T00:00:00Z")] if searches[-1] == "all" else []
            return json.dumps({"artifacts": usable}).encode()

        numbers = self.directory / "numbers"
        with mock.patch.object(ci_performance, "github", github):
            _, output = self.run_script("find", "part", "all", "other", "--numbers", numbers)
        self.assertEqual(searches, ["part", "all"])
        self.assertIn("found=true", output)

    def test_a_failed_download_measures_again_instead_of_failing(self):
        output, _, _ = self.find([self.artifact(1, "2026-01-01T00:00:00Z")], downloadable=False)
        self.assertIn("found=false", output)


class WaitTest(PerformanceTest):
    """Numbers that "Measure main" is taking right now are waited for, not measured a second time."""

    def find(self, job_states, found_after):
        """`job_states` is what each look at the measuring jobs sees, `found_after` the number of
        searches for the numbers that find nothing."""
        states = iter(job_states)
        searches = []

        def github(path):
            if path.endswith("/zip"):
                content = io.BytesIO()
                with zipfile.ZipFile(content, "w") as archive:
                    archive.writestr(f"{NUMBERS}.out.base@measured", "old")
                return content.getvalue()
            if "measure-main.yml/runs" in path:
                return json.dumps({"workflow_runs": [{"id": 5}]}).encode()
            if "/jobs" in path:
                name, status = next(states, ("Measure aaa", "in_progress"))
                return json.dumps({"jobs": [{"name": name, "status": status}]}).encode()
            searches.append(path)
            usable = {
                "id": 1,
                "created_at": "2026-01-01T00:00:00Z",
                "expired": False,
                "workflow_run": {"repository_id": 1, "head_repository_id": 1},
            }
            return json.dumps({"artifacts": [usable] if len(searches) > found_after else []}).encode()

        clock = iter(range(0, 100000, 60))
        with mock.patch.object(ci_performance, "github", github):
            with mock.patch.object(ci_performance.time, "sleep") as sleep:
                with mock.patch.object(ci_performance.time, "monotonic", lambda: next(clock)):
                    status, output = self.run_script(
                        "find", "performance-key", "--numbers", self.directory / "numbers",
                        "--wait-for", "aaa",
                    )  # fmt: skip
        self.assertEqual(status, 0)
        return output, sleep.call_count

    def test_a_running_measurement_of_the_same_code_is_waited_for(self):
        running = ("Measure aaa", "in_progress")
        output, waited = self.find([running, running, ("Measure aaa", "completed")], found_after=1)
        self.assertIn("found=true", output)
        self.assertEqual(waited, 2)

    def test_another_code_or_a_job_without_a_runner_is_not_waited_for(self):
        for state in (("Measure bbb", "in_progress"), ("Measure aaa", "queued")):
            with self.subTest(state):
                output, waited = self.find([state], found_after=9)
                self.assertIn("found=false", output)
                self.assertEqual(waited, 0)

    def test_waiting_has_a_limit(self):
        output, waited = self.find([], found_after=9)
        self.assertIn("found=false", output)
        self.assertLess(waited, 20)


class CheckComparisonTest(PerformanceTest):
    # Compares like gungraun: over 10% more than the base is a regression.
    COMPARISON = f"""
        count() {{ sed -n 's/^totals: //p' "$GUNGRAUN_HOME/{NUMBERS}.out.base@$1"; }}
        head="$(count head)" base="$(count base)"
        if [ $((head * 100)) -gt $((base * LIMIT)) ]; then
            printf '  foreground::file::open_file lines_1k:\n    Callgrind: slower\n'
            exit 3
        fi
    """

    def check(self, body, content="summary: 1000\n\ntotals: 1000\n"):
        numbers = self.numbers("numbers", content)
        # Callgrind writes a file for every thread.
        other_thread = NUMBERS.replace("callgrind.", "callgrind.t2.")
        self.assertNotEqual(other_thread, NUMBERS)
        self.numbers("numbers", content, other_thread)
        result = self.run_script("check-comparison", self.program(body), "--numbers", numbers)
        self.assertEqual((numbers / f"{NUMBERS}.out.base@measured").read_text(), content)
        return result

    def test_a_comparison_that_finds_slower_scenarios_passes(self):
        status, output = self.check(self.COMPARISON.replace("LIMIT", "110"))
        self.assertEqual(status, 0, output)
        self.assertIn("5% slower: 0 of 1 scenarios fail", output)
        self.assertIn("15% slower: 1 of 1 scenarios fail", output)

    def test_a_comparison_that_never_fails_is_an_error(self):
        status, output = self.check("true")
        self.assertEqual(status, 1)
        self.assertIn("::error::The comparison is broken: with numbers that are 15% higher", output)

    def test_a_comparison_that_always_fails_is_an_error(self):
        status, output = self.check(self.COMPARISON.replace("LIMIT", "100"))
        self.assertEqual(status, 1)
        self.assertIn("::error::The comparison is broken: with numbers that are 5% higher", output)

    def test_missing_numbers_are_an_error(self):
        (self.directory / "empty").mkdir()
        status, _ = self.run_script(
            "check-comparison", self.program("true"), "--numbers", self.directory / "empty"
        )
        self.assertEqual(status, 1)


class BuildBaseTest(PerformanceTest):
    def setUp(self):
        super().setUp()
        self.root = self.directory / "checkout"
        self.scenarios = self.root / "crates/performance_checks"
        self.scenarios.mkdir(parents=True)
        self.git("init", "--quiet")
        self.commit({"code": "old", "crates/performance_checks/removed": "old"})
        (self.scenarios / "removed").unlink()
        self.commit({"code": "new", "crates/performance_checks/scenario": "new"})
        self.outputs = self.directory / "outputs"
        for patch in (
            mock.patch.object(ci_performance, "REPOSITORY_ROOT", self.root),
            mock.patch.object(ci_performance, "compiled_benchmark", self.compile),
            mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(self.outputs)}),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        self.new_scenarios_compile = True

    def git(self, *arguments):
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.com"]
        subprocess.run(["git", *identity, *arguments], cwd=self.root, check=True)

    def commit(self, files):
        for path, content in files.items():
            (self.root / path).write_text(content)
        self.git("add", "--all")
        self.git("-c", "commit.gpgsign=false", "commit", "--quiet", "--message", "change")

    def checkout_state(self):
        scenarios = sorted(path.name for path in self.scenarios.iterdir())
        return f"{(self.root / 'code').read_text()} {' '.join(scenarios)}"

    def compile(self):
        if (self.scenarios / "scenario").exists() and not self.new_scenarios_compile:
            return None
        self.executable.write_text(self.checkout_state())
        return str(self.executable)

    def build_base(self):
        output = self.directory / "base"
        status, _ = self.run_script("build-base", output, "--revision", "HEAD^1")
        self.assertEqual(status, 0)
        self.assertEqual(self.checkout_state(), "new scenario")
        return output.read_text(), self.outputs.read_text()

    def test_old_code_is_measured_with_the_new_scenarios(self):
        self.assertEqual(self.build_base(), ("old scenario", "scenarios=head\n"))

    def test_scenarios_that_need_the_new_code_fall_back_to_the_old_ones(self):
        self.new_scenarios_compile = False
        self.assertEqual(self.build_base(), ("old removed", "scenarios=base\n"))


class EnvironmentTest(unittest.TestCase):
    def test_only_the_processor_and_the_libraries_count(self):
        diagnostics = 'env_filtered[0x1]="A"\nuname.release="{kernel}"\nx86.cpu_features.isa_1={isa}\n'
        libraries = {"/lib/libc.so.6": "aa"}

        def key(kernel="6", isa="0x7", libraries=libraries):
            return ci_performance.environment_key(
                diagnostics.format(kernel=kernel, isa=isa), libraries, ["valgrind-3"]
            )

        self.assertEqual(key(), key(kernel="7"))
        self.assertNotEqual(key(), key(isa="0xf"))
        self.assertNotEqual(key(), key(libraries={"/lib/libc.so.6": "bb"}))

    def test_a_processor_that_is_not_described_is_an_error(self):
        with self.assertRaises(SystemExit):
            ci_performance.environment_key("uname.release=6\n", {}, [])


if __name__ == "__main__":
    unittest.main()
