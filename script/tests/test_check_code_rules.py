"""Runs script/check-code-rules with the real Clippy on a small crate: one run both denies warnings
and reports the code rules."""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent

MANIFEST = """[package]
name = "small"
version = "0.1.0"
edition = "2021"

[lints.clippy]
unwrap_used = "deny"
"""

OLD = """#[expect(clippy::unwrap_used)]
pub fn old(a: Option<u8>) -> u8 {
    a.unwrap()
}
"""

HIDDEN = """
#[expect(clippy::unwrap_used)]
pub fn fresh(b: Option<u8>) -> u8 {
    b.unwrap()
}
"""


def complexity_sample(if_count, name):
    branches = "\n".join(
        f"    if value == {index} {{\n        total += {index};\n    }}"
        for index in range(1, if_count + 1)
    )
    return f"pub fn {name}(value: u8) -> u8 {{\n    let mut total = 0;\n{branches}\n    total\n}}\n"


class OneRunTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="code-rules-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        (self.root / "script").mkdir()
        shutil.copy2(ROOT / "script" / "check-code-rules", self.root / "script")
        shutil.copy2(ROOT / "clippy.toml", self.root / "clippy.toml")
        for folder in ("bin", "src"):
            path = Path("tooling/fast-lints") / folder
            shutil.copytree(ROOT / path, self.root / path)
        self.write("tooling/fast-lints/package.json", '{"type": "module"}')
        self.write("Cargo.toml", MANIFEST)
        self.write("src/lib.rs", OLD)
        self.write(".gitignore", "target\n")
        self.run_in_root("cargo", "generate-lockfile", "--offline")
        self.run_in_root("git", "init", "--quiet")
        self.run_in_root("git", "add", "-A")
        identity = ("-c", "user.name=test", "-c", "user.email=test@test", "-c", "commit.gpgsign=false")
        self.run_in_root("git", *identity, "commit", "--quiet", "-m", "old")

    def write(self, path, content):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")

    def run_in_root(self, *command):
        subprocess.run(command, cwd=self.root, check=True, capture_output=True)

    def check(self, command=("cargo", "clippy"), overrides=None):
        environment = {**os.environ, "COMPARE_WITH": "HEAD", "CARGO_TARGET_DIR": str(self.root / "target")}
        for key, value in (overrides or {}).items():
            if value is None:
                environment.pop(key, None)
            else:
                environment[key] = value
        return subprocess.run(
            [shutil.which("bash") or "/bin/bash", "script/check-code-rules", *command],
            cwd=self.root,
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )

    def tools(self, *names):
        directory = tempfile.mkdtemp(prefix="code-rules-tools-")
        self.addCleanup(shutil.rmtree, directory, True)
        for name in names:
            shutil.copy2(shutil.which(name), Path(directory) / name)
        return directory

    def test_an_old_expect_is_fulfilled_by_a_forced_warning(self):
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_what_fails_the_one_run(self):
        for name, path, content, words in (
            ("hidden by an expect", "src/lib.rs", OLD + HIDDEN, "unwrap_used"),
            ("in a helper of an integration test", "tests/it.rs", HIDDEN + "#[test]\nfn t() {}\n", "unwrap_used"),
            ("another warning", "src/lib.rs", OLD + "pub fn f() {\n    let unused = 1;\n}\n", "unused"),
            ("code that doesn't compile", "src/lib.rs", OLD + "fn\n", "error"),
        ):
            with self.subTest(name):
                self.write(path, content)
                result = self.check()
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(words, result.stderr)
                self.write("src/lib.rs", OLD)
                shutil.rmtree(self.root / "tests", ignore_errors=True)

    def commit(self):
        self.run_in_root("git", "add", "-A")
        identity = ("-c", "user.name=test", "-c", "user.email=test@test", "-c", "commit.gpgsign=false")
        self.run_in_root("git", *identity, "commit", "--quiet", "-m", "next")

    def test_a_forbidden_rule_fails_on_a_line_nobody_changed(self):
        forbid = "#![forbid(\n    clippy::mod_module_files,\n    clippy::unwrap_used\n)]\n"
        self.write("src/lib.rs", forbid + "pub fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n")
        self.commit()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("unwrap_used", result.stderr)

    def test_a_removed_expect_fails_for_the_old_unwrap(self):
        self.write("src/lib.rs", OLD.replace("#[expect(clippy::unwrap_used)]\n", ""))
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("unwrap_used", result.stderr)

    def test_cognitive_complexity_above_the_limit_fails_and_at_the_limit_passes(self):
        self.write("src/lib.rs", complexity_sample(7, "at_limit"))
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.write("src/lib.rs", complexity_sample(8, "over_limit"))
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(
            "src/lib.rs:1: cognitive_complexity: the function has a cognitive complexity of (9/8)",
            result.stderr,
        )

    def test_cognitive_complexity_fails_under_expect(self):
        source = "#[expect(clippy::cognitive_complexity)]\n" + complexity_sample(8, "over_limit")
        self.write("src/lib.rs", source)
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/lib.rs:2: cognitive_complexity:", result.stderr)

    def test_cognitive_complexity_fails_when_only_the_body_changed(self):
        self.write("src/lib.rs", complexity_sample(1, "grow"))
        self.commit()
        self.write("src/lib.rs", complexity_sample(8, "grow"))
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/lib.rs:1: cognitive_complexity:", result.stderr)

    def test_a_cognitive_complexity_limit_attribute_fails(self):
        source = '#[clippy::cognitive_complexity = "100"]\n' + complexity_sample(8, "over_limit")
        self.write("src/lib.rs", source)
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/lib.rs:1: new_exemption:", result.stderr)
        self.assertIn("cognitive_complexity", result.stderr)
        self.commit()
        success = self.check()
        self.assertEqual(success.returncode, 0, success.stderr)

    def test_raising_an_existing_cognitive_complexity_limit_attribute_fails(self):
        self.write(
            "src/lib.rs",
            '#[clippy::cognitive_complexity = "8"]\n' + complexity_sample(8, "over_limit"),
        )
        self.commit()
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.write(
            "src/lib.rs",
            '#[clippy::cognitive_complexity = "100"]\n' + complexity_sample(8, "over_limit"),
        )
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/lib.rs:1: new_exemption:", result.stderr)

    def test_without_compare_with_ci_fails(self):
        result = self.check(overrides={"GITHUB_ACTIONS": "true", "COMPARE_WITH": None})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("COMPARE_WITH", result.stderr)

    def test_a_missing_tool_fails(self):
        # Only the filter and `dirname` are present: the compiler is missing.
        bin_dir = self.tools("node", "dirname")
        result = self.check(overrides={"PATH": bin_dir})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("compiler ended", result.stderr + result.stdout)

    def test_a_crashing_compiler_fails(self):
        fake = self.root / "broken-compiler"
        fake.write_text("#!/usr/bin/env bash\necho boom >&2\nexit 3\n", encoding="utf-8")
        fake.chmod(0o755)
        result = self.check(command=(str(fake), "clippy"))
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("the compiler ended with 3", result.stderr)

    def test_a_crashing_filter_fails(self):
        self.write("tooling/fast-lints/bin/new-violations.js", 'throw new Error("filter crashed");\n')
        result = self.check(command=("true",))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("filter crashed", result.stderr)


if __name__ == "__main__":
    unittest.main()
