import json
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

# Stands in for script/local-ci-tests: cargo-nextest on the code as it is in the folder now, with the names that it
# gives a test. The code is fixed if a file says "close();". A test that names "added_by_the_fix" compiles only
# with code that has that name.
FAKE_TESTS = """#!/usr/bin/env python3
import os, re, sys
from pathlib import Path

call = " ".join(sys.argv[1:])
with open(os.environ["FAKE_RUNS"], "a") as runs:
    runs.write(call + "\\n")
files = {path: path.read_text() for path in sorted(Path("crates").rglob("*.rs"))}
code = "".join(files.values())
if "added_by_the_fix()" in code and "fn added_by_the_fix" not in code:
    print("error[E0425]: cannot find function `added_by_the_fix` in this scope")
    for path, text in files.items():
        if "added_by_the_fix()" in text:
            print(f"  --> {path}:1:1")
    sys.exit(101)
if " --no-run" in call:
    sys.exit()
failed = []
for path, text in files.items():
    crate, folder, *below = path.with_suffix("").parts[1:]
    binary = crate if folder == "src" else f"{crate}::{below[0]}"
    outer = [] if below == [crate] or folder != "src" else below
    inner, test = [], False
    for line in text.splitlines():
        if module := re.match("mod ([a-z_]+) [{]", line):
            inner = [module[1]]
        elif line == "}":
            inner = []
        test = test or "#[test]" in line
        name = re.search("fn ([a-z_]+)", line)
        if not test or not name:
            continue
        test = False
        name = "::".join([*outer, *inner, name[1]])
        if "test(=" in call and f"test(={name})" not in call:
            continue
        if "close();" in code or "passes on main" in code:
            print(f"    PASS [   0.005s] (1/1) {binary} {name}")
        elif "hangs on main" in code:
            print(f"    TIMEOUT [  60.005s] (1/1) {binary} {name}")
        else:
            print(f"    FAIL [   0.005s] (1/1) {binary} {name}")
            print("    thread panicked at editor.rs:6:9:\\n    меню 🙂 stays open")
            failed.append(f"{binary} {name}")
# At the end cargo-nextest names what failed once more, without the output.
if failed:
    print("────────────\\n     Summary [   0.005s] 1 test run")
for name in failed:
    print(f"        FAIL [   0.005s] (1/1) {name}")
"""
MANIFEST = '[package]\nname = "editor"\n\n[lib]\npath = "src/editor.rs"\n'


class ProofTest(unittest.TestCase):
    def repository(self, main, change):
        """A repository with the files of main, and the change in its folder, not committed."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.root, self.work, self.runs = root / "repository", root / "work", root / "runs"
        self.root.mkdir()
        self.work.mkdir()
        self.write({"script/local-ci-tests": FAKE_TESTS, CRATE + "Cargo.toml": MANIFEST, **main})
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
                log.write_text("    FAIL [   0.005s] (1/1) editor::proof menu_closes\n")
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
                    at = "tests" if name == "the test stands in the file of the fix" else "editor_tests"
                    self.assertEqual(shown.split(" ", 1)[1:], [f"editor {at}::menu_closes"], facts)
                    self.assertIn("меню 🙂 stays open", facts, "the reviewer judges the failure")
                    self.assertNotIn("Summary", facts, "only what the test said")
                    said = "As on main, because they don't build with its code: crates/editor/src/probe.rs"
                    self.assertEqual(said in facts, name.startswith("other test code"), facts)

    def shown(self):
        """The tests that prove the bug, without the ids of the proofs."""
        return [line.split(" ", 1)[1] for line in self.proof("shown").splitlines()]

    def run_of(self, files, result, test="editor editor_tests::menu_closes"):
        """Records a run of the test with these files."""
        self.write(files)
        self.git("add", "--all")
        tree = self.git("write-tree").strip()
        log = self.work / "run.log"
        log.write_text(f"    {result} [   0.005s] (1/1) {test}\n    panicked at a.rs:1:1:\n    меню 🙂\n")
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
                self.assertEqual(self.shown(), ["editor editor_tests::menu_closes"], self.proof("facts"))

    def test_a_proof_counts_only_for_the_code_that_ran(self):
        source, checks = CRATE + "src/editor.rs", CRATE + "src/editor_tests.rs"
        probe, fixture = CRATE + "src/probe.rs", CRATE + "test_data/меню.txt"
        app = lambda text: f"#[cfg(test)]\nmod editor_tests;\n#[cfg(test)]\nmod probe;\nfn open() {{ {text} }}\n"
        main = {source: app(""), checks: "", probe: "fn menu_is_closed() -> bool { menu() }\n", fixture: "меню 🙂\n",
                CRATE + "src/close.rs": "fn close() {}\n"}
        test = "editor editor_tests::menu_closes"
        unnoticed = [
            ("nothing", {}),
            ("layout and comments", {source: app("  close();  // меню 🙂\n"), checks: "// меню\n" + TEST}),
            ("another test", {checks: TEST + TEST.replace("menu_closes", "another")}),
            ("documentation", {"docs/menu.md": "меню\n"}),
        ]
        stale = [
            ("another fix in the same file", {source: app("other();")}, "only with an earlier version of the fix"),
            ("a fix of another file as well", {CRATE + "src/close.rs": "fn close() { hide(); }\n"},
             "only with an earlier version of the fix"),
            ("a helper", {probe: "fn menu_is_closed() -> bool { true }\n"}, "other test code was changed"),
            ("a fixture", {fixture: "меню\n"}, "other test code was changed"),
            ("the assertion", {checks: OTHER_TEST}, "it was changed after its last run"),
        ]
        for name, then, why in [(*case, "") for case in unnoticed] + stale:
            with self.subTest(name):
                self.repository(main, {})
                self.run_of({checks: TEST}, "FAIL")
                self.run_of({source: app("close();")}, "PASS")
                self.assertEqual(self.shown(), [test])
                self.write(then)
                facts = self.proof("facts")
                self.assertEqual(self.shown(), [] if why else [test], facts)
                self.assertIn(why, facts)
                if "earlier version" in why:
                    self.run_of({}, "PASS")
                    self.assertEqual(self.shown(), [test], "only the run with the fix was missing")

        with self.subTest("a newer main"):
            self.repository(main, {})
            self.run_of({checks: TEST}, "FAIL")
            self.run_of({source: app("close();")}, "PASS")
            self.git("stash", "--quiet")
            self.write({CRATE + "src/close.rs": "fn close() { hide(); }\n"})
            self.git("commit", "--quiet", "--all", "--message", "Somebody else")
            self.since = self.git("rev-parse", "HEAD").strip()
            self.git("stash", "pop", "--quiet")
            self.assertEqual(self.shown(), [])
            self.assertIn("main has changed since", self.proof("facts"))

        with self.subTest("a record of an older version of the job"):
            self.repository(main, {})
            self.run_of({checks: TEST}, "FAIL")
            self.run_of({source: app("close();")}, "PASS")
            path = self.work / "proof.jsonl"
            kept = ("test", "case", "result", "said", "changed")
            entries = [json.loads(line) for line in path.read_text().splitlines()]
            path.write_text("".join(json.dumps({key: entry[key] for key in kept if key in entry}) + "\n" for entry in entries))
            self.assertEqual(self.shown(), [])

    def test_a_test_is_known_by_its_program_and_its_whole_path(self):
        source = CRATE + "src/editor.rs"
        main = {source: "#[cfg(test)]\nmod one;\n#[cfg(test)]\nmod two;\n" + PRODUCTION, CRATE + "src/one.rs": TEST,
                CRATE + "src/two.rs": "", CRATE + "tests/window.rs": ""}
        fixed = {source: main[source].replace(PRODUCTION, FIXED)}
        cases = [
            ("its own", "src/two.rs", "editor two::menu_closes", True),
            ("the same name in another module", "src/two.rs", "editor one::menu_closes", False),
            ("the same name in another program", "src/two.rs", "editor::window two::menu_closes", False),
            ("only the end of the path", "src/two.rs", "editor menu_closes", False),
            ("in a program of its own", "tests/window.rs", "editor::window menu_closes", True),
            ("in the library instead", "tests/window.rs", "editor menu_closes", False),
        ]
        for name, path, ran, proven in cases:
            with self.subTest(name):
                self.repository(main, {})
                self.run_of({CRATE + path: OTHER_TEST}, "FAIL", ran)
                self.run_of(fixed, "PASS", ran)
                self.assertEqual(self.shown(), [ran] if proven else [], self.proof("facts"))

    def test_only_the_side_that_is_missing_runs_again(self):
        source, checks, probe = CRATE + "src/editor.rs", CRATE + "src/editor_tests.rs", CRATE + "src/probe.rs"
        declared = "#[cfg(test)]\nmod editor_tests;\n#[cfg(test)]\nmod probe;\n"
        self.repository({source: declared + PRODUCTION, checks: "", probe: "// helpers\n"}, {source: declared + FIXED, checks: TEST})
        sides = lambda: sorted(path.name.split("-")[0] for path in (self.work / "runs").iterdir())
        self.proof("prove")
        self.assertEqual(sides(), ["change", "main"])
        first = self.proof("shown")
        self.assertEqual(self.shown(), ["editor editor_tests::menu_closes"])
        runs = self.runs.read_text()
        self.proof("prove")
        self.assertEqual(self.runs.read_text(), runs, "an unchanged task builds nothing")

        self.write({source: declared + FIXED.replace("close();", "close(); hide();")})
        self.assertEqual(self.proof("shown"), "")
        self.proof("prove")
        self.assertEqual(sides(), ["change", "change", "main"], "the code of main is as it was")
        second = self.proof("shown")
        self.assertEqual(self.shown(), ["editor editor_tests::menu_closes"])
        self.assertNotEqual(first, second, "another proof has another id")
        self.assertIn(f"(proof {second.split()[0]}): qualifies", self.proof("facts"))

        self.write({probe: "fn menu_is_closed() {}\n"})
        self.assertEqual(self.proof("shown"), "")
        self.proof("prove")
        self.assertEqual(sides(), ["change"] * 3 + ["main"] * 2, "both sides use the helper")
        self.assertEqual(self.shown(), ["editor editor_tests::menu_closes"])

    def test_the_test_that_proves_the_bug_is_named_also_when_many_others_come_before_it(self):
        source = CRATE + "src/editor.rs"
        others = [f"a_case_{letter}" for letter in "abcdefghij"]
        tests = "".join(TEST.replace("menu_closes", name) for name in [*others, "menu_closes"])
        self.repository({source: PRODUCTION}, {source: PRODUCTION + tests})
        for code, result in [(PRODUCTION, "FAIL"), (FIXED, "PASS")]:
            self.write({source: code + tests})
            self.git("add", "--all")
            log = self.work / "log"
            log.write_text("".join(f"    PASS [   0.005s] (1/1) editor {name}\n" for name in others)
                           + f"    {result} [   0.005s] (1/1) editor menu_closes\n")
            self.proof("record", str(log), self.git("write-tree").strip())
        self.assertEqual(self.shown(), ["editor menu_closes"])
        facts = self.proof("facts")
        self.assertRegex(facts, r"- editor menu_closes \(proof [0-9a-f]{8}\): qualifies")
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
