import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY, load_script

code_size = load_script("check-code-size")

RECORD = ".config/oversized-code.txt"
LARGE = "crates/panel/src/large.rs"


def lines(count):
    return "".join(f"// {number}\n" for number in range(count))


def function(name, length):
    return f"fn {name}() {{\n" + "    step();\n" * (length - 2) + "}\n"


class FunctionLengthTest(unittest.TestCase):
    def lengths(self, text):
        return [(found.name, found.line, found.length) for found in code_size.functions(text)]

    def test_names_functions_after_what_contains_them(self):
        text = """\
impl<T: Fn(u8) -> u8> Iterator for walk::Tree<'_, Vec<T>>
where
    T: Clone,
{
    fn next(&mut self) -> Option<impl Iterator<Item = [u8; 4]>> {
        fn inner() {}
        None
    }
}
trait Walk {
    fn required(&self) -> [u8; 2];
    fn provided(&self) {
    }
}
mod outside;
mod inside {
    async fn r#match(
        first: u8,
    ) {
    }
}
"""
        self.assertEqual(
            self.lengths(text),
            [
                ("Tree::next::inner", 6, 1),
                ("Tree::next", 5, 4),
                ("Walk::provided", 12, 2),
                ("inside::match", 17, 4),
            ],
        )

    def test_ignores_braces_that_are_not_code(self):
        text = """\
fn braces<'a>(text: &'a str) {
    // }
    /* } /* } */ } */
    let text = "} \\" }";
    let raw = r#"} " }"#;
    let bytes = (b'}', '\\'', '\\u{7d}', br"}\\");
    let nested = || { if true { 1 } else { 2 } };
}
fn next() {}
"""
        self.assertEqual(self.lengths(text), [("braces", 1, 8), ("next", 9, 1)])


class CheckTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        (self.root / "script").mkdir()
        (self.root / ".config").mkdir()
        shutil.copy(SCRIPT_DIRECTORY / "check-code-size", self.root / "script")
        self.git("init", "--quiet", "--initial-branch", "main")
        self.write(LARGE, lines(1200))
        self.write("crates/panel/src/steps.rs", function("paint", 200) + function("short", 20))
        self.write("crates/panel/src/small.rs", lines(10))
        self.commit()
        self.assertEqual(self.run_script("--base", "HEAD", "--update").returncode, 0)
        self.commit()
        self.base = self.git("rev-parse", "HEAD").strip()

    def git(self, *arguments):
        identity = ("-c", "user.name=Test", "-c", "user.email=test@example.com")
        return subprocess.run(
            ["git", *identity, *arguments], cwd=self.root, capture_output=True, text=True, check=True
        ).stdout

    def commit(self):
        self.git("add", "--all")
        self.git("commit", "--quiet", "--message", "Change")

    def write(self, path, text):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def run_script(self, *arguments, event=None):
        return subprocess.run(
            [self.root / "script/check-code-size", *arguments],
            cwd=self.root,
            input=json.dumps(event),
            capture_output=True,
            text=True,
            check=False,
        )

    def check(self):
        return self.run_script("--base", self.base)

    def assert_passes(self):
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def assert_fails(self, *messages):
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        for message in messages:
            self.assertIn(message, result.stderr)

    def assert_passes_after_update(self):
        self.assert_fails("out of date", "--update")
        updated = self.run_script("--base", self.base, "--update")
        self.assertEqual(updated.returncode, 0, updated.stderr)
        self.assert_passes()

    def edit_record(self, before, after):
        record = (self.root / RECORD).read_text(encoding="utf-8")
        self.assertIn(before, record)
        self.write(RECORD, record.replace(before, after))

    def test_an_unchanged_repository_passes(self):
        self.assert_passes()

    def test_a_new_file_has_to_stay_within_the_limit(self):
        self.write("crates/panel/src/new.rs", lines(1000))
        self.assert_passes()
        self.write("crates/panel/src/new.rs", lines(1001))
        self.assert_fails(
            "new.rs: has 1001 lines, the limit is 1000",
            "`crates/panel/src/new/<topic>.rs`",
            "`mod <topic>;`",
            "`crates/panel/src/new/<topic>/tests.rs`",
        )

    def test_modules_of_a_crate_root_are_beside_it(self):
        self.write("crates/panel/src/panel.rs", lines(1001))
        self.assert_fails("to `crates/panel/src/<topic>.rs`")

    def test_a_test_file_may_be_longer(self):
        for path in ("crates/panel/src/new/tests.rs", "crates/panel/tests/all/opening.rs"):
            self.write(path, lines(1500))
            self.assert_passes()
            self.write(path, lines(1501))
            self.assert_fails("has 1501 lines, the limit is 1500", "Move the tests of one topic")
            self.write(path, "")

    def test_a_long_file_may_not_grow_by_one_line(self):
        self.write(LARGE, lines(1201))
        self.assert_fails("large.rs: grew from 1200 to 1201 lines", "may only get shorter")

    def test_a_larger_number_in_the_record_does_not_help(self):
        self.write(LARGE, lines(1201))
        self.edit_record(f"{LARGE} 1200", f"{LARGE} 1201")
        self.commit()
        self.assert_fails("grew from 1200 to 1201")

    def test_update_does_not_record_growth(self):
        self.write(LARGE, lines(1201))
        before = (self.root / RECORD).read_text(encoding="utf-8")
        self.assertEqual(self.run_script("--base", self.base, "--update").returncode, 1)
        self.assertEqual((self.root / RECORD).read_text(encoding="utf-8"), before)

    def test_a_shorter_file_lowers_the_ceiling(self):
        self.write(LARGE, lines(1100))
        self.assert_passes_after_update()
        self.commit()
        self.base = self.git("rev-parse", "HEAD").strip()
        self.write(LARGE, lines(1101))
        self.assert_fails("grew from 1100 to 1101")

    def test_a_file_that_became_short_leaves_the_record(self):
        self.write(LARGE, lines(900))
        self.assert_passes_after_update()
        self.assertNotIn(LARGE, (self.root / RECORD).read_text(encoding="utf-8"))

    def test_a_long_file_can_be_moved_but_not_copied(self):
        self.git("mv", LARGE, "crates/panel/src/moved.rs")
        self.assert_passes_after_update()
        self.write(LARGE, lines(1200))
        self.assert_fails("1200 lines, the limit is 1000")

    def test_a_file_that_other_pull_requests_made_long_fails_only_when_touched(self):
        path = "crates/panel/src/new.rs"
        self.write(path, lines(1010))
        self.commit()
        self.base = self.git("rev-parse", "HEAD").strip()
        self.write("crates/panel/src/small.rs", lines(11))
        self.assert_passes()
        self.write(path, lines(1011))
        self.assert_fails("grew from 1010 to 1011")
        self.write(path, lines(1009))
        self.assert_passes_after_update()

    def test_a_new_function_has_to_stay_within_the_limit(self):
        self.write("crates/panel/src/new.rs", function("draw", 150))
        self.assert_passes()
        self.write("crates/panel/src/new.rs", lines(3) + function("draw", 151))
        self.assert_fails("new.rs:4: `draw` has 151 lines, the limit is 150")

    def test_a_long_function_may_not_grow_by_one_line(self):
        self.write("crates/panel/src/steps.rs", function("paint", 201) + function("short", 20))
        self.assert_fails("steps.rs:1: `paint` grew from 200 to 201 lines")

    def test_a_function_does_not_grow_into_the_place_of_another(self):
        self.write("crates/panel/src/steps.rs", function("short", 180))
        self.assert_fails("`short` has 180 lines")

    def test_a_long_function_can_be_shortened_renamed_and_moved(self):
        self.write("crates/panel/src/steps.rs", function("paint", 160) + function("short", 20))
        self.assert_passes_after_update()
        self.write("crates/panel/src/steps.rs", function("draw", 200) + function("short", 20))
        self.assert_passes_after_update()
        self.write("crates/panel/src/steps.rs", function("short", 20))
        self.write("crates/panel/src/other.rs", function("paint", 200))
        self.assert_passes_after_update()

    def test_a_long_function_can_not_be_copied(self):
        self.write("crates/panel/src/other.rs", function("paint", 200))
        self.assert_fails("other.rs:1: `paint` has 200 lines")

    def test_code_can_not_be_hidden(self):
        for text, message in (
            ('include!("rest.inc");\n', "a new `include!`"),
            ("#[rustfmt::skip]\nfn dense() {}\n", "a new `rustfmt::skip`"),
            ('#[path = "rest.inc"]\nmod rest;\n', "`rest.inc` has to end in `.rs`"),
        ):
            self.write("crates/panel/src/small.rs", text)
            self.assert_fails(message)
        self.write("crates/panel/src/small.rs", '// include!("rest.rs")\n')
        self.assert_passes()

    def test_an_attribute_does_not_help(self):
        self.write("crates/panel/src/new.rs", "#![allow(clippy::all)]\n" + lines(1000))
        self.assert_fails("has 1001 lines")

    def test_the_record_decides_without_a_base(self):
        self.assertEqual(self.run_script().returncode, 0)
        self.write(LARGE, lines(1201))
        result = self.run_script()
        self.assertEqual(result.returncode, 1)
        self.assertIn("grew from 1200 to 1201", result.stderr)

    def edited(self, path):
        event = {"tool_name": "Edit", "tool_input": {"file_path": str(self.root / path)}}
        return self.run_script("--hook", event=event)

    def test_the_hook_warns_about_the_edited_file(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.write(LARGE, lines(1201))
        refused = self.edited(LARGE)
        self.assertEqual(refused.returncode, 2)
        self.assertIn("grew from 1200 to 1201", refused.stderr)
        self.write(LARGE, lines(1100))
        for path in (LARGE, "crates/panel/src/small.rs", "missing.rs", "README.md"):
            result = self.edited(path)
            self.assertEqual((result.returncode, result.stderr), (0, ""), path)

    def test_the_hook_allows_a_function_that_is_being_moved(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.write("crates/panel/src/other.rs", function("paint", 200))
        self.assertEqual(self.edited("crates/panel/src/other.rs").returncode, 0)


if __name__ == "__main__":
    unittest.main()
