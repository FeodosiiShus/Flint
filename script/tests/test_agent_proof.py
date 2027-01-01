import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

PROOF = SCRIPT_DIRECTORY / "agent-proof"
TEST = "#[test]\nfn menu_closes() {\n    assert!(menu_is_closed());\n}\n"
OTHER_TEST = "#[test]\nfn menu_closes() {\n    assert!(menu_is_closed());\n    assert!(focused());\n}\n"
PRODUCTION = "fn open() {}\n"
FIXED = "fn open() {close();}\n"
CRATE = "crates/editor/"

# Stands in for script/local-ci-tests: cargo-nextest on the code as it is in the folder now. The code is fixed
# if a file says "close();". A test that names "added_by_the_fix" compiles only with code that has that name.
FAKE_TESTS = """#!/usr/bin/env bash
echo "$*" >> "$FAKE_RUNS"
sources() { find crates -name '*.rs' -exec cat {} +; }
if sources | grep -q 'added_by_the_fix()' && ! sources | grep -q 'fn added_by_the_fix'; then
  echo "error[E0425]: cannot find function \\`added_by_the_fix\\` in this scope"
  grep -rl 'added_by_the_fix()' crates | sed 's/.*/  --> &:1:1/'
  exit 101
fi
if [[ "$*" == *" --no-run"* ]]; then exit; fi
for name in $(sources | awk '/#\\[test\\]/ { test = 1; next } test && match($0, /fn [a-z_]+/) { print substr($0, RSTART + 3, RLENGTH - 3); test = 0 }'); do
  if sources | grep -q 'close();' || sources | grep -q 'passes on main'; then
    echo "    PASS [   0.005s] (1/1) editor tests::$name"
  elif sources | grep -q 'hangs on main'; then
    echo "    TIMEOUT [  60.005s] (1/1) editor tests::$name"
  else
    echo "    FAIL [   0.005s] (1/1) editor tests::$name"
    echo "    thread panicked at editor.rs:6:9:"
    echo "    меню 🙂 stays open"
    failed="${failed:-} $name"
  fi
done
# At the end cargo-nextest names what failed once more, without the output.
if [ -n "${failed:-}" ]; then printf '────────────\\n     Summary [   0.005s] 1 test run\\n'; fi
for name in ${failed:-}; do echo "        FAIL [   0.005s] (1/1) editor tests::$name"; done
"""


class ProofTest(unittest.TestCase):
    def repository(self, main, change):
        """A repository with the files of main, and the change in its folder, not committed."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.root, self.work, self.runs = root / "repository", root / "work", root / "runs"
        self.root.mkdir()
        self.work.mkdir()
        self.write({"script/local-ci-tests": FAKE_TESTS, CRATE + "Cargo.toml": '[package]\nname = "editor"\n', **main})
        (self.root / "script/local-ci-tests").chmod(0o755)
        self.git("init", "--quiet")
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", "Start")
        self.since = self.git("rev-parse", "HEAD").strip()
        self.write(change)

    def write(self, files):
        for name, text in files.items():
            path = self.root / name
            if text is None:
                path.unlink()
                continue
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)

    def git(self, *arguments):
        identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
        return subprocess.run(["git", *identity, *arguments], cwd=self.root, check=True, capture_output=True,
                              text=True).stdout

    def proof(self, *arguments):
        environment = dict(os.environ, AGENT_TASK_WORK=str(self.work), AGENT_TASK_SINCE=self.since,
                           FAKE_RUNS=str(self.runs))
        result = subprocess.run([str(PROOF), *arguments], cwd=self.root, env=environment, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def snapshot(self):
        return {str(path.relative_to(self.root)): path.read_bytes()
                for path in self.root.rglob("*") if path.is_file() and ".git" not in path.parts}

    def test_which_files_are_test_code(self):
        lib = CRATE + "src/editor.rs"
        parent = CRATE + "src/menu.rs"
        below = CRATE + "src/menu/scenario_tests/unsaved.rs"
        scenarios = CRATE + "src/menu/scenario_tests.rs"
        tested = {lib: "mod menu;\n", parent: "#[cfg(test)]\nmod scenario_tests;\n", scenarios: "mod unsaved;\n"}
        cases = [
            ("below a module that only tests declare", tested, below, True),
            ("declared for tests with a path",
             {lib: '#[cfg(test)]\n#[path = "checks.rs"]\nmod checks;\n'}, CRATE + "src/checks.rs", True),
            ("declared for tests with more conditions",
             {lib: '#[cfg(all(test, feature = "test-support"))]\nmod helpers;\n'}, CRATE + "src/helpers.rs", True),
            ("declared inside a test module of its parent",
             {lib: "mod menu;\n", parent: "#[cfg(test)]\nmod tests {\n    mod sorting;\n}\n"},
             CRATE + "src/menu/tests/sorting.rs", True),
            ("declared inside a module of the app",
             {lib: "mod menu;\n", parent: "mod tests {\n    mod sorting;\n}\n"}, CRATE + "src/menu/tests/sorting.rs", False),
            ("in the tests of the crate", {lib: "mod menu;\n"}, CRATE + "tests/integration/menu.rs", True),
            ("a folder named like tests, in the app",
             {lib: "mod menu;\n", parent: "mod scenario_tests;\n", scenarios: "mod unsaved;\n"}, below, False),
            ("a file named like a test, in the app",
             {lib: "mod property_test;\n"}, CRATE + "src/property_test.rs", False),
            ("a folder named tests, in the app",
             {lib: "mod tests;\n", CRATE + "src/tests.rs": "mod runner;\n"}, CRATE + "src/tests/runner.rs", False),
            ("also built for other crates",
             {lib: '#[cfg(any(test, feature = "test-support"))]\nmod fake;\n'}, CRATE + "src/fake.rs", False),
            ("only without tests", {lib: "#[cfg(not(test))]\nmod real;\n"}, CRATE + "src/real.rs", False),
            ("declared twice, once for the app",
             {lib: "#[cfg(test)]\nmod shared;\nmod menu;\n", parent: '#[path = "shared.rs"]\nmod shared;\n'},
             CRATE + "src/shared.rs", False),
            ("declared by nobody", {lib: "mod menu;\n"}, CRATE + "src/lost_tests.rs", False),
        ]
        for name, main, path, is_test in cases:
            with self.subTest(name):
                self.repository(main, {path: PRODUCTION + TEST, CRATE + "tests/proof.rs": TEST})
                log = self.work / "log"
                log.write_text("    FAIL [   0.005s] (1/1) editor tests::menu_closes\n")
                self.git("add", "--all")
                self.proof("record", str(log), self.git("write-tree").strip())
                changed = (self.work / "proof.jsonl").read_text()
                self.assertEqual('"changed": []' in changed, is_test, changed)

    def test_the_proof_the_script_gets_itself(self):
        source = CRATE + "src/editor.rs"
        checks = CRATE + "src/editor_tests.rs"
        main = {source: "#[cfg(test)]\nmod editor_tests;\n" + PRODUCTION, checks: "// tests\n"}
        fixed = main[source].replace(PRODUCTION, FIXED)
        inline = lambda code, test: f"{code}#[cfg(test)]\nmod tests {{\n{test}}}\n"
        nested = lambda code, test: f"{code}impl Menu {{\n    #[cfg(test)]\n    fn {test}() {{}}\n}}\n"
        cases = [
            ("the test is in a file of tests", main, {source: fixed, checks: OTHER_TEST}, None),
            ("the change also moves code",
             main, {source: "#[cfg(test)]\nmod editor_tests;\nmod moved;\n", CRATE + "src/moved.rs": FIXED, checks: TEST},
             None),
            ("the test stands in the file of the fix",
             {source: PRODUCTION}, {source: inline(FIXED, TEST)}, None),
            ("it passes on main", main, {source: fixed, checks: TEST + "// passes on main\n"},
             "passed with the code of main"),
            ("it hangs on main", main, {source: fixed, checks: TEST + "// hangs on main\n"}, "ran out of time or crashed"),
            ("it uses a name that the fix adds",
             main, {source: fixed + "fn added_by_the_fix() {}\n",
                    checks: TEST.replace("menu_is_closed()", "added_by_the_fix()")},
             "don't compile with the code of main"),
            ("other test code uses a name that the fix adds",
             {**main, source: main[source] + "#[cfg(test)]\nmod probe;\n", CRATE + "src/probe.rs": "// helpers\n"},
             {source: fixed + "#[cfg(test)]\nmod probe;\nfn added_by_the_fix() {}\n", checks: TEST,
              CRATE + "src/probe.rs": "fn probe() { added_by_the_fix() }\n"},
             None),
            ("a new test in another file uses a name that the fix adds",
             main, {source: fixed + "fn added_by_the_fix() {}\n#[cfg(test)]\nmod more_tests;\n", checks: TEST,
                    CRATE + "src/more_tests.rs": TEST.replace("menu_closes", "more").replace("menu_is_closed()",
                                                                                             "added_by_the_fix()")},
             None),
            ("the test stands in a file that the change adds with its code",
             main, {source: fixed + "mod new;\n", CRATE + "src/new.rs": inline(FIXED, TEST)},
             "can't be run on the code of main"),
            ("test code inside an item changed as well",
             {source: nested(PRODUCTION, "old")}, {source: inline(nested(FIXED, "new"), TEST)},
             "can't be run on the code of main"),
        ]
        for name, before, change, missing in cases:
            with self.subTest(name):
                self.repository(before, change)
                written = self.snapshot()
                self.proof("prove")
                self.assertEqual(self.snapshot(), written, "the change is as it was")
                shown, facts = self.proof("shown").strip(), self.proof("facts")
                if missing:
                    self.assertEqual(shown, "", facts)
                    self.assertIn(missing, facts)
                else:
                    self.assertEqual(shown, "editor tests::menu_closes", facts)
                    self.assertIn("меню 🙂 stays open", facts, "the reviewer judges the failure")
                    self.assertNotIn("Summary", facts, "only what the test said")
                    said = "As on main, because they don't build with its code: crates/editor/src/probe.rs"
                    self.assertEqual(said in facts, name.startswith("other test code"), facts)

    def run_of(self, files, result):
        """Records a run of the test with these files."""
        self.write(files)
        self.git("add", "--all")
        tree = self.git("write-tree").strip()
        log = self.work / "run.log"
        log.write_text(f"    {result} [   0.005s] (1/1) editor editor_tests::menu_closes\n    panicked at a.rs:1:1:\n    меню 🙂\n")
        self.proof("record", str(log), tree)

    def test_what_stands_in_a_literal_is_part_of_the_test_and_of_the_app(self):
        source, checks = CRATE + "src/editor.rs", CRATE + "src/editor_tests.rs"
        app = lambda text: f"#[cfg(test)]\nmod editor_tests;\nfn open() -> &'static str {{\n    {text}\n}}\n"
        test = lambda text: f"#[test]\nfn menu_closes() {{\n    assert!(opens({text}));\n}}\n"
        literals = [
            ("two spaces", '"a  b"', '"a b"'),
            ("text that isn't ASCII", '"меню  🙂"', '"меню 🙂"'),
            ("a tab", '"a\tb"', '"a b"'),
            ("a byte string", 'b"a  b"', 'b"a b"'),
            ("the indentation in a raw string", 'r#"\n  "é"\n"#', 'r#"\n "é"\n"#'),
            ("a line of a raw string that looks like a comment", 'r#"a\n// 🙂 b\n"#', 'r#"a\n"#'),
            ("another text in such a line", 'r#"a\n  // б\n"#', 'r#"a\n  // в\n"#'),
            ("a line of a string that looks like a comment", '"a\n/* b */"', '"a\n"'),
            ("an address", '"https://a"', '"https://b"'),
            ("a space as a character", "'\u00a0'", "' '"),
            ("after a quote as a character", """('"', "a  b")""", """('"', "a b")"""),
            ("inside a macro", 'format!("{}  б", 1)', 'format!("{} б", 1)'),
        ]
        for name, before, after in literals:
            with self.subTest(name, where="test"):
                self.repository({source: app('"x"'), checks: ""}, {})
                self.run_of({checks: test(before)}, "FAIL")
                self.run_of({checks: test(after), source: app('"y"')}, "PASS")
                self.assertEqual(self.proof("shown"), "", "another test than the one that failed")
                self.assertIn("It failed without the fix before it was changed", self.proof("facts"))
            with self.subTest(name, where="app"):
                self.repository({source: app(before), checks: ""}, {})
                self.run_of({checks: test("1"), source: app(after)}, "FAIL")
                self.assertIn("failed only after code outside tests had changed: " + source, self.proof("facts"))

        same = [
            ("the very same", test('"a  б"'), test('"a  б"')),
            ("layout", test('"a  б"'), '#[test]\nfn menu_closes()   {\n        assert!(opens("a  б"));\n\n}\n'),
            ("a comment of its own line", test('"a  б"'), test('"a  б"').replace("    assert", "    // меню 🙂 \"\n    assert")),
            ("a comment after the code", test('"a  б"'), test('"a  б"').replace(";\n", "; // it's \"closed\"\n")),
            ("a comment of several lines", test('"a  б"'), test('"a  б"').replace("    assert", "    /* it's\n  \"a */\n    assert")),
        ]
        for name, before, after in same:
            with self.subTest(name):
                self.repository({source: app('"x  б"'), checks: ""}, {})
                self.run_of({checks: before, source: app('"x  б"').replace("    ", "  // меню\n  ")}, "FAIL")
                self.run_of({checks: after, source: app('"y"')}, "PASS")
                self.assertEqual(self.proof("shown").strip(), "editor editor_tests::menu_closes", self.proof("facts"))

    def test_the_test_that_proves_the_bug_is_named_also_when_many_others_come_before_it(self):
        source = CRATE + "src/editor.rs"
        others = [f"a_case_{letter}" for letter in "abcdefghij"]
        tests = "".join(TEST.replace("menu_closes", name) for name in [*others, "menu_closes"])
        self.repository({source: PRODUCTION}, {source: PRODUCTION + tests})
        for code, result in [(PRODUCTION, "FAIL"), (FIXED, "PASS")]:
            self.write({source: code + tests})
            self.git("add", "--all")
            log = self.work / "log"
            log.write_text("".join(f"    PASS [   0.005s] (1/1) editor tests::{name}\n" for name in others)
                           + f"    {result} [   0.005s] (1/1) editor tests::menu_closes\n")
            self.proof("record", str(log), self.git("write-tree").strip())
        self.assertEqual(self.proof("shown").strip(), "editor tests::menu_closes")
        facts = self.proof("facts")
        self.assertIn("- editor tests::menu_closes: qualifies", facts)
        self.assertIn("- 3 more tests are left out here", facts, "the reviewer knows that the list is cut")

    def test_it_runs_only_the_new_tests_and_only_while_proof_is_missing(self):
        source = CRATE + "src/editor.rs"
        self.repository({source: PRODUCTION}, {source: FIXED + TEST})
        self.proof("prove")
        runs = self.runs.read_text()
        self.assertIn("menu_closes", runs)
        self.assertIn("-p editor", runs)
        self.proof("prove")
        self.assertEqual(self.runs.read_text(), runs, "it is proven")
        # A test that stays unproven isn't run on the same code of main twice.
        self.repository({source: PRODUCTION}, {source: FIXED + TEST + "// passes on main\n"})
        self.proof("prove")
        runs = self.runs.read_text()
        self.proof("prove")
        self.assertEqual(self.runs.read_text(), runs)
        self.repository({source: PRODUCTION}, {source: FIXED})
        self.proof("prove")
        self.assertFalse(self.runs.exists(), "there is no new test")
        self.repository({source: PRODUCTION}, {source: FIXED + TEST})
        (self.work / "proof-seconds").write_text("900")
        self.proof("prove")
        self.assertFalse(self.runs.exists(), "the time for proofs is used up")


if __name__ == "__main__":
    unittest.main()
