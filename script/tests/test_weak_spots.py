import json
import tempfile
import unittest
from pathlib import Path

from script_loader import load_script

weak_spots = load_script("weak-spots")
Source = weak_spots.Source

SOURCE = """\
impl<T: Into<String>> Store for Disk<T> {
    fn save(&self, path: &Path) -> Result<()> {
        if path.exists() {
            self.fs.atomic_write(path)?;
        }
        Ok(())
    }
}

fn outer(sizes: [u8; 4]) {
    fn inner() {
        // fn comment() {
        call("fn text() {");
    }
    inner();
}

trait Store {
    fn save(&self, path: &Path) -> Result<()>;
}

fn render_row() -> impl IntoElement {
    row();
    row();
    row();
}
"""


def spots(ran, missed, survivors=None, changes=None, knows_git=True, text=SOURCE):
    source = Source(text)
    return {
        spot.name: spot
        for spot in weak_spots.find_spots(
            "store",
            "a.rs",
            source,
            source.functions(),
            ran,
            missed,
            survivors or {},
            changes or {},
            knows_git,
        )
    }


class FunctionTest(unittest.TestCase):
    def test_functions_have_the_name_of_their_type(self):
        found = {
            function.name: (function.line, function.end) for function in Source(SOURCE).functions()
        }
        self.assertEqual(
            found,
            {"Disk::save": (2, 7), "outer": (10, 16), "inner": (11, 14), "render_row": (22, 26)},
        )

    def test_a_line_belongs_to_the_innermost_function(self):
        lines = {function.name: function.lines for function in Source(SOURCE).functions()}
        self.assertEqual(lines["outer"], {10, 15, 16})

    def test_the_type_of_an_implementation(self):
        for header, name in {
            "impl Foo": "Foo",
            "impl<T: Foo<U>> Bar<T> for Baz<T> where T: Copy": "Baz",
            "impl From<a::B> for c::D": "D",
            "impl<F: Fn() -> bool> Check<F>": "Check",
            "pub trait Fs: Send + Sync": "Fs",
        }.items():
            with self.subTest(header):
                self.assertEqual(weak_spots.implemented_type(header), name)

    def test_blocks_for_macos_are_found(self):
        text = 'fn a() {\n    if cfg!(target_os = "macos") {\n        b();\n    } else {\n        c();\n    }\n}\n'
        self.assertEqual(Source(text).lines_only_at_runtime_on("macos"), {3})


class MeasurementTest(unittest.TestCase):
    def test_lines_are_read_for_files_of_the_repository(self):
        lcov = "SF:/repo/a.rs\nDA:1,3\nDA:2,0\nDA:3,0\nend_of_record\nSF:/other/b.rs\nDA:1,1\n"
        self.assertEqual(
            weak_spots.read_lcov(lcov.splitlines(), Path("/repo")),
            {"a.rs": {"ran": [[1, 1]], "missed": [[2, 3]]}},
        )

    def test_a_line_is_covered_when_any_shard_runs_it(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = []
            for index, (ran, missed) in enumerate(
                [([[1, 2]], [[3, 5]]), ([[4, 4]], [[1, 3], [5, 5]])]
            ):
                paths.append(Path(directory) / f"{index}.json")
                files = {"a.rs": {"ran": ran, "missed": missed}}
                paths[-1].write_text(json.dumps({"failed": [f"test {index}"], "files": files}))
            lines, failed = weak_spots.merge_measurements(paths)
        self.assertEqual(lines, {"a.rs": ({1, 2, 4}, {3, 5})})
        self.assertEqual(failed, ["test 0", "test 1"])


class ChangesTest(unittest.TestCase):
    def test_changes_are_counted_by_function(self):
        log = [
            "commit:one",
            "+++ b/crates/a/src/a.rs",
            "@@ -5 +5 @@ impl A {",
            "@@ -9 +9 @@ fn changed(&self) {",
            "+    let x = 1;",
            "+fn added() {",
            "+++ /dev/null",
            "@@ -1 +0,0 @@ fn deleted() {",
        ]
        self.assertEqual(
            list(weak_spots.changed_functions(log)),
            [("one", "crates/a/src/a.rs", "changed"), ("one", "crates/a/src/a.rs", "added")],
        )

    def test_the_history_of_a_function_survives_a_move(self):
        functions = {
            "a/new.rs": Source("fn moved() {}\nfn common() {}").functions(),
            "a/old.rs": Source("fn common() {}").functions(),
        }
        by_file = {
            ("a/old.rs", "moved"): {"one", "two"},
            ("a/new.rs", "moved"): {"two"},
            ("a/old.rs", "common"): {"one"},
        }
        self.assertEqual(
            weak_spots.changes_by_function(by_file, functions, lambda path: path.split("/")[0]),
            {"a/new.rs": {"moved": 2}, "a/old.rs": {"common": 1}},
        )

    def test_the_function_of_a_mutant(self):
        for change, function in {
            "delete ! in <impl Render for Menu<T>>::render": "Menu::render",
            "replace Motion::panel -> Self with Default::default()": "Motion::panel",
            "replace < with <= in helper": "helper",
            "delete -": None,
        }.items():
            with self.subTest(change):
                self.assertEqual(weak_spots.mutated_function(change), function)

    def test_the_newest_outcome_of_a_mutant_counts(self):
        fixed, missed = "a.rs:1:2: delete ! in fixed", "a.rs:3:4: delete ! in missed"
        with tempfile.TemporaryDirectory() as directory:
            for name, outcome in {"1": "missed", "2": "caught"}.items():
                content = {"key": {fixed: outcome, missed: "missed"}}
                (Path(directory) / f"{name}.json").write_text(json.dumps(content))
            survivors = weak_spots.read_survivors(Path(directory))
        self.assertEqual(survivors, {"a.rs": {"delete ! in missed": "missed"}})


class RankingTest(unittest.TestCase):
    def test_a_write_that_never_runs_is_worse_than_one_that_does(self):
        untested = spots({2, 3, 6, 7}, {4, 5})
        self.assertEqual(untested, {})
        untested = spots({2, 3}, {4, 5, 6, 7})["Disk::save"]
        nearby = spots({2, 3, 4}, {5, 6, 7})["Disk::save"]
        self.assertEqual(untested.writes_untested, ["files"])
        self.assertEqual((nearby.writes_untested, nearby.writes), ([], ["files"]))
        self.assertGreater(untested.danger, nearby.danger)

    def test_changes_and_survivors_raise_the_danger(self):
        quiet = spots(set(), {10, 15, 16})["outer"]
        busy = spots(set(), {10, 15, 16}, changes={"outer": 7})["outer"]
        surviving = spots({10, 15, 16}, set(), survivors={"delete ! in outer": "outer"})["outer"]
        self.assertGreater(busy.danger, quiet.danger)
        self.assertGreater(surviving.danger, 0)
        self.assertEqual(surviving.reasons(), "1 mutant survived")

    def test_drawing_matters_less(self):
        found = spots(set(), {11, 12, 13, 14, 22, 23, 24, 25, 26})
        self.assertLess(found["render_row"].danger, found["inner"].danger)

    def test_git_words_only_count_in_crates_that_know_git(self):
        text = "fn drop_all() {\n    list.create_branch();\n    a();\n}\n"
        missed = {1, 2, 3, 4}
        self.assertEqual(spots(set(), missed, text=text)["drop_all"].writes_untested, ["Git"])
        self.assertEqual(
            spots(set(), missed, text=text, knows_git=False)["drop_all"].writes_untested, []
        )


class ListTest(unittest.TestCase):
    def listing(self, current):
        spot = spots({2, 3}, {4, 5, 6, 7})["Disk::save"]
        crates = {"store": {"ran": 2, "missed": 4, "macos": 9}}
        result = weak_spots.Report(commit="0123456789", crates=crates, spots=[spot])
        return weak_spots.listing(result, "store", 10, {spot.name: current(spot)})

    def test_a_function_that_moved_is_listed_where_it_is_now(self):
        text = self.listing(lambda spot: [("b.rs", 102, spot.digest)])
        self.assertIn("1. Disk::save  b.rs:102", text)
        self.assertIn("lines that never run: 104-107", text)
        self.assertIn("9 more lines exist only on macOS and were not measured", text)

    def test_a_changed_function_has_no_line_numbers(self):
        text = self.listing(lambda spot: [("a.rs", 2, "other")])
        self.assertIn("changed since it was measured", text)
        self.assertNotIn("lines that never run", text)

    def test_a_deleted_function_is_left_out(self):
        self.assertIn("No weak spots", self.listing(lambda spot: []))


if __name__ == "__main__":
    unittest.main()
