import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY


SAMPLES = SCRIPT_DIRECTORY.parent / "tooling/lints/ui"


def fields(count, kind="u32", start=0):
    return "".join(f"    /// One\n    field_{number}: {kind},\n" for number in range(start, start + count))


def methods(first, last):
    return "".join(f"    pub fn method_{number}(&self) {{}}\n" for number in range(first, last))


OLD = f"""#[derive(Clone)]
pub struct Old {{
{fields(11)}}}

pub struct Fine {{
{fields(7)}{fields(3, "Option<u32>", 7)}}}

enum Shape {{
    Small,
    Large {{
{fields(11, start=20)}    }},
}}

fn old(a: u32, b: u32, c: u32, d: u32) {{
    a;
}}
fn below() {{}}
"""


class AgentLimitsTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repository = Path(folder.name)
        self.file = self.repository / "crates/one/src/one.rs"
        self.file.parent.mkdir(parents=True)
        self.file.write_text(OLD)
        self.git("init", "--quiet")
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", "Start")

    def git(self, *arguments):
        identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
        subprocess.run(["git", *identity, *arguments], cwd=self.repository, check=True)

    def lines(self, *arguments):
        call = [str(SCRIPT_DIRECTORY / "agent-limits"), *arguments]
        result = subprocess.run(call, cwd=self.repository, check=True, capture_output=True, text=True)
        self.assertEqual(result.stderr, "")
        return result.stdout.splitlines()

    def limits(self, *arguments):
        return [line.split(": ")[:2] for line in self.lines(*arguments)]

    def rules(self, text):
        """The rules that CI would report for the file with this text."""
        self.file.write_text(text)
        return [rule.removeprefix("too_many_") for _, rule in self.limits("HEAD")]

    def start_with(self, text):
        self.file.write_text(text)
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", "Another start")

    def test_it_says_of_the_samples_what_the_lints_say(self):
        """The lints prove with these samples what they count, so a lint that changes needs a change here."""
        finding = re.compile(r"^warning: (.* limit \d+): .*\n *--> \$DIR/\S+\.rs:(\d+):", re.MULTILINE)
        for rule in ("too_many_fields", "too_many_optional_fields", "too_many_parameters", "too_many_methods"):
            with self.subTest(rule):
                sample = self.file.parent / "sample.rs"
                sample.write_text((SAMPLES / f"{rule}.rs").read_text())
                expected = [
                    f"crates/one/src/sample.rs:{line}: {rule}: {what}"
                    for what, line in finding.findall((SAMPLES / f"{rule}.stderr").read_text())
                ]
                self.assertGreater(len(expected), 3)
                # What follows the limit is advice, and a file of samples has things over the other limits too.
                found = [re.sub(r"( limit \d+): .*", r"\1", line) for line in self.lines("HEAD") if f": {rule}: " in line]
                self.assertEqual(found, expected)

    def test_what_a_change_touches_has_to_keep_the_limits(self):
        function = "fn changed({}) {{}}\n"
        cases = (
            ("nothing", OLD, []),
            ("another place", OLD + "// More\n", []),
            ("a field less is still too many", OLD.replace(fields(11), fields(12).replace("field_3", "other"), 1), [["pub struct Old", "too_many_fields"]]),
            ("a line of an old struct taken out", OLD.replace("    /// One\n    field_5: u32,\n", "    field_5: u32,\n", 1), [["pub struct Old", "too_many_fields"]]),
            ("the eleventh field", OLD.replace(fields(3, "Option<u32>", 7), fields(3, "Option<u32>", 7) + "    last: u32,\n"), [["pub struct Fine", "too_many_fields"]]),
            ("the fourth option", "field_6: Option<u32>".join(OLD.rsplit("field_6: u32", 1)), [["pub struct Fine", "too_many_optional_fields"]]),
            ("the body of an old function", OLD.replace("    a;", "    b;"), [["fn old", "too_many_parameters"]]),
            ("four parameters", OLD + function.format("a: u32, b: &str, c: u32, d: u32"), [["fn changed", "too_many_parameters"]]),
            ("contexts", OLD + function.format("&self, a: u32, b: u32, c: u32, window: &mut Window, cx: &mut gpui::Context<'_, Self>, app: &App"), []),
            ("a method of a foreign trait", OLD + "impl Trait for One {\n    " + function.format("a: u32, b: u32, c: u32, d: u32") + "}\n", []),
            ("a method", OLD + "impl One {\n    " + function.format("a: u32, b: u32, c: u32, d: u32") + "}\n", [["    fn changed", "too_many_parameters"]]),
            ("only what stood below an old function", OLD.removesuffix("fn below() {}\n"), []),
            ("an attribute of an old struct", OLD.replace("#[derive(Clone)]", "#[derive(Clone, Copy)]"), [["pub struct Old", "too_many_fields"]]),
            ("another variant of the same enum", OLD.replace("    Small,\n", "    Small(u32),\n"), [["    Large {", "too_many_fields"]]),
        )
        for name, text, expected in cases:
            with self.subTest(name):
                self.file.write_text(text)
                places = [[f"crates/one/src/one.rs:{text[:text.index(item)].count(chr(10)) + 1}", rule] for item, rule in expected]
                self.assertEqual(self.limits("HEAD"), places)

    def test_a_new_file_counts_and_one_that_only_moved_does_not(self):
        (self.file.parent / "new.rs").write_text(OLD)
        self.assertEqual(len(self.limits("HEAD")), 3)
        (self.file.parent / "new.rs").unlink()
        self.git("mv", "crates/one/src/one.rs", "crates/one/src/moved.rs")
        self.assertEqual(self.limits("HEAD"), [])

    def test_a_deleted_file_is_not_scanned(self):
        self.file.unlink()
        result = subprocess.run(
            [str(SCRIPT_DIRECTORY / "agent-limits"), "HEAD"], cwd=self.repository, capture_output=True, text=True
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertNotIn("ev/null", result.stderr)

    def test_a_deleted_file_is_no_finding(self):
        other = self.file.parent / "other.rs"
        other.write_text("fn other() {}\n")
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", "Two files")
        other.unlink()
        call = [str(SCRIPT_DIRECTORY / "agent-limits"), "HEAD"]
        result = subprocess.run(call, cwd=self.repository, capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout + result.stderr), (0, ""), "whatever it prints goes to the writer as a finding")

    def test_a_commit_that_is_not_there_is_an_error(self):
        call = [str(SCRIPT_DIRECTORY / "agent-limits"), "missing"]
        result = subprocess.run(call, cwd=self.repository, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0, "silence would mean that all is well")
        self.assertEqual(result.stdout, "")

    def test_it_lists_the_types_of_a_crate_that_are_over_a_limit(self):
        both = f"struct Both {{\n{fields(11, 'Option<u32>')}}}\nimpl Both {{\n{methods(0, 21)}}}\n"
        text = f"{OLD}trait Show {{\n{methods(0, 11)}}}\n{both}"
        self.file.write_text(text)
        expected = (
            ("11 fields (limit 10), so add no field", "pub struct Old", "Old"),
            ("11 fields (limit 10), so add no field", "    Large {", "Shape::Large"),
            ("11 methods (limit 10), so add no method", "trait Show", "Show"),
            ("11 fields (limit 10), 11 optional fields (limit 3), 21 methods (limit 20), so add no field and no method", "struct Both", "Both"),
        )
        self.assertEqual(
            self.lines("--types", "crates/one"),
            [f"{advice}: crates/one/src/one.rs:{text[:text.index(item)].count(chr(10)) + 1}: {name}" for advice, item, name in expected],
        )

    def test_which_parameters_count(self):
        cases = (
            # Written, and how many the lint counts.
            ("fn changed(self: Arc<Self>, a: u32, b: u32, c: u32) {}", 3),
            ("fn changed(a: u32, (b, c): (u32, u32), d: u32) {}", 4),
            ("fn changed(a: (), b: (u32, (u32, &mut Window)), c: &(u32, u32)) {}", 4),
            ("fn changed(a: &'a (u32, u32), b: [u8; 2], c: fn(one: u32, two: u32)) {}", 3),
            ("type Pair = (u32, u32);\nfn changed(a: Pair, b: Pair) {}", 4),
            ("type Id = u32;\nfn changed(a: Id, b: Id, c: Id) {}", 3),
            ("fn changed(a: u32, b: u32, c: u32, window: &mut ui::Window, cx: &Context<Self>) {}", 3),
            ("fn changed(a: u32, b: u32, c: u32, cx: &mut Context<'_>) {}", 4),
            ("fn changed(a: u32, b: u32, c: u32, cx: &mut std::task::Context<'_>) {}", 4),
            ("fn changed(a: u32, b: u32, c: u32, window: xproto::Window) {}", 4),
            ("fn changed<C: AppContext + Borrow<App>>(a: u32, b: u32, c: u32, cx: &mut C) {}", 3),
            ("fn changed<C>(a: u32, b: u32, c: u32, cx: &mut C) where C: gpui::AppContext {}", 3),
            ("fn changed<C: Clone>(a: u32, b: u32, c: u32, cx: &mut C) {}", 4),
            ("impl<C: AppContext> One<C> {\n    fn changed(a: u32, b: u32, c: u32, cx: C) {}\n}", 3),
            ("extern \"C\" fn changed(a: u32, b: u32, c: u32, d: u32) {}", 0),
            ("fn outer() {\n    let changed = |a: u32, (b, c), d| a;\n}", 4),
            ("fn outer() {\n    let changed = &move |this, a, b, window, cx| a;\n}", 3),
            ("fn outer() {\n    One { changed: |a, b, c, d: u32| a };\n}", 4),
            ("fn outer() {\n    call(|a, b, c, d| a);\n}", 0),
            ("fn outer() {\n    let changed = Some(|a, b, c, d| a);\n}", 0),
            ("fn outer() {\n    let changed = async |a, b, c, d| a;\n}", 0),
            ("trait Show {\n    fn changed(&self, a: u32, b: u32, c: u32, d: u32) {}\n}", 4),
        )
        for text, count in cases:
            with self.subTest(text):
                self.assertEqual(self.rules(f"{text}\n"), ["parameters"] if count > 3 else [])
                if count > 3:
                    self.assertIn(f" has {count} parameters, limit 3: ", self.lines("HEAD")[0])

    def test_what_is_only_for_another_system_does_not_count(self):
        """CI runs the lints on Linux."""
        function = "fn changed(a: u32, b: u32, c: u32, d: u32) {}\n"
        conditions = (
            ('#[cfg(target_os = "macos")]', []),
            ('#[cfg(all(target_os = "macos", any(test, feature = "test-support")))]', []),
            ('#[cfg(any(target_os = "macos", target_os = "windows"))]', []),
            ("#[cfg(windows)]\n#[inline]\n// Fast", []),
            ('#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]', []),
            ('#[cfg(any(target_os = "macos", test))]', ["parameters"]),
            ('#[cfg(not(target_os = "macos"))]', ["parameters"]),
            ("#[cfg(unix)]", ["parameters"]),
            ("#[cfg(test)]", ["parameters"]),
        )
        for condition, expected in conditions:
            with self.subTest(condition):
                self.assertEqual(self.rules(f"{condition}\n{function}"), expected)
                self.assertEqual(self.rules(f"{condition}\nmod inner {{\n    use super::*;\n    {function}}}\n"), expected)
        self.assertEqual(self.rules(f'struct One {{\n{fields(10)}    #[cfg(target_os = "macos")]\n    last: u32,\n}}\n'), [])
        (self.file.parent / "mac.rs").write_text(function)
        self.assertEqual(self.rules('#[cfg(target_os = "macos")]\nmod mac;\n'), [])
        self.assertEqual(self.rules("mod mac;\n"), ["parameters"])

    def test_a_change_may_not_add_a_method_to_a_type_that_has_too_many(self):
        declared = "pub struct Panel<T> {\n    a: T,\n}\n\n"
        first = f"impl<T> Panel<T> {{\n{methods(0, 15)}}}\n"
        other = self.file.parent / "other.rs"
        second = f"impl Panel<u32> {{\n{methods(15, 21)}}}\nimpl Show for Panel<u32> {{\n{methods(30, 60)}}}\n"
        other.write_text(second)
        self.start_with(declared + first)
        added = [["crates/one/src/one.rs:1", "too_many_methods"]]
        moved = "    pub fn method_17(&self) {}\n"
        cases = (
            ("another body", first, second.replace("method_17(&self) {}", "method_17(&self) { changed(); }"), []),
            ("another signature", first, second.replace("method_17(&self)", "method_17(&self, a: u32)"), []),
            ("another name", first, second.replace("method_17", "renamed"), []),
            ("another place in its block", first, second.replace(moved, "").replace("impl Panel<u32> {\n", "impl Panel<u32> {\n" + moved), []),
            ("one less", first, second.replace(moved, ""), []),
            ("a method for a trait", first, second.replace("impl Show for Panel<u32> {\n", "impl Show for Panel<u32> {\n" + methods(60, 61)), []),
            ("one more", first, second.replace(moved, moved + methods(21, 22)), added),
            ("one more without self", first, second.replace(moved, moved + "    fn create(\n        a: u32,\n    ) {}\n"), added),
            ("one more in the other file", first.replace("}\n}", "}\n" + methods(21, 22) + "}"), second, added),
            ("one more in a new block", first, second + f"impl Panel<u8> {{\n{methods(21, 22)}}}\n", added),
            ("one that moved to the other file", first.replace("}\n}", "}\n" + moved + "}"), second.replace(moved, ""), added),
        )
        for name, in_first, in_second, expected in cases:
            with self.subTest(name):
                self.file.write_text(declared + in_first)
                other.write_text(in_second)
                self.assertEqual(self.limits("HEAD"), expected)
        other.write_text(second)
        self.file.write_text(declared.replace("a: T", "b: T") + first)
        self.assertEqual(self.limits("HEAD"), [], "a type may get another field although it has too many methods")

    def test_methods_are_counted_over_all_files_of_the_crate(self):
        declared = "pub struct Panel<T> {\n    a: T,\n}\n\n"
        block = f"impl<T> Panel<T> {{\n{methods(0, 15)}}}\n"
        other = self.file.parent / "other.rs"
        other.write_text(f"impl Panel<u32> {{\n{methods(15, 20)}}}\nimpl Show for Panel<u32> {{\n{methods(30, 60)}}}\n")
        self.start_with(declared + block)
        self.assertEqual(self.limits("--types", "crates/one"), [], "twenty are allowed, and those of a trait don't count")
        other.write_text(other.read_text().replace("impl Show", f"impl Panel<u8> {{\n{methods(20, 21)}}}\nimpl Show"))
        found = [["crates/one/src/one.rs:1", "too_many_methods"]]
        self.assertEqual(self.limits("HEAD"), found)
        self.assertIn(": crates/one/src/one.rs:1: Panel", self.lines("--types", "crates/one")[0])
        (self.file.parent / "two.rs").write_text("mod two {\n    struct Panel;\n    impl Panel {\n        fn new() {}\n    }\n}\n")
        self.assertEqual(self.limits("HEAD"), found, "another type with the same name doesn't hide it")

    def test_methods_go_to_the_nearest_type_of_their_name(self):
        """Each folder of tests has a "Fixture" of its own."""
        for name, count in (("one", 11), ("two", 12)):
            (self.file.parent / name).mkdir()
            (self.file.parent / f"{name}.rs").write_text("struct Fixture;\n")
            (self.file.parent / name / "steps.rs").write_text(f"impl super::Fixture {{\n{methods(0, count)}}}\n")
        self.assertEqual(self.limits("HEAD"), [])
        (self.file.parent / "two/more.rs").write_text(f"impl super::Fixture {{\n{methods(12, 21)}}}\n")
        self.assertEqual(self.limits("HEAD"), [["crates/one/src/two.rs:1", "too_many_methods"]])

    def test_a_method_for_two_systems_counts_once(self):
        last = "    #[cfg(unix)]\n    fn last(&self) {}\n    #[cfg(not(unix))]\n    fn last(&self) {}\n"
        twice = "    #[cfg(feature = \"a\")]\n    fn last(&self) {}\n    #[cfg(not(feature = \"a\"))]\n    fn last(&self) {}\n"
        for name, text, expected in (
            ("for another system", f"struct One;\nimpl One {{\n{methods(0, 19)}{last}}}\n", []),
            ("for a feature", f"struct One;\nimpl One {{\n{methods(0, 19)}{twice}}}\n", []),
            ("for another type in <>", f"struct One<T>(T);\nimpl One<u8> {{\n{methods(0, 11)}}}\nimpl One<u16> {{\n{methods(0, 10)}}}\n", ["methods"]),
        ):
            with self.subTest(name):
                self.assertEqual(self.rules(text), expected)

    def test_a_trait_has_at_most_ten_methods(self):
        for count, expected in ((10, []), (11, [["crates/one/src/one.rs:1", "too_many_methods"]])):
            with self.subTest(count):
                required = "".join(f"    fn method_{number}(&self);\n" for number in range(count))
                self.file.write_text(f"trait Show {{\n{required}}}\n")
                self.assertEqual(self.limits("HEAD"), expected)
        self.start_with(self.file.read_text())
        text = self.file.read_text()
        self.assertEqual(self.rules(text.replace("method_3(&self);", "method_3(&self) {}")), [], "no method was added")
        self.assertEqual(self.rules(text.replace("}\n", "    fn last(&self);\n}\n")), ["methods"])


if __name__ == "__main__":
    unittest.main()
