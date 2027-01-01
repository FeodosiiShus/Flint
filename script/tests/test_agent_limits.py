import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY


def fields(count, kind="u32", start=0):
    return "".join(f"    /// One\n    field_{number}: {kind},\n" for number in range(start, start + count))


OLD = f"""pub struct Old {{
{fields(11)}}}

pub struct Fine {{
{fields(7)}{fields(3, "Option<u32>", 7)}}}

fn old(a: u32, b: u32, c: u32, d: u32) {{
    a;
}}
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

    def limits(self, *arguments):
        call = [str(SCRIPT_DIRECTORY / "agent-limits"), *arguments]
        result = subprocess.run(call, cwd=self.repository, check=True, capture_output=True, text=True)
        return [line.split(": ")[:2] for line in result.stdout.splitlines()]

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
        )
        for name, text, expected in cases:
            with self.subTest(name):
                self.file.write_text(text)
                places = [[f"crates/one/src/one.rs:{text[:text.index(item)].count(chr(10)) + 1}", rule] for item, rule in expected]
                self.assertEqual(self.limits("HEAD"), places)

    def test_a_new_file_counts_and_one_that_only_moved_does_not(self):
        (self.file.parent / "new.rs").write_text(OLD)
        self.assertEqual(len(self.limits("HEAD")), 2)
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

    def test_it_lists_the_types_of_a_crate_that_are_over_a_limit(self):
        self.assertEqual(self.limits("--types", "crates/one"), [["crates/one/src/one.rs:1", "Old"]])

    def test_methods_are_counted_over_all_files_of_the_crate(self):
        def methods(first, last):
            return "".join(f"    pub fn method_{number}(&self) {{}}\n" for number in range(first, last))

        declared = "pub struct Panel<T> {\n    a: T,\n}\n\n"
        self.file.write_text(declared + f"impl<T> Panel<T> {{\n{methods(0, 15)}}}\n")
        other = self.file.parent / "other.rs"
        other.write_text(f"impl Panel<u32> {{\n{methods(15, 20)}}}\nimpl Show for Panel<u32> {{\n{methods(30, 60)}}}\n")
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", "Twenty")
        self.assertEqual(self.limits("--types", "crates/one"), [], "twenty are allowed, and those of a trait don't count")
        other.write_text(other.read_text().replace("impl Show", f"impl Panel<u8> {{\n{methods(20, 21)}}}\nimpl Show"))
        self.git("commit", "--quiet", "--all", "--message", "One more")
        self.assertEqual(self.limits("--types", "crates/one"), [["crates/one/src/one.rs:1", "Panel"]])
        other.write_text(other.read_text().replace("method_17(&self) {}", "method_17(&self) { changed(); }"))
        self.assertEqual(self.limits("HEAD"), [], "the lint leaves a type alone that only got another body")
        self.file.write_text(self.file.read_text().replace("    a: T,", "    b: T,"))
        self.assertEqual(self.limits("HEAD"), [["crates/one/src/one.rs:1", "too_many_methods"]])
        (self.file.parent / "two.rs").write_text("mod two {\n    struct Panel;\n}\n")
        self.assertEqual(self.limits("HEAD"), [], "only the compiler knows which of the two has the methods")

    def test_a_trait_has_at_most_ten_methods(self):
        for count, expected in ((10, []), (11, [["crates/one/src/one.rs:1", "too_many_methods"]])):
            with self.subTest(count):
                methods = "".join(f"    fn method_{number}(&self);\n" for number in range(count))
                self.file.write_text(f"trait Show {{\n{methods}}}\n")
                self.assertEqual(self.limits("HEAD"), expected)


if __name__ == "__main__":
    unittest.main()
