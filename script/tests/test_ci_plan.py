import contextlib
import io
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from script_loader import load_script

ci_plan = load_script("ci-plan")

LOCKFILE = """version = 4

[[package]]
name = "engine"
version = "0.1.0"
dependencies = ["parser", "testkit"]

[[package]]
name = "helper"
version = "0.1.0"

[[package]]
name = "panel"
version = "0.1.0"
dependencies = ["engine"]

[[package]]
name = "parser"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "aa"
dependencies = ["tokens"]

[[package]]
name = "testkit"
version = "0.1.0"
dependencies = ["helper"]

[[package]]
name = "tokens"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "bb"

[[package]]
name = "ui"
version = "0.1.0"

[[package]]
name = "zed"
version = "1.0.0"
dependencies = ["panel"]
"""

ENGINE_SOURCE = """mod gears;
#[cfg(any(test, feature = "test-support"))]
pub mod test;
#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

pub fn start() {}

#[cfg(test)]
mod inline_tests {
    #[test]
    fn starts() {}
}
"""

NEXTEST_CONFIG = """[profile.default]
retries = 0

[profile.macos]
default-filter = 'package(engine)'
"""

MEMBERS = ("engine", "helper", "panel", "testkit", "ui", "zed")


def manifest(name, version="0.1.0", dependencies=""):
    return (
        f'[package]\nname = "{name}"\nversion = "{version}"\nedition = "2021"\n'
        f'[lib]\npath = "src/{name}.rs"\n{dependencies}'
    )


FILES = {
    "Cargo.toml": '[workspace]\nresolver = "2"\nmembers = ["crates/*"]\n'
    '[workspace.dependencies]\nparser = "1"\ntokens = "1"\n',
    "Cargo.lock": LOCKFILE,
    ".config/nextest.toml": NEXTEST_CONFIG,
    ".github/workflows/checks.yml": "name: Checks\n",
    ".github/workflows/performance.yml": "name: Performance\n",
    ".github/workflows/run-checks.yml": "name: Run checks\n",
    ".github/workflows/script-tests.yml": "name: Script tests\n",
    ".github/workflows/build-macos.yml": "name: Build macOS\n",
    "docs/guide.md": "Guide\n",
    "crates/engine/Cargo.toml": manifest(
        "engine",
        dependencies='[dependencies]\nparser.workspace = true\n'
        '[dev-dependencies]\ntestkit = { path = "../testkit" }\n',
    ),
    "crates/engine/src/engine.rs": ENGINE_SOURCE,
    "crates/engine/src/engine_tests.rs": "mod deep;\n",
    "crates/engine/src/deep.rs": "#[test]\nfn deep() {}\n",
    "crates/engine/src/gears.rs": "pub fn turn() {}\n",
    "crates/engine/src/test.rs": "pub fn fixture() {}\n",
    "crates/engine/tests/integration.rs": "#[test]\nfn whole() {}\n",
    "crates/helper/Cargo.toml": manifest("helper"),
    "crates/helper/src/helper.rs": "",
    "crates/panel/Cargo.toml": manifest(
        "panel", dependencies='[dependencies]\nengine = { path = "../engine" }\n'
    ),
    "crates/panel/src/panel.rs": "",
    "crates/testkit/Cargo.toml": manifest(
        "testkit", dependencies='[dependencies]\nhelper = { path = "../helper" }\n'
    ),
    "crates/testkit/src/testkit.rs": "",
    "crates/ui/Cargo.toml": manifest("ui"),
    "crates/ui/src/ui.rs": "",
    "crates/zed/Cargo.toml": manifest(
        "zed", "1.0.0", '[dependencies]\npanel = { path = "../panel" }\n'
    ),
    "crates/zed/src/zed.rs": "",
}


class PlanTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        for path, content in FILES.items():
            self.write(path, content)
        subprocess.run(["git", "init", "--quiet"], cwd=self.root, check=True)
        self.base = self.snapshot()

    def write(self, path, content):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")

    def append(self, path, content="\n// changed\n"):
        self.write(path, (self.root / path).read_text(encoding="utf-8") + content)

    def replace(self, path, old, new):
        text = (self.root / path).read_text(encoding="utf-8")
        self.assertIn(old, text)
        self.write(path, text.replace(old, new, 1))

    def snapshot(self):
        return ci_plan.take_snapshot(self.root)

    def retested(self):
        head = self.snapshot()
        return {name for name in MEMBERS if head.test_key(name) != self.base.test_key(name)}

    def pending_jobs(self):
        return set(ci_plan.pending_checks(self.snapshot(), self.base, frozenset()).jobs)

    def raise_version(self, package, old, new, manifest=True, lockfile=True):
        if manifest:
            self.replace(f"crates/{package}/Cargo.toml", f'version = "{old}"', f'version = "{new}"')
        if lockfile:
            entry = f'name = "{package}"\nversion = '
            self.replace("Cargo.lock", f'{entry}"{old}"', f'{entry}"{new}"')

    def rerun_jobs(self):
        head = self.snapshot()
        return {
            job for job in ("format", "check-app", "clippy") if head.job_key(job) != self.base.job_key(job)
        }


class SelectionTest(PlanTest):
    def test_nothing_changed(self):
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.rerun_jobs(), set())

    def test_shipped_code_retests_every_crate_built_on_it(self):
        self.append("crates/engine/src/gears.rs")
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})
        self.assertEqual(self.rerun_jobs(), {"format", "check-app", "clippy"})

    def test_a_test_module_retests_only_its_crate(self):
        self.append("crates/engine/src/engine_tests.rs")
        self.assertEqual(self.retested(), {"engine"})
        self.assertEqual(self.rerun_jobs(), {"format", "clippy"})

    def test_a_module_inside_a_test_module_retests_only_its_crate(self):
        self.write("crates/engine/src/engine_tests.rs", "#[path = \"deep.rs\"]\nmod deep;\n")
        self.base = self.snapshot()
        self.append("crates/engine/src/deep.rs")
        self.assertEqual(self.retested(), {"engine"})

    def test_an_inline_test_module_retests_only_its_crate(self):
        self.replace("crates/engine/src/engine.rs", "fn starts() {}", "fn starts() { super::start() }")
        self.assertEqual(self.retested(), {"engine"})

    def test_code_beside_an_inline_test_module_retests_dependents(self):
        self.replace("crates/engine/src/engine.rs", "pub fn start() {}", "pub fn start() { }")
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_an_integration_test_retests_only_its_crate(self):
        self.append("crates/engine/tests/integration.rs")
        self.assertEqual(self.retested(), {"engine"})

    def test_a_test_support_module_retests_dependents(self):
        self.append("crates/engine/src/test.rs")
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_a_module_that_stops_being_test_only_retests_dependents(self):
        self.replace(
            "crates/engine/src/engine.rs",
            '#[cfg(test)]\n#[path = "engine_tests.rs"]',
            '#[path = "engine_tests.rs"]',
        )
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_a_dev_dependency_reaches_only_the_crate_that_tests_with_it(self):
        self.append("crates/helper/src/helper.rs")
        self.assertEqual(self.retested(), {"helper", "testkit", "engine"})

    def test_a_deleted_file_retests_dependents(self):
        (self.root / "crates/engine/src/gears.rs").unlink()
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_without_lints_of_our_own_there_is_nothing_to_test(self):
        self.assertIsNone(self.base.job_key("lint-tests"))


class ManifestTest(PlanTest):
    def test_raising_the_app_version_repeats_nothing(self):
        self.raise_version("zed", "1.0.0", "1.1.0")
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.pending_jobs(), set())

    def test_a_version_that_only_one_of_the_two_files_has_is_checked(self):
        # `cargo --locked` refuses such a state, so it has to reach a job that runs it.
        for changed in ({"lockfile": False}, {"manifest": False}):
            with self.subTest(changed):
                self.raise_version("zed", "1.0.0", "1.1.0", **changed)
                self.assertIn("zed", self.retested())
                self.assertIn("clippy", self.pending_jobs())
                for path in ("Cargo.lock", "crates/zed/Cargo.toml"):
                    self.write(path, FILES[path])

    def test_another_change_of_the_app_manifest_still_counts(self):
        self.append("crates/zed/Cargo.toml", "\n[package.metadata.changed]\n")
        self.assertIn("zed", self.retested())

    def test_the_version_of_another_crate_counts(self):
        self.raise_version("panel", "0.1.0", "0.2.0")
        self.assertIn("panel", self.retested())

    def test_a_locked_dependency_retests_the_crates_that_reach_it(self):
        self.replace("Cargo.lock", 'checksum = "bb"', 'checksum = "cc"')
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_a_workspace_dependency_retests_the_crates_that_use_it(self):
        self.replace("Cargo.toml", 'parser = "1"', 'parser = { version = "1", features = ["fast"] }')
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_an_unused_workspace_dependency_retests_nothing(self):
        self.replace("Cargo.toml", 'tokens = "1"', 'tokens = "1.0"')
        self.assertEqual(self.retested(), set())

    def test_formatting_and_lengths_are_checked_for_every_rust_file(self):
        key = self.base.job_key("format")
        for path in (
            "tooling/perf/src/main.rs",
            "tooling/lints/src/lib.rs",
            "extensions/test-extension/src/lib.rs",
            "script/ui-tests/demo-project/main.rs",
            "crates/engine/tests/integration.rs",
            "loq.toml",
        ):
            with self.subTest(path):
                self.write(path, "// one more line\n")
                changed = self.snapshot().job_key("format")
                self.assertNotEqual(changed, key)
                key = changed

    def test_unused_dependencies_are_checked_when_only_a_manifest_changed(self):
        self.append("crates/engine/Cargo.toml", "\n[package.metadata.changed]\n")
        self.assertNotEqual(
            self.snapshot().job_key("unused-dependencies"),
            self.base.job_key("unused-dependencies"),
        )

    def test_only_the_locked_versions_and_its_settings_need_an_audit(self):
        def needs_audit():
            return self.snapshot().job_key("audit") != self.base.job_key("audit")

        self.append("crates/engine/src/gears.rs")
        self.assertFalse(needs_audit())
        self.append("Cargo.lock", "\n# changed\n")
        self.assertTrue(needs_audit())
        self.write("Cargo.lock", FILES["Cargo.lock"])
        self.assertFalse(needs_audit())
        self.write(".cargo/audit.toml", "[advisories]\n")
        self.assertTrue(needs_audit())

    def test_a_build_profile_retests_everything(self):
        self.append("Cargo.toml", "\n[profile.dev]\nopt-level = 1\n")
        self.assertEqual(self.retested(), set(MEMBERS))


class ConfigurationTest(PlanTest):
    def test_documentation_and_the_macos_build_retest_nothing(self):
        self.append("docs/guide.md")
        self.append(".github/workflows/build-macos.yml")
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.rerun_jobs(), set())

    def test_the_checks_workflow_retests_everything(self):
        self.append(".github/workflows/checks.yml")
        self.assertEqual(self.retested(), set(MEMBERS))

    def test_an_unknown_file_retests_everything(self):
        self.write("surprise.bin", "?")
        self.assertEqual(self.retested(), set(MEMBERS))

    def test_the_list_of_macos_tests_does_not_matter_on_linux(self):
        self.replace(".config/nextest.toml", "package(engine)", "package(panel)")
        self.assertEqual(self.retested(), set())

    def test_other_nextest_settings_retest_everything(self):
        self.replace(".config/nextest.toml", "retries = 0", "retries = 1")
        self.assertEqual(self.retested(), set(MEMBERS))


class UnreadFileTest(PlanTest):
    """Files that only some checks read, or none."""

    def test_markdown_inside_a_crate_runs_nothing(self):
        for path in ("crates/engine/README.md", "crates/engine/docs/guide.md"):
            self.write(path, "Guide\n")
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.pending_jobs(), set())

    def test_a_readme_that_documents_a_crate_is_checked_with_that_crate_only(self):
        self.write("crates/engine/README.md", "Guide\n")
        self.append("crates/engine/src/engine.rs", '#![doc = include_str!("../README.md")]\n')
        self.base = self.snapshot()
        self.append("crates/engine/README.md", "```\nengine::start();\n```\n")
        # Its examples are doctests.
        self.assertEqual(self.retested(), {"engine"})
        self.assertIn("clippy", self.pending_jobs())
        self.assertNotIn("check-app", self.pending_jobs())

    def test_markdown_that_the_program_contains_counts_like_code(self):
        self.write("crates/engine/src/prompt.md", "Hello\n")
        self.append(
            "crates/engine/src/gears.rs", 'pub const PROMPT: &str = include_str!("prompt.md");\n'
        )
        self.base = self.snapshot()
        self.append("crates/engine/src/prompt.md", "again\n")
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_markdown_in_an_embedded_folder_counts(self):
        self.write("crates/engine/embedded/help.md", "Help\n")
        self.append(
            "crates/engine/src/gears.rs",
            'util::fs_embed! { struct Help, crate_relative = "embedded", }\n',
        )
        self.base = self.snapshot()
        self.append("crates/engine/embedded/help.md", "more\n")
        self.assertEqual(self.retested(), {"engine", "panel", "zed"})

    def test_the_settings_of_the_audit_run_only_the_audit(self):
        for path in (".cargo/audit.toml", "deny.toml"):
            with self.subTest(path):
                self.write(path, "[advisories]\n")
                self.assertEqual(self.retested(), set())
                self.assertEqual(self.pending_jobs(), {"audit"})
                self.base = self.snapshot()

    def test_another_cargo_setting_still_retests_everything(self):
        self.write(".cargo/config.toml", "[build]\n")
        self.assertEqual(self.retested(), set(MEMBERS))

    def test_the_formatter_settings_run_only_the_format_check(self):
        self.write("rustfmt.toml", 'edition = "2024"\n')
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.pending_jobs(), {"format"})

    def test_the_checks_of_the_hooks_run_only_the_format_check(self):
        for path in (
            "sgconfig.yml",
            "tooling/fast-lints/src/pipeline.js",
            "tooling/fast-lints/src/tools/lizard.js",
            ".claude/settings.json",
            ".codex/hooks.json",
            ".omp/extensions/lint-changed.js",
        ):
            with self.subTest(path):
                self.write(path, "changed")
                self.assertEqual(self.retested(), set())
                self.assertEqual(self.pending_jobs(), {"format"})
                self.base = self.snapshot()

    def test_what_no_check_reads_runs_nothing(self):
        self.write("design-snapshots/abc/window.webp", "changed")
        self.assertEqual(self.retested(), set())
        self.assertEqual(self.pending_jobs(), set())


class ReadFileTest(PlanTest):
    def test_the_theme_tests_read_the_icons(self):
        self.write("crates/theme/Cargo.toml", manifest("theme"))
        self.write("crates/theme/src/theme.rs", "")
        self.append("Cargo.lock", '\n[[package]]\nname = "theme"\nversion = "0.1.0"\n')
        self.append("crates/panel/Cargo.toml", 'theme = { path = "../theme" }\n')
        self.replace("Cargo.lock", 'dependencies = ["engine"]', 'dependencies = ["engine", "theme"]')
        self.base = self.snapshot()
        self.write("assets/icons/file.svg", "<svg/>")
        head = self.snapshot()
        self.assertNotEqual(head.test_key("theme"), self.base.test_key("theme"))
        # Only its tests read them, so nothing built on it has to be tested for them.
        self.assertEqual(head.test_key("panel"), self.base.test_key("panel"))


class SourceRulesTest(PlanTest):
    """The source rules of `ui` are a fast lint of the job "format", not one of its tests."""

    def test_rust_files_of_other_crates_are_checked_without_the_ui_tests(self):
        gears = "crates/engine/src/gears.rs"
        changes = {
            "edit": lambda: self.append(gears),
            "addition": lambda: self.write("crates/engine/src/new.rs", "pub fn new() {}\n"),
            "rename": lambda: (self.root / gears).rename(self.root / "crates/engine/src/cogs.rs"),
            "deletion": lambda: (self.root / gears).unlink(),
        }
        for kind, change in changes.items():
            with self.subTest(kind):
                change()
                self.assertNotIn("ui", self.retested())
                self.assertIn("format", self.pending_jobs())
            self.setUp()

    def test_a_change_of_ui_still_retests_it(self):
        self.append("crates/ui/src/ui.rs")
        self.assertEqual(self.retested(), {"ui"})


class PassedKeysTest(PlanTest):
    def pending(self, passed):
        head = self.snapshot()
        return ci_plan.pending_checks(head, self.base, passed)

    def test_a_check_that_passed_for_the_same_code_is_skipped(self):
        self.append("crates/engine/src/gears.rs")
        first = self.pending(frozenset())
        self.assertEqual(set(first.tests), {"engine", "panel", "zed"})
        self.assertIn("clippy", first.jobs)

        passed = frozenset({first.tests["panel"], first.tests["zed"], first.jobs["clippy"]})
        second = self.pending(passed)
        self.assertEqual(set(second.tests), {"engine"})
        self.assertNotIn("clippy", second.jobs)

        self.append("crates/panel/src/panel.rs")
        third = self.pending(passed)
        self.assertEqual(set(third.tests), {"engine", "panel", "zed"})
        self.assertIn("clippy", third.jobs)

    def test_without_a_base_everything_runs(self):
        everything = ci_plan.pending_checks(self.snapshot(), None, frozenset())
        self.assertEqual(set(everything.tests), set(MEMBERS))


class ShardTest(PlanTest):
    def shards(self, maximum=ci_plan.MAXIMUM_SHARDS, **test_seconds):
        head = self.snapshot()
        timings = {name: seconds * ci_plan.TESTS_AT_ONCE for name, seconds in test_seconds.items()}
        costs = ci_plan.package_costs(head, head.packages, timings)
        return ci_plan.build_shards(costs, maximum)

    def test_fewer_machines_run_the_same_tests(self):
        budget = ci_plan.MINIMUM_SHARD_BUDGET_SECONDS
        for maximum in (ci_plan.MAXIMUM_SHARDS, ci_plan.MAXIMUM_SHARDS_WHEN_BUSY):
            shards = self.shards(maximum, engine=100 * budget, panel=budget, zed=budget)
            self.assertEqual(len(shards), maximum)
            whole = [name for shard in shards if not shard.partition for name in shard.packages]
            self.assertEqual(sorted(whole), sorted(set(MEMBERS) - {"engine"}))
            parts = sorted(shard.partition for shard in shards if shard.partition)
            self.assertEqual(
                parts, [f"slice:{index}/{len(parts)}" for index in range(1, len(parts) + 1)]
            )

    def test_short_tests_share_one_machine(self):
        budget = ci_plan.MINIMUM_SHARD_BUDGET_SECONDS
        shards = self.shards(engine=budget / 3, panel=budget / 3, ui=0, zed=0)
        self.assertEqual(len(shards), 1)

    def test_long_tests_are_spread_over_a_limited_number_of_machines(self):
        budget = ci_plan.MINIMUM_SHARD_BUDGET_SECONDS
        shards = self.shards(engine=100 * budget, panel=budget, zed=budget)
        self.assertEqual(len(shards), ci_plan.MAXIMUM_SHARDS)
        self.assertEqual({name for shard in shards for name in shard.packages}, set(MEMBERS))
        engine = sorted(shard.partition for shard in shards if shard.packages == ["engine"])
        self.assertEqual(engine, [f"slice:{index}/{len(engine)}" for index in range(1, len(engine) + 1)])
        self.assertGreater(len(engine), 1)


class RunnerTest(unittest.TestCase):
    """The arithmetic in the comment of SHARDS_BESIDE_OTHERS."""

    # Every job of run-checks.yml that is not a shard of the tests, for the two runs that began last.
    SHORT_JOBS = 2 * len({ci_plan.SHARED_JOBS.get(job, job) for job in ci_plan.JOBS})

    def test_six_full_runs_and_more_work_at_once(self):
        self.assertGreaterEqual(ci_plan.FULL_RUN_SLOTS, 6)

    def test_runs_in_every_place_leave_runners_for_the_short_jobs(self):
        shards = ci_plan.FULL_RUN_SLOTS * ci_plan.MAXIMUM_SHARDS_WHEN_BUSY
        self.assertLessEqual(shards + self.SHORT_JOBS, ci_plan.RUNNERS)

    def test_five_runs_that_begin_one_after_the_other_wait_for_no_runner(self):
        shards = [*ci_plan.SHARDS_BESIDE_OTHERS, ci_plan.MAXIMUM_SHARDS_WHEN_BUSY][:5]
        self.assertLessEqual(sum(shards) + self.SHORT_JOBS, ci_plan.RUNNERS)


class LoadTest(unittest.TestCase):
    ALONE = f"maximum-shards={ci_plan.MAXIMUM_SHARDS}"
    BUSY = f"maximum-shards={ci_plan.MAXIMUM_SHARDS_WHEN_BUSY}"

    def setUp(self):
        slots = mock.patch.object(ci_plan, "FULL_RUN_SLOTS", 2)
        slots.start()
        self.addCleanup(slots.stop)

    def load(self, places, unfinished, own_run=9):
        def answer(repository, path, query):
            if path.startswith("workflows/checks.yml"):
                return unfinished if "status=queued" in path else set()
            return places[int(path.split("&")[0].rsplit("-", 1)[1])]

        output = io.StringIO()
        with (
            mock.patch.object(ci_plan, "github_ids", side_effect=answer),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            ci_plan.load("owner/name", own_run)
        return output.getvalue().split()

    def test_a_run_alone_gets_all_shards(self):
        finished = {1: {1, 2}, 2: {3}}
        self.assertEqual(self.load(finished, set()), ["slot=1", self.ALONE])

    def test_a_run_takes_the_place_with_the_shortest_queue(self):
        self.assertEqual(self.load({1: {1, 2}, 2: {3}}, {1, 2, 3})[0], "slot=2")
        self.assertEqual(self.load({1: {1}, 2: {3}}, {3})[0], "slot=1")

    def test_the_more_runs_are_unfinished_the_fewer_shards_a_run_gets(self):
        runs = {1: {1, 2, 3}, 2: {4, 5}}
        shards = [
            int(self.load(runs, set(range(1, others + 1)))[1].removeprefix("maximum-shards="))
            for others in range(6)
        ]
        self.assertEqual(shards, [9, 9, 6, 4, 4, 4])

    def test_a_run_does_not_wait_for_itself(self):
        self.assertEqual(self.load({1: {9}, 2: set()}, {9}), ["slot=1", self.ALONE])

    def test_without_an_answer_it_assumes_that_others_run(self):
        output = io.StringIO()
        problem = subprocess.CalledProcessError(1, "gh")
        with (
            mock.patch.object(ci_plan, "github_ids", side_effect=problem),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            ci_plan.load("owner/name", 8)
        self.assertEqual(output.getvalue().split(), ["slot=1", self.BUSY])

    def test_only_runs_with_more_than_quick_checks_take_a_place(self):
        self.assertFalse(ci_plan.is_heavy(ci_plan.PendingChecks({}, {"format": "key"})))
        self.assertTrue(ci_plan.is_heavy(ci_plan.PendingChecks({}, {"clippy": "key"})))
        self.assertTrue(ci_plan.is_heavy(ci_plan.PendingChecks({"ui": "key"}, {})))
        self.assertFalse(
            ci_plan.is_heavy(
                ci_plan.PendingChecks({}, {}, {"memory": "key", "performance": "key"})
            )
        )


class LintTest(PlanTest):
    def setUp(self):
        super().setUp()
        self.write("tooling/lints/src/lib.rs", "")
        self.base = self.snapshot()

    def changed_lint_jobs(self):
        head = self.snapshot()
        return {
            job
            for job in ("dylint", "lint-tests")
            if head.job_key(job) != self.base.job_key(job)
        }

    def test_the_lints_check_every_crate_with_its_tests(self):
        for path in ("crates/helper/src/helper.rs", "crates/engine/tests/integration.rs"):
            with self.subTest(path):
                self.append(path)
                self.assertEqual(self.changed_lint_jobs(), {"dylint"})
                self.base = self.snapshot()

    def test_a_changed_lint_is_tested_and_checks_everything_again(self):
        self.append("tooling/lints/src/lib.rs")
        self.assertEqual(self.changed_lint_jobs(), {"dylint", "lint-tests"})

    def test_a_changed_script_repeats_only_the_jobs_that_run_it(self):
        for path, jobs in (
            ("script/clippy-for-macos", {"clippy-macos"}),
            ("script/check-code-rules", {"clippy", "clippy-macos", "lint-tests"}),
            (
                "tooling/fast-lints/bin/new-violations.js",
                {"clippy", "clippy-macos", "dylint", "format", "lint-tests"},
            ),
            ("script/lint-own-rules", {"dylint"}),
            ("script/install-dylint", {"dylint", "lint-tests"}),
            ("script/check-crate-sizes", {"format"}),
            ("tooling/fast-lints/src/tools/run.js", {"format", "clippy", "clippy-macos", "dylint", "lint-tests"}),
        ):
            with self.subTest(path):
                self.write(path, "changed")
                pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
                self.assertEqual(pending.jobs.keys(), jobs)
                self.assertEqual(pending.tests, {})
                self.base = self.snapshot()

    def test_every_file_imported_by_the_violation_filter_repeats_its_jobs(self):
        imports = re.compile(r'\bfrom\s+["\'](\.{1,2}/[^"\']+)["\']|\bimport\(\s*["\'](\.{1,2}/[^"\']+)["\']\s*\)')
        root = ci_plan.REPOSITORY_ROOT
        pending, found = [], set()
        for entry in ("tooling/fast-lints/bin/new-violations.js", "tooling/fast-lints/bin/rule-arguments.js"):
            pending.append(entry)
        while pending:
            current = pending.pop()
            path = root / current
            for match in imports.finditer(path.read_text(encoding="utf-8")):
                target = (path.parent / (match[1] or match[2])).resolve()
                relative = target.relative_to(root.resolve()).as_posix()
                if relative not in found:
                    found.add(relative)
                    pending.append(relative)
        imported = sorted(path for path in found if path.startswith("tooling/fast-lints/src/"))
        self.assertTrue(imported)
        for path in imported:
            with self.subTest(path):
                self.write(path, "changed")
                pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
                self.assertEqual(
                    pending.jobs.keys(),
                    {"format", "clippy", "clippy-macos", "dylint", "lint-tests"},
                )
                self.assertEqual(pending.tests, {})
                self.base = self.snapshot()

    def test_every_file_of_the_lints_repeats_the_lint_jobs(self):
        for path in (
            "tooling/lints/Cargo.toml",
            "tooling/lints/rust-toolchain.toml",
            "tooling/lints/.cargo/config.toml",
            "tooling/lints/src/another.rs",
            "tooling/lints/ui/example.rs",
            "tooling/lints/ui/example.stderr",
            "tooling/lints/test_fixture/Cargo.toml",
            "tooling/lints/single-lint",
        ):
            with self.subTest(path):
                self.write(path, "changed")
                self.assertEqual(self.changed_lint_jobs(), {"dylint", "lint-tests"})
                self.base = self.snapshot()
        self.write("tooling/lints/README.md", "documentation\n")
        self.assertEqual(self.changed_lint_jobs(), set())
        self.base = self.snapshot()

    def test_the_clippy_settings_repeat_every_check_that_reads_them(self):
        self.write("crates/git/Cargo.toml", manifest("git"))
        self.write("crates/git/src/git.rs", "")
        self.append("Cargo.lock", '\n[[package]]\nname = "git"\nversion = "0.1.0"\n')
        self.base = self.snapshot()
        for path in ("clippy.toml", "crates/git/clippy.toml"):
            with self.subTest(path):
                self.write(path, "allow-unwrap-in-tests = true\n")
                pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
                self.assertEqual(
                    pending.jobs.keys(),
                    {"format", "clippy", "clippy-macos", "dylint", "lint-tests"},
                )
                self.assertEqual(pending.tests, {})
                self.base = self.snapshot()

    def test_the_toolchain_and_the_workflow_repeat_every_job(self):
        for path in ("rust-toolchain.toml", ".github/workflows/run-checks.yml"):
            with self.subTest(path):
                self.write(path, '[toolchain]\nchannel = "1.101.0"\n')
                pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
                self.assertEqual(set(pending.jobs), set(ci_plan.JOBS))
                self.assertEqual(set(pending.tests), set(MEMBERS))
                self.base = self.snapshot()

    def test_every_script_that_only_one_check_runs_is_part_of_its_key(self):
        repository = ci_plan.REPOSITORY_ROOT
        for paths in ci_plan.JOB_SCRIPTS.values():
            for path in paths:
                self.assertTrue((repository / path).is_file(), path)


class MeasuredCodeTest(PlanTest):
    def setUp(self):
        super().setUp()
        self.write(
            "crates/performance_checks/Cargo.toml",
            manifest(
                "performance_checks", dependencies='[dependencies]\npanel = { path = "../panel" }\n'
            ),
        )
        self.write("crates/performance_checks/src/performance_checks.rs", "")
        self.append(
            "Cargo.lock",
            '\n[[package]]\nname = "performance_checks"\nversion = "0.1.0"\n'
            'dependencies = ["panel"]\n',
        )
        self.write("script/ci-performance", "one")
        for path in ("rust-toolchain.toml", ".cargo/config.toml", ".github/actions/setup-rust/action.yml"):
            self.write(path, '[toolchain]\nchannel = "stable"\n' if path == "rust-toolchain.toml" else "")
        self.base = self.snapshot()

    def codes(self):
        head = self.snapshot()
        return head.measured_code(head), self.base.measured_code(head)

    def test_a_merged_pull_request_was_already_measured(self):
        self.append("crates/engine/src/gears.rs")
        code, base_code = self.codes()
        self.assertNotEqual(code, base_code)
        merged = self.snapshot()
        self.append("crates/panel/src/panel.rs")
        self.assertEqual(merged.measured_code(self.snapshot()), code)

    def test_code_that_is_not_measured_changes_nothing(self):
        self.append("crates/zed/src/zed.rs")
        self.append("crates/engine/src/engine_tests.rs")
        code, base_code = self.codes()
        self.assertEqual(code, base_code)

    def test_another_way_to_measure_needs_new_numbers_of_the_base(self):
        before = self.base.measured_code(self.base)
        for path in (
            "script/ci-performance",
            ".github/workflows/performance.yml",
            "rust-toolchain.toml",
            ".cargo/config.toml",
            ".github/actions/setup-rust/action.yml",
            "crates/performance_checks/src/performance_checks.rs",
        ):
            # A comment in TOML and YAML, which cargo still reads.
            self.append(path, "\n# changed\n")
            code, base_code = self.codes()
            self.assertEqual(code, base_code)
            self.assertNotEqual(code, before)
            before = code
            pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset()).measurements
            self.assertLessEqual(set(ci_plan.MEASUREMENTS), pending.keys())

    def test_the_workflows_of_the_checks_retest_everything_and_measure_nothing(self):
        for path in (".github/workflows/checks.yml", ".github/workflows/run-checks.yml"):
            with self.subTest(path):
                self.append(path)
                pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
                self.assertEqual(pending.measurements, {})
                self.assertLessEqual(set(MEMBERS), pending.tests.keys())
                self.write(path, FILES[path])

    def test_the_workflow_of_the_script_tests_retests_and_measures_nothing(self):
        self.append(".github/workflows/script-tests.yml")
        pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
        self.assertEqual((pending.tests, pending.measurements), ({}, {}))

    def test_a_change_of_the_performance_workflow_retests_no_package(self):
        before = self.base.measured_code(self.base)
        self.append(".github/workflows/performance.yml")
        head = self.snapshot()
        self.assertEqual(self.retested(), set())
        self.assertNotEqual(head.measured_code(head), before)

    def test_each_measurement_passes_separately(self):
        self.append("crates/engine/src/gears.rs")
        planned = ci_plan.pending_checks(self.snapshot(), self.base, frozenset()).measurements
        self.assertEqual(set(planned), set(ci_plan.MEASUREMENTS))
        passed = frozenset({planned["editor"], planned["agents_and_window"]})
        repeated = ci_plan.pending_checks(self.snapshot(), self.base, passed).measurements
        self.assertEqual(set(repeated), {"memory"})
        passed = frozenset({planned["memory"], planned["agents_and_window"]})
        repeated = ci_plan.pending_checks(self.snapshot(), self.base, passed).measurements
        self.assertEqual(set(repeated), {"editor"})

    def test_a_readme_change_after_a_green_run_repeats_nothing(self):
        self.append("crates/engine/src/gears.rs")
        planned = ci_plan.pending_checks(self.snapshot(), self.base, frozenset()).measurements
        self.assertEqual(set(planned), set(ci_plan.MEASUREMENTS))
        passed = frozenset(planned.values())
        self.write("README.md", "Guide\n")
        repeated = ci_plan.pending_checks(self.snapshot(), self.base, passed).measurements
        self.assertEqual(repeated, {})

    def test_a_changed_base_repeats_the_comparisons(self):
        self.append("crates/panel/src/panel.rs")
        head = self.snapshot()
        planned = ci_plan.pending_checks(head, self.base, frozenset()).measurements
        self.assertEqual(set(planned), set(ci_plan.MEASUREMENTS))
        passed = frozenset(planned.values())
        self.write("crates/panel/src/panel.rs", FILES["crates/panel/src/panel.rs"])
        self.append("crates/engine/src/gears.rs")
        new_base = self.snapshot()
        repeated = ci_plan.pending_checks(head, new_base, passed).measurements
        self.assertEqual(set(repeated), {"editor", "agents_and_window"})
        self.assertNotEqual(repeated["editor"], planned["editor"])
        self.assertNotEqual(repeated["agents_and_window"], planned["agents_and_window"])

    def test_only_the_failed_comparison_is_repeated(self):
        self.append("crates/engine/src/gears.rs")
        planned = ci_plan.pending_checks(self.snapshot(), self.base, frozenset()).measurements
        passed = ci_plan.passed_keys(
            {"tests": {}, "jobs": {}, "measurements": planned, "shards": []},
            self.root,
            {
                "memory": {"result": "success"},
                "editor": {"result": "failure"},
                "agents_and_window": {"result": "success"},
            },
        )
        repeated = ci_plan.pending_checks(
            self.snapshot(), self.base, frozenset(passed)
        ).measurements
        self.assertEqual(set(repeated), {"editor"})


JUNIT = """<testsuites>
<testsuite name="engine"><testcase classname="engine" name="a" time="1"/></testsuite>
<testsuite name="panel::it"><testcase classname="panel::it" name="b" time="1">{panel}</testcase></testsuite>
</testsuites>"""


class RecordTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.plan = {
            "tests": {"engine": "key-engine", "panel": "key-panel", "ui": "key-ui"},
            "jobs": {"clippy": "key-clippy", "format": "key-format"},
            "shards": [
                {"packages": "engine panel", "partition": ""},
                {"packages": "ui", "partition": "slice:1/2"},
                {"packages": "ui", "partition": "slice:2/2"},
            ],
        }

    def report(self, index, exit_code, junit="<testsuites/>", folder=True):
        directory = self.directory / f"junit-{index}" if folder else self.directory
        directory.mkdir(exist_ok=True)
        (directory / f"exit-code-{index}").write_text(f"{exit_code}\n")
        (directory / f"junit-{index}.xml").write_text(junit)

    def passed(self, jobs=None):
        return ci_plan.passed_keys(self.plan, self.directory, jobs or {})

    def test_only_the_package_with_a_failing_test_is_left_out(self):
        self.report(0, 100, JUNIT.format(panel='<failure type="test failure"/>'))
        self.assertEqual(self.passed(), {"key-engine"})

    def test_every_package_of_a_green_shard_passed(self):
        self.report(0, 0, JUNIT.format(panel=""))
        self.assertEqual(self.passed(), {"key-engine", "key-panel"})

    def test_a_build_failure_records_nothing(self):
        self.report(0, 101)
        self.assertEqual(self.passed(), set())

    def test_a_partitioned_package_needs_all_its_shards(self):
        self.report(1, 0)
        self.assertEqual(self.passed(), set())
        self.report(2, 0)
        self.assertEqual(self.passed(), {"key-ui"})

    def test_a_single_report_is_downloaded_without_a_folder(self):
        self.report(0, 100, JUNIT.format(panel='<failure type="test failure"/>'), folder=False)
        self.assertEqual(self.passed(), {"key-engine"})

    def test_a_single_report_counts_only_for_its_own_shard(self):
        self.report(1, 0, folder=False)
        self.assertEqual(self.passed(), set())

    def test_a_shard_without_a_report_records_nothing(self):
        self.assertEqual(self.passed(), set())

    def test_a_package_that_no_shard_tested_is_not_recorded(self):
        self.plan["tests"]["zed"] = "key-zed"
        for index in range(3):
            self.report(index, 0)
        self.assertEqual(self.passed(), {"key-engine", "key-panel", "key-ui"})

    def test_a_job_that_was_skipped_is_not_recorded(self):
        self.assertEqual(self.passed({"clippy": {"result": "skipped"}}), set())

    def test_a_check_that_is_a_step_of_another_job_passes_with_it(self):
        self.plan["jobs"] |= {"audit": "key-audit", "check-app": "key-app"}
        self.assertEqual(
            self.passed({"clippy": {"result": "success"}, "format": {"result": "failure"}}),
            {"key-clippy", "key-app"},
        )
        self.assertEqual(self.passed({"format": {"result": "success"}}), {"key-format", "key-audit"})

    def test_successful_jobs_are_recorded(self):
        jobs = {"clippy": {"result": "success"}, "format": {"result": "cancelled"}}
        self.assertEqual(self.passed(jobs), {"key-clippy"})

    def test_a_comparison_passes_only_with_its_job(self):
        self.plan["measurements"] = {
            "memory": "key-memory",
            "editor": "key-editor",
            "agents_and_window": "key-window",
        }
        self.assertEqual(
            self.passed(
                {
                    "memory": {"result": "success"},
                    "editor": {"result": "failure"},
                    "agents_and_window": {"result": "success"},
                }
            ),
            {"key-memory", "key-window"},
        )

    def test_a_failing_test_the_report_does_not_explain_records_nothing(self):
        self.report(0, 100, JUNIT.format(panel=""))
        self.assertEqual(self.passed(), set())

    def test_the_lint_tests_pass_only_with_their_job(self):
        self.plan["jobs"]["lint-tests"] = "key-lint-tests"
        for result in ("failure", "skipped", "cancelled"):
            with self.subTest(result):
                self.assertEqual(self.passed({"dylint": {"result": result}}), set())
        self.assertEqual(self.passed({"dylint": {"result": "success"}}), {"key-lint-tests"})


class WorkflowJobsTest(PlanTest):
    """With the real workflows, so that a renamed job is noticed."""

    CHECKS = ".github/workflows/checks.yml"
    RUN_CHECKS = ".github/workflows/run-checks.yml"

    def setUp(self):
        super().setUp()
        for path in (self.CHECKS, self.RUN_CHECKS):
            self.write(path, (ci_plan.REPOSITORY_ROOT / path).read_text(encoding="utf-8"))
        self.write("tooling/lints/src/lib.rs", "")
        self.base = self.snapshot()

    def change_job(self, path, job):
        self.replace(path, f"\n  {job}:\n", f"\n  {job}:\n    env:\n      CHANGED: yes\n")

    def planned(self):
        pending = ci_plan.pending_checks(self.snapshot(), self.base, frozenset())
        return set(pending.jobs), set(pending.tests)

    def test_a_change_of_one_job_repeats_what_runs_in_it(self):
        tests = set(MEMBERS)
        for job, jobs, tested in (
            ("format", {"format", "audit"}, set()),
            ("clippy", {"clippy", "check-app", "unused-dependencies"}, set()),
            ("clippy-macos", {"clippy-macos"}, set()),
            ("dylint", {"dylint", "lint-tests"}, set()),
            ("test", set(), tests),
            ("record", set(), set()),
        ):
            with self.subTest(job):
                self.setUp()
                self.change_job(self.RUN_CHECKS, job)
                self.assertEqual(self.planned(), (jobs, tested))

    def test_what_concerns_every_job_repeats_everything(self):
        everything = (set(ci_plan.JOBS), set(MEMBERS))
        for name, path, old, new in (
            ("the shared environment", self.RUN_CHECKS, "\nenv:\n", "\nenv:\n  CHANGED: yes\n"),
            ("an unknown job", self.RUN_CHECKS, "\njobs:\n", "\njobs:\n  new:\n    runs-on: x\n"),
            ("what can't be split", self.RUN_CHECKS, "\njobs:\n", "\njobs: {}\n"),
            ("the plan", self.CHECKS, "\n  plan:\n", "\n  plan:\n    env: {}\n"),
            ("what is passed to the jobs", self.CHECKS, "      record: ${{", "      record: ${{ !"),
        ):
            with self.subTest(name):
                self.setUp()
                self.replace(path, old, new)
                self.assertEqual(self.planned(), everything)

    def test_the_other_jobs_of_the_checks_repeat_no_rust_check(self):
        for job in ("scripts", "result"):
            with self.subTest(job):
                self.setUp()
                self.change_job(self.CHECKS, job)
                self.assertEqual(self.planned(), (set(), set()))


class ScriptTestsPlanTest(PlanTest):
    def wanted(self):
        return self.snapshot().scripts_key() != self.base.scripts_key()

    def test_the_code_of_a_crate_alone_runs_no_script_test(self):
        for path in ("crates/engine/src/gears.rs", "crates/engine/src/engine_tests.rs", "assets/new.json"):
            with self.subTest(path):
                self.write(path, "// changed\n")
                self.assertFalse(self.wanted())
                self.base = self.snapshot()

    def test_what_a_script_test_reads_runs_them(self):
        for path, content in (
            ("script/anything", "x"),
            ("tooling/fast-lints/src/x.js", "x"),
            (".github/workflows/other.yml", "x"),
            (".agents/skills/x/SKILL.md", "x"),
            ("crates/engine/Cargo.toml", "\n[package.metadata.changed]\n"),
            ("crates/engine/clippy.toml", "x"),
            ("crates/engine/AGENTS.md", "x"),
            ("unknown.bin", "x"),
            ("crates/engine/src/lib.rs", ""),
            ("crates/engine/src/gears.rs", 'const A: &str = include_str!("../../../docs/guide.md");\n'),
        ):
            with self.subTest(path):
                file = self.root / path
                self.write(path, (file.read_text() if file.exists() else "") + content)
                self.assertTrue(self.wanted())
                self.base = self.snapshot()

    def test_the_scenarios_of_the_measurements_are_read(self):
        self.assertTrue(self.base.script_tests_may_read("crates/performance_checks/benches/x.rs"))

    def test_the_workflows_run_the_script_tests_when_the_plan_wants_them(self):
        checks = (ci_plan.REPOSITORY_ROOT / ".github/workflows/checks.yml").read_text()
        self.assertIn("needs.plan.outputs.scripts == 'true'", checks)
        self.assertIn("(needs.plan.outputs.scripts != 'false' && needs.scripts.result != 'success')", checks)


class RepositoryTest(unittest.TestCase):
    def test_the_real_workspace_can_be_planned(self):
        output = io.StringIO()
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stderr(io.StringIO()):
            plan_file = Path(directory) / "plan.json"
            with contextlib.redirect_stdout(output):
                ci_plan.plan(None, None, None, plan_file)
            plan = json.loads(plan_file.read_text(encoding="utf-8"))
        outputs = dict(line.split("=", 1) for line in output.getvalue().splitlines())
        self.assertEqual(json.loads(outputs["check-app"]), True)
        planned = {name for shard in plan["shards"] for name in shard["packages"].split()}
        self.assertEqual(planned, set(plan["tests"]))
        self.assertIn("zed", planned)
        for measurement in ci_plan.MEASUREMENTS:
            self.assertEqual(json.loads(outputs[measurement]), True)
            self.assertNotIn(measurement, plan["jobs"])
        self.assertTrue(outputs["measured-code"])
        self.assertEqual(outputs["measured-base-code"], "")

    def test_the_checks_workflow_does_not_plan_measurements(self):
        workflows = ci_plan.REPOSITORY_ROOT / ".github/workflows"
        for workflow in ("checks.yml", "run-checks.yml"):
            text = (workflows / workflow).read_text()
            for measurement in ci_plan.MEASUREMENTS:
                self.assertNotIn(measurement, text)

    def test_the_script_tests_run_from_a_workflow_that_retests_no_package(self):
        workflows = ci_plan.REPOSITORY_ROOT / ".github/workflows"
        running = [
            path.name
            for path in workflows.glob("*.yml")
            if "unittest discover --start-directory script/tests" in path.read_text()
        ]
        self.assertEqual(running, ["script-tests.yml"])
        self.assertNotIn(f".github/workflows/{running[0]}", ci_plan.FULL_RUN_FILES)
        checks = (workflows / "checks.yml").read_text()
        self.assertIn(f"  scripts:\n    name: Test the scripts\n    uses: ./.github/workflows/{running[0]}\n", checks)
        self.assertIn("      - scripts\n", checks)
        self.assertIn("needs.scripts.result != 'success'", checks)

    def test_every_planned_job_runs_and_is_recorded(self):
        workflows = ci_plan.REPOSITORY_ROOT / ".github/workflows"
        checks = (workflows / "checks.yml").read_text()
        run_checks = (workflows / "run-checks.yml").read_text()
        jobs = dict(re.findall(r"\n  ([\w-]+):\n(    name: .+?)(?=\n  [\w-]+:\n|\Z)", run_checks, re.DOTALL))
        needed_by_record = jobs["record"].split("    if:")[0]
        for job in ci_plan.JOBS:
            owner = ci_plan.SHARED_JOBS.get(job, job)
            # All checks that this job of run-checks.yml makes.
            checked = [name for name in ci_plan.JOBS if ci_plan.SHARED_JOBS.get(name, name) == owner]
            with self.subTest(job):
                self.assertIn(f"      {job}: ${{{{ steps.plan.outputs.{job} }}}}\n", checks)
                self.assertIn(f"      {job}: ${{{{ needs.plan.outputs.{job} == 'true' }}}}\n", checks)
                condition = re.search(r"\n    if: (.+)\n", jobs[owner])[1]
                self.assertEqual(
                    sorted(condition.split(" || ")), sorted(f"inputs.{name}" for name in checked)
                )
                self.assertIn(f"      - {owner}\n", needed_by_record)
                if len(checked) > 1:
                    # Each check of a shared job has a command that runs for it, and only for it.
                    steps = jobs[owner].split("\n      - name: ")[1:]
                    own = [step for step in steps if re.search(rf"\n        if: .*inputs\.{job}\b", step)]
                    self.assertTrue(any("\n        run: " in step for step in own))
                    for step in own:
                        others = [name for name in checked if name != job]
                        self.assertFalse(any(f"inputs.{name}" in step for name in others))


if __name__ == "__main__":
    unittest.main()
