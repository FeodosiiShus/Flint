import contextlib
import io
import json
import os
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
        text = self.report({"outcomes": {survived: "missed"}, "problems": ["it broke"]})
        self.assertIn("it broke", text)
        self.assertIn("**1** were planned but not reached", text)
        self.assertIn("**1 of 2** possible small changes", text)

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


if __name__ == "__main__":
    unittest.main()
