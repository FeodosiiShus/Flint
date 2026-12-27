import contextlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from dataclasses import replace
from pathlib import Path
from unittest import mock

from script_loader import load_script

ci_mutants = load_script("ci-mutants")
Cost = ci_mutants.Cost
Mutant = ci_mutants.Mutant


def mutant(change, line=1, package="engine", function="start", genre="BinaryOperator"):
    file = f"crates/{package}/src/{package}.rs"
    return Mutant(f"{file}:{line}:5: {change}", package, file, line, function, genre)


class ShippedCodeTest(unittest.TestCase):
    def lines(self, text):
        return sorted(ci_mutants.unshipped_lines(text))

    def test_code_that_only_exists_in_tests_is_left_out(self):
        text = (
            "fn a() {}\n"
            '#[cfg(any(test, feature = "test-support"))]\n'
            "impl Fake {\n    fn b(&self) {}\n}\n"
            "fn c() {}\n"
        )
        self.assertEqual(self.lines(text), [2, 3, 4, 5])

    def test_code_for_one_system_is_left_out(self):
        for system in ("macos", "linux", "windows"):
            with self.subTest(system):
                text = f'#[cfg(target_os = "{system}")]\n#[inline]\nfn a() {{\n}}\nfn b() {{}}\n'
                self.assertEqual(self.lines(text), [1, 2, 3, 4])

    def test_code_for_every_app_is_kept(self):
        for predicate in (
            "unix",
            "not(test)",
            'not(target_os = "windows")',
            'any(target_os = "macos", target_os = "linux")',
            'feature = "profiler"',
            'not(feature = "profiler")',
            "debug_assertions",
        ):
            with self.subTest(predicate):
                self.assertEqual(self.lines(f"#[cfg({predicate})]\nfn a() {{}}\n"), [])

    def test_a_single_statement_or_field_ends_where_it_ends(self):
        text = "fn a() {\n    #[cfg(windows)]\n    let x = f(1, 2);\n    g();\n}\n"
        self.assertEqual(self.lines(text), [2, 3])
        text = "S {\n    #[cfg(windows)]\n    x: 1,\n    y: 2,\n}\n"
        self.assertEqual(self.lines(text), [2, 3])

    def test_braces_in_strings_and_comments_do_not_count(self):
        text = "#[cfg(windows)]\nfn a() {\n    \"}\"; '}'; r#\"}\"#; // }\n    b();\n}\nfn c() {}\n"
        self.assertEqual(self.lines(text), [1, 2, 3, 4, 5])

    def test_a_cfg_in_a_comment_does_not_count(self):
        self.assertEqual(self.lines("// #[cfg(windows)]\nfn a() {}\n"), [])

    def test_a_whole_file_is_left_out(self):
        self.assertEqual(self.lines('#![cfg(target_os = "macos")]\nfn a() {}'), [1, 2])

    def test_files_of_left_out_modules_are_left_out(self):
        sources = {
            "crates/a/src/a.rs": b'#[cfg(target_os = "macos")]\nmod mac;\nmod shared;\n',
            "crates/a/src/mac.rs": b"mod deep;\n",
            "crates/a/src/mac/deep.rs": b"fn a() {}\n",
            "crates/a/src/shared.rs": b"fn b() {}\n",
            "crates/b/src/b.rs": b'#![cfg(target_os = "macos")]\nmod window;\n',
            "crates/b/src/window.rs": b"fn c() {}\n",
        }
        self.assertEqual(
            ci_mutants.unshipped_files(sources),
            {"crates/a/src/mac.rs", "crates/a/src/mac/deep.rs", "crates/b/src/window.rs"},
        )


class ShardTest(unittest.TestCase):
    def setUp(self):
        self.budget = ci_mutants.SHARD_BUDGET_SECONDS
        self.maximum = ci_mutants.MAXIMUM_SHARDS

    def test_a_small_change_needs_one_shard(self):
        mutants = [mutant("a"), mutant("b", package="panel")]
        costs = {"engine": Cost(30, 5), "panel": Cost(30, 5)}
        shards, left_out = ci_mutants.fill_shards(mutants, costs)
        self.assertEqual([set(shard.packages) for shard in shards], [{"engine", "panel"}])
        self.assertEqual(left_out, [])

    def test_nothing_to_mutate_needs_no_shard(self):
        self.assertEqual(ci_mutants.fill_shards([], {}), ([], []))

    def test_every_mutant_is_in_one_shard_or_left_out(self):
        mutants = [mutant(str(number), line=number) for number in range(500)]
        shards, left_out = ci_mutants.fill_shards(mutants, {"engine": Cost(60, 20)})
        self.assertEqual(len(shards), self.maximum)
        self.assertTrue(left_out)
        names = [name for shard in shards for name in shard.packages["engine"]]
        names += [entry.name for entry in left_out]
        self.assertCountEqual(names, [entry.name for entry in mutants])
        for shard in shards:
            self.assertLessEqual(shard.seconds, self.budget)
            self.assertAlmostEqual(shard.seconds, 60 + 20 * len(shard.packages["engine"]))

    def test_cheap_crates_come_before_expensive_ones(self):
        mutants = [
            mutant(str(number), line=number, package=package)
            for package in ("engine", "panel")
            for number in range(40)
        ]
        costs = {"engine": Cost(300, 60), "panel": Cost(30, 6)}
        shards, left_out = ci_mutants.fill_shards(mutants, costs, 1)
        self.assertEqual(len(shards[0].packages["panel"]), 40)
        self.assertEqual({entry.package for entry in left_out}, {"engine"})

    def test_a_busy_repository_gets_fewer_shards(self):
        mutants = [mutant(str(number), line=number) for number in range(500)]
        shards, left_out = ci_mutants.fill_shards(mutants, {"engine": Cost(60, 20)}, 1)
        self.assertEqual(len(shards), 1)
        self.assertEqual(len(left_out), 500 - len(shards[0].packages["engine"]))

    def test_the_tests_of_cheap_users_run_as_well(self):
        users = {"start": {"panel", "app"}, "stop": {"panel", "tool"}, "turn": {"gauge"}}
        costs = {"panel": (5, 5), "app": (1000, 5), "tool": (5, 5), "gauge": (5, 200)}
        self.assertEqual(ci_mutants.dependents_to_test(users, costs), ["panel", "tool"])

    def test_a_sample_covers_every_function_before_it_repeats_one(self):
        mutants = [
            mutant(f"{function} {number}", function=function, genre=genre)
            for function in ("start", "stop", "turn")
            for number, genre in enumerate(("BinaryOperator", "FnValue", "FnValue"))
        ]
        ordered = ci_mutants.in_order_of_interest(mutants)
        self.assertEqual({entry.function for entry in ordered[:3]}, {"start", "stop", "turn"})
        self.assertEqual({entry.genre for entry in ordered[:3]}, {"FnValue"})
        self.assertEqual(ordered, ci_mutants.in_order_of_interest(mutants[::-1]))

    def test_a_replacement_that_may_not_compile_comes_last(self):
        changes = ["replace f with Default::default()", "replace f with None"]
        mutants = [mutant(change, genre="FnValue") for change in changes] + [mutant("replace < with >")]
        ordered = [entry.change for entry in ci_mutants.in_order_of_interest(mutants)]
        self.assertEqual(ordered, ["replace f with None", "replace < with >", changes[0]])

    def test_a_crate_that_never_fits_is_left_out(self):
        costs = {"engine": Cost(self.budget, 1)}
        shards, left_out = ci_mutants.fill_shards([mutant("a")], costs)
        self.assertEqual((shards, len(left_out)), ([], 1))


def tests_named(*names):
    return "".join(f"#[gpui::test]\nasync fn {name}() {{}}\n" for name in names).encode()


class RelatedTestsTest(unittest.TestCase):
    def setUp(self):
        self.sources = {
            "crates/engine/src/engine.rs": b"mod valve;\nmod gear;\nfn start() {}\n",
            "crates/engine/src/valve.rs": b"fn open() {}\n" + tests_named("a", "b"),
            "crates/engine/src/gear.rs": b"mod teeth;\nmod tests;\n",
            "crates/engine/src/gear/teeth.rs": b"fn count() {}\n",
            "crates/engine/src/gear/tests.rs": tests_named("c"),
            "crates/engine/src/journey_tests.rs": b"use crate::Gearbox;\n" + tests_named("d"),
            "crates/engine/src/other_tests.rs": tests_named("e"),
            "crates/panel/src/panel.rs": b"fn show() { start_slowly() }\n",
            "crates/panel/src/button.rs": b"fn press() { start_slowly() }\n" + tests_named("f"),
        }
        self.directories = {"engine": "crates/engine", "panel": "crates/panel"}

    def related(self, file, *functions, maximum=100):
        return ci_mutants.related_tests(
            self.sources, self.directories, {f"crates/engine/src/{file}": set(functions)}, "engine", maximum
        )[f"crates/engine/src/{file}"]

    def test_the_tests_of_the_same_module_are_related(self):
        related = self.related("valve.rs", "open")
        self.assertEqual(related.filter, "(package(=engine) & test(/^(valve::)/))")
        self.assertEqual(related.count, 2)

    def test_a_module_inside_another_uses_all_tests_of_the_outer_one(self):
        related = self.related("gear/teeth.rs", "count")
        self.assertEqual((related.filter, related.count), ("(package(=engine) & test(/^(gear::)/))", 1))

    def test_tests_that_name_the_type_are_related(self):
        related = self.related("gear/teeth.rs", "Gearbox::count")
        self.assertIn("gear::|journey_tests::", related.filter)
        related = self.related("gear/teeth.rs", "<impl Render for Gearbox<'a>>::render")
        self.assertIn("gear::|journey_tests::", related.filter)

    def test_tests_of_crates_that_use_the_function_are_related(self):
        related = self.related("valve.rs", "start_slowly")
        self.assertIn("(package(=panel) & test(/^(button::)/))", related.filter)

    def test_a_name_found_everywhere_does_not_bring_every_test(self):
        related = self.related("valve.rs", "Gearbox::open", maximum=2)
        self.assertEqual(related.count, 2)

    def test_all_tests_run_when_none_is_related(self):
        related = self.related("engine.rs", "start")
        self.assertEqual((related.filter, related.count), ("", 6))

    def test_a_name_that_many_files_use_says_nothing(self):
        for number in range(6):
            self.sources[f"crates/engine/src/user{number}.rs"] = b"fn a() { open() }" + tests_named("t")
        self.assertEqual(self.related("valve.rs", "open").count, 2)
        # Unless there is nothing better.
        self.assertEqual(self.related("engine.rs", "open", maximum=3).count, 3)

    def test_a_large_module_only_gives_the_tests_that_name_the_function(self):
        self.sources["crates/engine/src/engine_tests.rs"] = (
            tests_named("i", "j") + b"#[test]\nfn k() {\n    open();\n}\n" + tests_named("l")
        )
        related = self.related("valve.rs", "open", maximum=3)
        self.assertIn("(package(=engine) & test(/^engine_tests::(.*::)?(k)$/))", related.filter)
        self.assertEqual(related.count, 3)

    def test_files_of_one_module_share_their_tests(self):
        self.sources["crates/engine/src/gear/axle.rs"] = b"fn turn() {}"
        teeth, axle = (f"crates/engine/src/gear/{name}.rs" for name in ("teeth", "axle"))
        related = ci_mutants.related_tests(
            self.sources, self.directories, {teeth: {"count"}, axle: {"Gearbox::turn"}}, "engine"
        )
        self.assertEqual(related[teeth], related[axle])
        self.assertEqual(related[teeth].count, 2)

    def test_the_count_includes_modules_inside_a_chosen_one(self):
        self.sources["crates/engine/src/journey_tests/long.rs"] = tests_named("i", "j")
        self.assertEqual(self.related("gear/teeth.rs", "Gearbox::count").count, 4)

    def test_a_crate_without_a_chosen_test_is_not_built(self):
        changed = replace(mutant("a"), untested_users=("panel", "tool"))
        tested = {"engine": ["engine", "panel", "tool"]}
        for chosen, used in (("(package(=engine) & x) | (package(=panel) & y)", ["engine", "panel"]), ("", tested["engine"])):
            with self.subTest(chosen):
                mutants, packages = ci_mutants.without_unused_packages(
                    [changed], tested, {changed.file: {"filter": chosen}}
                )
                self.assertEqual(packages, {"engine": used})
                self.assertEqual(set(mutants[0].untested_users), {"panel", "tool"} - set(used))

    def test_tests_in_the_root_of_a_crate_are_found(self):
        self.sources["crates/engine/src/engine.rs"] += tests_named("g")
        self.assertIn("/^(tests::|[^:]+$)/", self.related("engine.rs", "start").filter)

    def test_tests_in_programs_of_their_own_are_found(self):
        self.sources["crates/engine/tests/drive.rs"] = b"use engine::Gearbox;\n" + tests_named("h")
        related = self.related("gear/teeth.rs", "Gearbox::count")
        self.assertIn("(package(=engine) & kind(test))", related.filter)


class CostTest(unittest.TestCase):
    def test_many_tests_of_a_small_crate_are_quick(self):
        self.assertLess(ci_mutants.cost_of(5, 300).mutant_seconds, 8)

    def test_a_few_tests_of_a_large_crate_take_less_than_all(self):
        few, many = (ci_mutants.cost_of(50, tests).mutant_seconds for tests in (50, 300))
        self.assertLess(few, many)


class NoiseTest(unittest.TestCase):
    def test_replacements_that_never_compile_are_left_out(self):
        future = mutant("replace f -> BoxFuture<'_, ()> with BoxFuture::new(())")
        ranges = mutant("replace h -> (Range<usize>, String) with (Range::new(0), String::new())")
        real = mutant("replace g -> BoxFuture<'_, ()> with ()")
        sources = {future.file: b"fn f() {}\n"}
        kept, reasons = ci_mutants.without_noise([future, ranges, real], sources)
        self.assertEqual(kept, [real])
        self.assertEqual(sum(reasons.values()), 2)


class TestLimitTest(unittest.TestCase):
    REPORT = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run">
  <testsuite name="zed::bin/flint">
    <testcase name="design_tests::a_clicked_row" classname="zed::bin/flint" time="70.2"/>
    <testcase name="design_tests::a_quick_one" classname="zed::bin/flint" time="0.4"/>
  </testsuite>
</testsuites>
"""

    def limits(self, report: str) -> dict:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "junit.xml"
            path.write_text(report, encoding="utf-8")
            text = ci_mutants.mutants_profile(ci_mutants.test_durations(path))
        return tomllib.loads(text)["profile"]["mutants"]

    def test_a_slow_test_gets_a_multiple_of_its_own_time(self):
        (override,) = self.limits(self.REPORT)["overrides"][:-1]
        self.assertEqual(
            override["filter"],
            "binary_id(=zed::bin/flint) & test(=design_tests::a_clicked_row)",
        )
        self.assertEqual(override["slow-timeout"], {"period": "211s", "terminate-after": 1})

    def test_every_other_test_is_stopped_after_a_minute(self):
        last = self.limits(self.REPORT)["overrides"][-1]
        self.assertEqual(last["filter"], "all()")
        self.assertEqual(last["slow-timeout"], {"period": "60s", "terminate-after": 1})

    def test_without_a_mutation_tests_have_as_long_as_in_the_ordinary_checks(self):
        configuration = tomllib.loads(ci_mutants.unmutated_profile(Path("/out/junit.xml")))
        profile = configuration["profile"]["unmutated"]
        self.assertEqual(profile["inherits"], "ci")
        self.assertNotIn("slow-timeout", profile)
        self.assertEqual(profile["junit"]["path"], "/out/junit.xml")


class IncrementalBuildTest(unittest.TestCase):
    def test_only_the_mutated_crates_are_built_incrementally(self):
        # Cargo ignores every setting of a profile when the variable is there.
        with mock.patch.dict(os.environ, CARGO_INCREMENTAL="0"):
            arguments = ci_mutants.nextest_arguments(["engine"])
            exit_code = ci_mutants.run_until(
                ["sh", "-c", 'test -z "${CARGO_INCREMENTAL+set}"'], Path("/"), None
            )
        self.assertEqual(exit_code, 0)
        self.assertIn("--config=profile.dev.incremental=false", arguments)
        self.assertIn("--config=profile.dev.package.engine.incremental=true", arguments)

    def test_the_builds_of_a_developer_stay_as_they_are(self):
        with mock.patch.dict(os.environ):
            os.environ.pop("CARGO_INCREMENTAL", None)
            arguments = ci_mutants.nextest_arguments(["engine"])
        self.assertNotIn("--config=profile.dev.incremental=false", arguments)


class ResultTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.mutants = [mutant("replace < with <=", line=7), mutant("replace start with ()", line=3)]
        self.plan = ci_mutants.Plan(
            commit="abc",
            mutants={entry.name: entry for entry in self.mutants},
            keys={"engine": "key"},
            shards=[{"engine": [entry.name for entry in self.mutants]}],
            tested_packages={"engine": ["engine"]},
            related={self.mutants[0].file: {"filter": "test(/^a::/)", "count": 3}},
            test_counts={"engine": 20},
            known={},
            left_out={},
            noise={},
        )

    def report(self, result, folder="mutants-result-0"):
        self.plan.write(self.directory / "plan.json")
        if result is not None:
            folder = self.directory / folder
            folder.mkdir(exist_ok=True)
            (folder / "result-0.json").write_text(json.dumps(result))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            ci_mutants.write_report(
                self.directory / "plan.json", self.directory, self.directory / "saved.json", "https://x"
            )
        return output.getvalue()

    def test_a_survivor_is_listed_with_its_place(self):
        survived, caught = (entry.name for entry in self.mutants)
        text = self.report({"outcomes": {survived: "missed", caught: "caught"}, "problems": []})
        self.assertIn("The tests close to them noticed 1, and **1** survived", text)
        self.assertIn("(https://x/crates/engine/src/engine.rs#L7) | `replace < with <=` |", text)
        self.assertNotIn("replace start", text)

    def test_what_was_not_tested_is_said(self):
        survived = self.mutants[0].name
        problem = {"kind": "tool", "message": "it broke"}
        text = self.report({"outcomes": {survived: "missed"}, "problems": [problem]})
        self.assertIn("it broke", text)
        self.assertIn("**1** were planned but not reached", text)
        self.assertIn("**1 of 2** possible small changes", text)

    def test_a_failing_baseline_is_told_apart_from_a_broken_tool(self):
        failing = {"kind": "baseline", "message": "tests of engine fail"}
        text = self.report({"outcomes": {}, "problems": [failing]})
        self.assertIn("fail without any mutation", text)
        self.assertNotIn("tool failed", text)
        broken = {"kind": "tool", "message": "cargo-mutants ended with 1"}
        text = self.report({"outcomes": {}, "problems": [broken]})
        self.assertIn("tool failed", text)
        self.assertNotIn("fail without any mutation", text)

    def test_the_only_result_can_be_without_a_folder(self):
        result = {"outcomes": {self.mutants[0].name: "caught"}, "problems": []}
        self.assertIn("noticed 1, and **0** survived", self.report(result, folder="."))

    def test_nothing_to_mutate_is_said(self):
        self.plan.mutants.clear()
        self.plan.shards.clear()
        self.assertIn("nothing to mutate", self.report(None))

    def test_a_sample_names_the_crates_it_leaves_out(self):
        self.plan.left_out["panel"] = 5
        text = self.report({"outcomes": {}, "problems": []})
        self.assertIn("**5** didn't fit into the time limit, so this is a sample: panel 5", text)

    def test_nothing_tried_is_not_a_success(self):
        text = self.report({"outcomes": {}, "problems": []})
        self.assertIn("**Not checked.**", text)
        self.assertNotIn("noticed 0", text)
        self.assertEqual(ci_mutants.verdict(self.plan, {}), "not checked")

    def test_the_verdict_says_how_much_was_checked(self):
        names = [entry.name for entry in self.mutants]
        self.assertEqual(ci_mutants.verdict(self.plan, {names[0]: "missed"}), "1 of 2 checked, 1 survived")
        self.assertEqual(ci_mutants.verdict(self.plan, {names[0]: "unviable"}), "not checked")
        self.plan.mutants.clear()
        self.assertIsNone(ci_mutants.verdict(self.plan, {}))

    def test_a_survivor_says_which_tests_ran(self):
        name = self.mutants[0].name
        result = {"outcomes": {name: "missed"}, "problems": [], "confirmed": []}
        self.assertIn("| not noticed by the closest tests of engine |", self.report(result))
        text = self.report({**result, "confirmed": [name]})
        self.assertIn("| missed by every test of engine |", text)

    def test_a_shard_without_a_result_is_said(self):
        self.assertIn("shard 1 ended without a result", self.report(None))

    def test_a_later_push_reuses_results_of_the_same_crate(self):
        outcomes = {self.mutants[0].name: "missed"}
        self.report({"outcomes": outcomes, "problems": []})
        saved = ci_mutants.load_results(self.directory / "saved.json")
        self.assertEqual(
            ci_mutants.known_outcomes(self.mutants, {"engine": "key"}, saved), outcomes
        )
        self.assertEqual(ci_mutants.known_outcomes(self.mutants, {"engine": "new"}, saved), {})

    def test_outcomes_are_read_from_cargo_mutants(self):
        path = self.directory / "outcomes.json"
        path.write_text(
            json.dumps(
                {
                    "outcomes": [
                        {"scenario": "Baseline", "summary": "Success"},
                        {"scenario": {"Mutant": {"name": "a"}}, "summary": "MissedMutant"},
                        {"scenario": {"Mutant": {"name": "b"}}, "summary": "CaughtMutant"},
                    ]
                }
            )
        )
        self.assertEqual(ci_mutants.read_outcomes(path, ["a", "c"]), {"a": "missed"})
        self.assertEqual(ci_mutants.read_outcomes(self.directory / "none.json", ["a"]), {})

    def test_mutants_with_the_same_tests_run_together(self):
        related = {"a.rs": {"filter": "x", "count": 1}, "b.rs": {"filter": "x", "count": 1}, "c.rs": {"filter": "", "count": 9}}
        names = ["a.rs:1:1: m", "c.rs:1:1: m", "b.rs:1:1: m"]
        self.assertEqual(
            ci_mutants.by_filter(names, related),
            {"x": ["a.rs:1:1: m", "b.rs:1:1: m"], "": ["c.rs:1:1: m"]},
        )

    def test_only_the_lines_of_the_chosen_mutants_are_in_the_diff(self):
        text = "one\ntwo\nthree\nfour\nfive\n"
        self.assertEqual(
            ci_mutants.diff_of_lines({"a.rs": text}, {"a.rs": {5, 2, 3}}),
            "--- a/a.rs\n+++ b/a.rs\n@@ -1,0 +2,2 @@\n+two\n+three\n@@ -2,0 +5,1 @@\n+five\n",
        )


class BaselineTest(unittest.TestCase):
    def test_tests_get_the_time_limits_of_the_checks(self):
        script = "import os, sys; sys.exit(os.environ.get('NEXTEST_PROFILE') != 'ci')"
        self.assertEqual(ci_mutants.run_until([sys.executable, "-c", script], Path.cwd(), None), 0)

    def test_failing_tests_and_builds_are_the_baseline(self):
        for exit_code in (100, 101):
            with self.subTest(exit_code):
                self.assertEqual(ci_mutants.baseline_problem(["engine"], exit_code).kind, "baseline")

    def test_any_other_end_is_the_tool(self):
        for exit_code in (1, 96, -9):
            with self.subTest(exit_code):
                self.assertEqual(ci_mutants.baseline_problem(["engine"], exit_code).kind, "tool")


class GateTest(unittest.TestCase):
    """Only a green full run of the current commit starts mutation testing."""

    def run_of_checks(self, **changes):
        run = {
            "id": 7,
            "run_attempt": 1,
            "conclusion": "success",
            "event": "pull_request",
            "head_sha": "abc",
            "head_branch": "feature",
            "head_repository": {"full_name": "owner/name"},
            "repository": {"full_name": "owner/name", "default_branch": "main"},
        }
        return {**run, **changes}

    def reason(self, run=None, head="abc", files=("crates/engine/src/engine.rs",), **changes):
        run = run or self.run_of_checks()
        state = {
            "jobs": [{"name": "Checks result", "conclusion": "success"}],
            "newest": {"id": 7, "run_attempt": 1},
            "pull": {"state": "open", "draft": False, "merged_at": None},
            **changes,
        }
        return ci_mutants.skip_reason(
            run, head, list(files), state["jobs"], state["newest"], state["pull"]
        )

    def test_a_green_run_of_the_latest_commit_starts(self):
        self.assertIsNone(self.reason())

    def test_a_run_that_did_not_pass_does_not_start(self):
        for conclusion in ("failure", "cancelled", "timed_out", "skipped", None):
            with self.subTest(conclusion):
                self.assertIsNotNone(self.reason(self.run_of_checks(conclusion=conclusion)))

    def test_only_runs_of_pull_requests_start(self):
        self.assertIsNotNone(self.reason(self.run_of_checks(event="workflow_dispatch")))

    def test_only_a_full_run_starts(self):
        for jobs in (
            [{"name": "Draft checks result", "conclusion": "success"}],
            [{"name": "Checks result", "conclusion": "skipped"}],
            [{"name": "Plan", "conclusion": "success"}],
            [],
        ):
            with self.subTest(jobs):
                self.assertIsNotNone(self.reason(jobs=jobs))

    def test_a_run_that_a_newer_one_or_attempt_replaced_does_not_start(self):
        self.assertIsNotNone(self.reason(newest={"id": 8, "run_attempt": 1}))
        self.assertIsNotNone(self.reason(newest={"id": 7, "run_attempt": 2}))
        self.assertIsNotNone(self.reason(newest=None))

    def test_a_draft_or_abandoned_pull_request_does_not_start(self):
        for pull in (
            {"state": "open", "draft": True, "merged_at": None},
            {"state": "closed", "draft": False, "merged_at": None},
            None,
        ):
            with self.subTest(pull):
                self.assertIsNotNone(self.reason(pull=pull))
        merged = {"state": "closed", "draft": False, "merged_at": "2026-01-01T00:00:00Z"}
        self.assertIsNone(self.reason(pull=merged))

    def test_a_replaced_or_deleted_commit_does_not_start(self):
        self.assertIsNotNone(self.reason(head="def"))
        self.assertIsNotNone(self.reason(head=None))

    def test_code_from_a_fork_is_never_run(self):
        fork = {"full_name": "someone/name"}
        self.assertIsNotNone(self.reason(self.run_of_checks(head_repository=fork)))
        self.assertIsNotNone(self.reason(self.run_of_checks(head_repository=None)))

    def test_the_default_branch_is_never_tested(self):
        self.assertIsNotNone(self.reason(self.run_of_checks(head_branch="main")))

    def test_a_change_without_rust_code_does_not_start(self):
        self.assertIsNotNone(self.reason(files=("docs/development.md",)))
        self.assertIsNone(self.reason(files=("script/ci-mutants",)))


def checks_run(sha="abc", branch="feature", run_id=7, **changes):
    short = {"full_name": "owner/name"}
    run = {
        "id": run_id,
        "run_attempt": 1,
        "status": "completed",
        "conclusion": "success",
        "event": "pull_request",
        "head_sha": sha,
        "head_branch": branch,
        "head_repository": short,
        "repository": short,
    }
    return {**run, **changes}


def pull_request(sha="abc", branch="feature"):
    return {
        "state": "open",
        "draft": False,
        "merged_at": None,
        "head": {"sha": sha, "ref": branch, "repo": {"full_name": "owner/name"}},
        "base": {"sha": "base", "ref": "main"},
    }


class SweepTest(unittest.TestCase):
    """What the job that follows a run of the checks starts and cancels."""

    def setUp(self):
        self.heads = {"feature": "abc"}
        self.pulls = [pull_request()]
        self.checks = [checks_run()]
        self.mutants = []
        self.dispatched = []
        # Branches whose workflow file is from before "workflow_dispatch".
        self.outdated = set()

    def dispatch(self, repository, branch, commit, base):
        if branch in self.outdated:
            return False
        self.dispatched.append(f"inputs[commit]={commit}")
        return True

    def answer(self, path):
        query = dict(re.findall(r"[?&](\w+)=([^&]+)", path))
        if "matching-refs" in path:
            branch = path.split("heads/")[1]
            head = self.heads.get(branch)
            return [{"ref": f"refs/heads/{branch}", "object": {"sha": head}}] if head else []
        if "/commits/" in path:
            return [pull for pull in self.pulls if pull["head"]["sha"] == path.split("/")[-2]]
        if "/compare/" in path:
            return {"files": [{"filename": "a.rs"}], "merge_base_commit": {"sha": "base"}}
        if "/jobs" in path:
            return {"jobs": [{"name": "Checks result", "conclusion": "success"}]}
        if "/pulls?" in path:
            return self.pulls
        runs = self.mutants if "mutants.yml" in path else self.checks
        for key in ("status", "head_sha"):
            if key in query:
                runs = [run for run in runs if run[key] == query[key]]
        return {"workflow_runs": runs}

    def sweep(self, run):
        """What was posted to GitHub after `run`, as the event sends it."""
        event = {
            "workflow_run": run,
            # "workflow_run.repository" is a short form, which doesn't name the default branch.
            "repository": {"full_name": "owner/name", "default_branch": "main"},
        }
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "event.json"
            path.write_text(json.dumps(event))
            with mock.patch.object(ci_mutants, "github", self.answer):
                with mock.patch.object(ci_mutants.ci_plan, "command_output") as command:
                    with mock.patch.object(ci_mutants, "cancel") as cancel:
                        with mock.patch.object(ci_mutants, "dispatch", self.dispatch):
                            with contextlib.redirect_stderr(io.StringIO()):
                                ci_mutants.gate(path)
        command.assert_not_called()
        cancelled = [f"cancel {call.args[1]}" for call in cancel.call_args_list]
        return cancelled + self.dispatched

    def failed_elsewhere(self):
        return checks_run("zzz", "other", 9, conclusion="failure")

    def test_the_commit_of_the_event_is_started_once(self):
        posted = self.sweep(self.checks[0])
        self.assertEqual(len(posted), 1)
        self.assertIn("inputs[commit]=abc", posted[0])

    def test_a_commit_that_waited_starts_after_another_run_ends(self):
        self.assertIn("inputs[commit]=abc", self.sweep(self.failed_elsewhere())[0])

    def test_a_branch_that_cannot_be_started_does_not_stop_the_others(self):
        self.heads["old"] = "o"
        self.pulls.insert(0, pull_request("o", "old"))
        self.checks.insert(0, checks_run("o", "old", 8))
        self.outdated = {"old"}
        self.assertEqual(self.sweep(self.failed_elsewhere()), ["inputs[commit]=abc"])

    def test_nothing_starts_while_two_pull_requests_are_checked(self):
        self.checks += [
            checks_run("d", "d", 10, status="queued", conclusion=None),
            checks_run("e", "e", 11, status="in_progress", conclusion=None),
        ]
        self.assertEqual(self.sweep(self.checks[0]), [])

    def test_a_commit_is_not_started_again(self):
        self.mutants = [checks_run(event="workflow_dispatch", conclusion="failure")]
        self.assertEqual(self.sweep(self.checks[0]), [])

    def test_the_run_of_a_replaced_commit_is_cancelled(self):
        self.mutants = [
            checks_run("old", run_id=20, status="in_progress", conclusion=None),
            checks_run("abc", run_id=21, status="queued", conclusion=None),
        ]
        posted = self.sweep(checks_run(status="requested", conclusion=None))
        self.assertEqual(len(posted), 1)
        self.assertEqual(posted[0], "cancel 20")


class CancelTest(unittest.TestCase):
    def cancel(self, exit_code, error):
        completed = subprocess.CompletedProcess([], exit_code, b"", error)
        with mock.patch.object(ci_mutants.subprocess, "run", return_value=completed):
            with contextlib.redirect_stderr(io.StringIO()):
                ci_mutants.cancel("owner/name", 20)

    def test_a_run_that_has_just_finished_needs_no_cancelling(self):
        self.cancel(1, b"gh: Cannot cancel a workflow run that is completed. (HTTP 409)")

    def test_any_other_refusal_fails_the_job(self):
        with self.assertRaises(SystemExit):
            self.cancel(1, b"gh: Resource not accessible by integration (HTTP 403)")


class DispatchTest(unittest.TestCase):
    def dispatch(self, exit_code, error):
        completed = subprocess.CompletedProcess([], exit_code, b"", error)
        with mock.patch.object(ci_mutants.subprocess, "run", return_value=completed):
            with contextlib.redirect_stderr(io.StringIO()):
                return ci_mutants.dispatch("owner/name", "old", "abc", "base")

    def test_an_outdated_workflow_file_is_passed_over(self):
        error = b"gh: Workflow does not have 'workflow_dispatch' trigger (HTTP 422)"
        self.assertFalse(self.dispatch(1, error))
        self.assertTrue(self.dispatch(0, b""))

    def test_any_other_refusal_fails_the_job(self):
        with self.assertRaises(SystemExit):
            self.dispatch(1, b"gh: Unexpected inputs provided (HTTP 422)")


if __name__ == "__main__":
    unittest.main()
