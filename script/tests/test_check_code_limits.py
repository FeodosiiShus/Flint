import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY, load_script

code_limits = load_script("check-code-limits")

RECORD = ".config/code-limits.txt"
LARGE = "crates/panel/src/large.rs"


def lines(count):
    return "".join(f"// {number}\n" for number in range(count))


def crowded(name, branches):
    return f"fn {name}() {{\n" + "    if ready { step() }\n" * branches + "}\n"


def function(name, length):
    return f"fn {name}() {{\n" + "    step();\n" * (length - 2) + "}\n"


class FunctionLengthTest(unittest.TestCase):
    def lengths(self, text):
        return [
            (found.name, found.line, found.lines) for found in code_limits.scan(text, False).functions
        ]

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


class ComplexityTest(unittest.TestCase):
    def complexity(self, body):
        [function] = code_limits.scan(f"fn it() {{\n{body}\n}}\n", False).functions
        return function.complexity

    def test_counts_branches_loops_and_their_depth(self):
        for body, expected in (
            ("call(); let point = Point { x: 1 };", 0),
            ("if a { b() }", 1),
            ("if a { b() } else { c() }", 2),
            ("if a { b() } else if c { d() } else { e() }", 3),
            ("for a in b { if c { d() } }", 3),
            ("for a in b { while c { loop { d() } } }", 6),
            ("if a { b() } if c { d() }", 2),
            ("let value = match a { B => 1, C if d => 2, _ => { e() } };", 1),
            ("let Some(a) = b else { return };", 0),
            ("if a && b && c { d() }", 2),
            ("if a && b || c { d() }", 3),
            ("run(|| 1); run(move || 2); let f = || 3;", 0),
            ("run(|a| { if a { b() } });", 1),
        ):
            self.assertEqual(self.complexity(body), expected, body)


class BannedTest(unittest.TestCase):
    def banned(self, text, is_test_file=False):
        found = code_limits.scan(text, is_test_file).banned
        return {name: lines for name, lines in found.items() if lines}

    def test_finds_what_is_banned_outside_tests(self):
        text = """\
fn run() {
    let _ = send();
    let _: Result<()> = send();
    let first = list.first().unwrap();
    let other = list.first().unwrap_or_default();
    // .unwrap() and let _ = in a comment
    log("let _ = a.unwrap()");
}
impl Settings for Panel {
    fn from_settings(content: &Content) -> Self {
        content.width.unwrap()
    }
}
#[cfg(not(test))]
fn shipped() { a.unwrap() }
#[cfg(any(test, feature = "test-support"))]
fn helper() { a.unwrap() }
#[gpui::test]
async fn works() { let _ = a.unwrap(); }
#[cfg(test)]
use other;
fn after() { a.unwrap() }
#[cfg(test)]
mod tests {
    fn setup() { a.unwrap() }
}
"""
        self.assertEqual(self.banned(text), {"unwrap": [4, 15, 22], "discarded": [2, 3]})
        self.assertEqual(self.banned(text, is_test_file=True), {})

    def test_finds_ignored_rules(self):
        for text in (
            "#[allow(clippy::too_many_lines)]\nfn a() {}",
            '#[expect(clippy::cognitive_complexity, reason = "long")]\nfn a() {}',
            "#![allow(dead_code, clippy::all)]",
            "#![cfg_attr(test, allow(warnings))]",
        ):
            self.assertEqual(self.banned(text), {"ignored": [1]}, text)
        self.assertEqual(self.banned("#[allow(clippy::disallowed_methods)]\nfn a() {}"), {})


class CheckTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        (self.root / "script").mkdir()
        (self.root / ".config").mkdir()
        shutil.copy(SCRIPT_DIRECTORY / "check-code-limits", self.root / "script")
        self.git("init", "--quiet", "--initial-branch", "main")
        self.write(LARGE, lines(1200))
        self.write("crates/panel/src/steps.rs", function("paint", 200) + function("short", 20))
        self.write("crates/panel/src/small.rs", lines(10))
        self.write("crates/panel/src/risky.rs", "fn first() { a.unwrap() }\n")
        self.write("crates/panel/Cargo.toml", "[lints]\nworkspace = true\n")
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
            [self.root / "script/check-code-limits", *arguments],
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
        self.edit_record(f"{LARGE} lines 1200", f"{LARGE} lines 1201")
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
            ('include!("rest.inc");\n', "`include!` hides code"),
            ("#[rustfmt::skip]\nfn dense() {}\n", "`rustfmt::skip` hides code"),
            ('#[path = "rest.inc"]\nmod rest;\n', "`rest.inc` has to end in `.rs`"),
        ):
            self.write("crates/panel/src/small.rs", text)
            self.assert_fails(message)
        self.write("crates/panel/src/small.rs", '// include!("rest.rs")\n')
        self.assert_passes()

    def test_ignoring_a_rule_does_not_help(self):
        ignored = "#[allow(clippy::too_many_lines)]\n"
        self.write("crates/panel/src/new.rs", ignored + function("draw", 151))
        self.assert_fails("`draw` has 151 lines", "new.rs:1: Fix the code instead")
        self.write("crates/panel/src/new.rs", "")
        self.write("crates/panel/Cargo.toml", "[lints.clippy]\nunwrap_used = 'allow'\n")
        self.assert_fails("crates/panel/Cargo.toml: add `[lints]`")

    def test_a_function_has_to_stay_simple(self):
        self.write("crates/panel/src/new.rs", crowded("decide", 40))
        self.assert_passes()
        self.write("crates/panel/src/new.rs", crowded("decide", 41))
        self.assert_fails("`decide` has 41 points of complexity", "Return early")

    def test_banned_code_can_be_moved_but_not_added(self):
        risky = "crates/panel/src/risky.rs"
        self.write(risky, "fn first() { a.unwrap() }\nfn second() { b.unwrap() }\n")
        self.assert_fails("risky.rs:2: `.unwrap()` crashes the app")
        self.write(risky, "fn first() { let _ = a.unwrap(); }\n")
        self.assert_fails("risky.rs:1: `let _ =` hides errors")
        self.write(risky, "")
        self.write("crates/panel/src/moved.rs", "fn first() { a.unwrap() }\n")
        self.assert_passes_after_update()

    def test_modules_are_not_called_mod(self):
        self.write("crates/panel/src/dialog/mod.rs", "")
        self.assert_fails("name it `crates/panel/src/dialog.rs`")

    def test_the_record_decides_without_a_base(self):
        self.assertEqual(self.run_script().returncode, 0)
        self.write(LARGE, lines(1201))
        result = self.run_script()
        self.assertEqual(result.returncode, 1)
        self.assertIn("grew from 1200 to 1201", result.stderr)

    def hook(self, tool_name, **tool_input):
        event = {"tool_name": tool_name, "tool_input": tool_input, "cwd": str(self.root / "crates")}
        return self.run_script("--hook", event=event)

    def test_the_hook_warns_about_the_edited_file(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.write(LARGE, lines(1201))
        patch = "*** Begin Patch\n*** Update File: panel/src/large.rs\n@@\n+// 1200\n*** End Patch"
        for refused in (
            self.hook("Edit", file_path=str(self.root / LARGE)),
            self.hook("edit", path="panel/src/large.rs"),
            self.hook("edit", paths=["panel/src/small.rs", "panel/src/large.rs"]),
            self.hook("apply_patch", command=patch),
        ):
            self.assertEqual(refused.returncode, 2)
            self.assertIn("grew from 1200 to 1201", refused.stderr)
        self.write("crates/panel/src/new.rs", lines(1001))
        self.write(LARGE, lines(1100))
        for path in (LARGE, "crates/panel/src/small.rs", "missing.rs", "README.md"):
            result = self.hook("Edit", file_path=str(self.root / path))
            self.assertEqual((result.returncode, result.stderr), (0, ""), path)

    def test_the_hook_allows_a_function_that_was_moved(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.write("crates/panel/src/steps.rs", function("short", 20))
        self.write("crates/panel/src/other.rs", function("paint", 200))
        self.assertEqual(self.hook("write", path="panel/src/other.rs").returncode, 0)

    def test_the_hook_refuses_a_push(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        push = "git add -A && git -C . push -u origin branch"
        self.assertEqual(self.hook("Bash", command=push).returncode, 0)
        self.write(LARGE, lines(1201))
        self.assertEqual(self.hook("Bash", command=push).returncode, 2)
        self.assertEqual(self.hook("bash", command="git status; ls push").returncode, 0)

    @unittest.skipUnless(shutil.which("node"), "needs Node.js")
    def test_the_omp_extension_reports_and_blocks(self):
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.write(LARGE, lines(1201))
        extensions = self.root / ".omp/extensions"
        extensions.mkdir(parents=True)
        source = SCRIPT_DIRECTORY.parent / ".omp/extensions/code-limits.js"
        shutil.copy(source, extensions / "code-limits.mjs")
        (extensions / "test.mjs").write_text(
            """\
import register from "./code-limits.mjs";
const handlers = {};
register({ on: (name, handler) => (handlers[name] = handler) });
const context = { cwd: process.cwd() };
const text = { type: "text", text: "Done" };
const edit = (path) => ({ toolName: "edit", input: { path }, content: [text], isError: false });
const bash = (command) => ({ toolName: "bash", input: { command } });
console.log(JSON.stringify([
  await handlers.tool_result(edit("crates/panel/src/large.rs"), context),
  await handlers.tool_call(bash("git push"), context),
  (await handlers.tool_result(edit("crates/panel/src/small.rs"), context)) ?? null,
  (await handlers.tool_call(bash("ls"), context)) ?? null,
]));
""",
            encoding="utf-8",
        )
        output = subprocess.run(
            ["node", extensions / "test.mjs"], cwd=self.root, capture_output=True, text=True, check=True
        ).stdout
        reported, blocked, *silent = json.loads(output)
        self.assertEqual(reported["content"][0]["text"], "Done")
        self.assertIn("grew from 1200 to 1201", reported["content"][1]["text"])
        self.assertTrue(blocked["block"])
        self.assertIn("grew from 1200 to 1201", blocked["reason"])
        self.assertEqual(silent, [None, None])


class HookConfigurationTest(unittest.TestCase):
    def test_every_agent_runs_the_check(self):
        root = SCRIPT_DIRECTORY.parent
        for path, edits in ((".claude/settings.json", "Edit|Write"), (".codex/hooks.json", "apply_patch")):
            hooks = json.loads((root / path).read_text(encoding="utf-8"))["hooks"]
            for event, matcher in (("PreToolUse", "Bash"), ("PostToolUse", edits)):
                commands = [
                    hook["command"]
                    for group in hooks[event]
                    if matcher in group["matcher"]
                    for hook in group["hooks"]
                ]
                self.assertTrue(any("check-code-limits" in command for command in commands), path)


if __name__ == "__main__":
    unittest.main()
