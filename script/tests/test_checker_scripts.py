"""Runs the shell checkers on a sample with a violation, and makes every way of passing without
checking fail: a missing tool, no COMPARE_WITH, and a crashed checker."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent.parent
ROOT = SCRIPT_DIRECTORY.parent

SYSTEM_TOOLS = ("bash", "env", "dirname", "awk", "sed", "grep", "chmod", "mkdir", "cat", "tr", "xargs", "git", "node")


def executable(path, content):
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def python_script(source):
    return f"#!{sys.executable}\n{source}"


def run_script(script, root, environment, *arguments):
    return subprocess.run(
        [shutil.which("bash"), str(script), *arguments],
        cwd=root,
        env=environment,
        capture_output=True,
        text=True,
        check=False,
    )


class Fixture(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="checker-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()

    def write(self, path, content, executable_path=False):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")
        if executable_path:
            file.chmod(0o755)
        return file

    def git(self, *arguments):
        identity = ("-c", "user.name=test", "-c", "user.email=test@test", "-c", "commit.gpgsign=false")
        subprocess.run(["git", *identity, *arguments], cwd=self.root, check=True, capture_output=True)

    def commit(self, message="base"):
        self.git("init", "-q")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)

    def copy(self, *paths):
        for path in paths:
            source = ROOT / path
            target = self.root / path
            target.parent.mkdir(parents=True, exist_ok=True)
            if source.is_dir():
                shutil.copytree(source, target)
            else:
                shutil.copy2(source, target)

    def tool_path(self, fakes=None, include=SYSTEM_TOOLS):
        directory = Path(tempfile.mkdtemp(prefix="checker-tools-"))
        self.addCleanup(shutil.rmtree, directory, True)
        for name in include:
            if fakes and name in fakes:
                continue
            tool = shutil.which(name)
            if tool is not None:
                os.symlink(tool, directory / name)
        for name, content in (fakes or {}).items():
            executable(directory / name, content)
        return directory


class LintOwnRulesTest(Fixture):
    def setUp(self):
        super().setUp()
        self.copy("script/lint-own-rules")
        for folder in ("bin", "src"):
            self.copy(f"tooling/fast-lints/{folder}")
        self.write("tooling/fast-lints/package.json", '{"type": "module"}')
        self.write("tooling/lints/rust-toolchain.toml", '[toolchain]\nchannel = "nightly-test"\n')
        self.write("tooling/lints/src/lib.rs", "")
        self.write("src/sample.rs", "pub fn old() {}\n")
        self.commit()
        self.rustc = python_script(
            'import sys\nif "--print" in sys.argv and "sysroot" in sys.argv:\n    print("/tmp/sysroot")\n'
            'elif "-vV" in sys.argv:\n    print("host: x86_64-unknown-linux-gnu")\n'
            'else:\n    print("", end="")\n'
        )
        self.dylint = python_script(
            'import json, os, pathlib, sys\n'
            'args = sys.argv[1:]\n'
            'if not args or args[0] != "dylint":\n'
            '    print("unexpected cargo " + " ".join(args), file=sys.stderr); sys.exit(2)\n'
            'required = ["--all", "--locked", "--keep-going", "--message-format=json", "--workspace", "--all-targets"]\n'
            'missing = [argument for argument in required if argument not in args]\n'
            'if missing:\n    print("missing " + " ".join(missing), file=sys.stderr); sys.exit(2)\n'
            'if "disguised_indexing" not in os.environ.get("DYLINT_RUSTFLAGS", ""):\n'
            '    print("missing force-warn", file=sys.stderr); sys.exit(2)\n'
            'sample = pathlib.Path("src/sample.rs")\n'
            'if not sample.exists():\n    sys.exit(0)\n'
            'lines = sample.read_text().splitlines()\n'
            'matches = [index + 1 for index, line in enumerate(lines) if "VIOLATION" in line]\n'
            'for line in matches:\n'
            '    span = {"file_name": "src/sample.rs", "line_start": line, "line_end": line, "column_start": 1, "is_primary": True}\n'
            '    rendered = f"warning: indexing\\n --> src/sample.rs:{line}:1\\n"\n'
            '    message = {"level": "warning", "code": {"code": "disguised_indexing"}, "message": "indexing", "spans": [span], "rendered": rendered}\n'
            '    print(json.dumps({"reason": "compiler-message", "message": message}))\n'
        )

    def run_rules(self, fakes, path=None, overrides=None, include=SYSTEM_TOOLS):
        bin_dir = self.tool_path(fakes, include)
        path = path or f"{bin_dir}"
        environment = {**os.environ, "PATH": path, "COMPARE_WITH": "HEAD"}
        for key, value in (overrides or {}).items():
            if value is None:
                environment.pop(key, None)
            else:
                environment[key] = value
        return run_script("script/lint-own-rules", self.root, environment)

    def test_a_violation_fails(self):
        self.write("src/sample.rs", "pub fn old() {}\n// VIOLATION\npub fn fresh(a: &[u8]) -> u8 { a[0] }\n")
        result = self.run_rules({"rustc": self.rustc, "cargo": self.dylint})
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/sample.rs:2: disguised_indexing", result.stderr)

    def test_an_unchanged_violation_passes(self):
        self.write("src/sample.rs", "pub fn old() {}\n// VIOLATION\n")
        self.commit("with violation")
        result = self.run_rules({"rustc": self.rustc, "cargo": self.dylint})
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_without_compare_with_ci_fails(self):
        result = self.run_rules(
            {"rustc": self.rustc, "cargo": self.dylint},
            overrides={"GITHUB_ACTIONS": "true", "COMPARE_WITH": None},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("COMPARE_WITH", result.stderr)

    def test_a_missing_tool_fails(self):
        result = self.run_rules(
            {"rustc": self.rustc},
            include=tuple(name for name in SYSTEM_TOOLS if name != "cargo"),
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("compiler ended", result.stderr + result.stdout)

    def test_a_crashing_checker_fails(self):
        result = self.run_rules(
            {"rustc": self.rustc, "cargo": "#!/usr/bin/env bash\necho boom >&2\nexit 3\n"}
        )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("the compiler ended with 3", result.stderr)


class ClippyScreenTest(Fixture):
    def setUp(self):
        super().setUp()
        self.copy("script/clippy")
        self.write("src/lib.rs", "fn main() {}\n")
        self.cargo = self.write(
            "fake-cargo",
            python_script(
                'import pathlib, sys\n'
                'args = sys.argv[1:]\n'
                'if not args or args[0] != "clippy":\n'
                '    print("unexpected args " + " ".join(args), file=sys.stderr); sys.exit(2)\n'
                'required = ["--release", "--all-targets", "--all-features", "--", "--deny", "warnings", "--workspace"]\n'
                'missing = [item for item in required if item not in args]\n'
                'if missing:\n    print("missing " + " ".join(missing), file=sys.stderr); sys.exit(2)\n'
                'text = pathlib.Path("src/lib.rs").read_text() if pathlib.Path("src/lib.rs").exists() else ""\n'
                'if "VIOLATION" in text:\n'
                '    print("error: violation", file=sys.stderr); sys.exit(101)\n'
                'if "CRASH" in text:\n'
                '    sys.exit(17)\n'
                'sys.exit(0)\n'
            ),
            executable_path=True,
        )
        self.commit()

    def run_clippy(self, cargo, fake_which=True, overrides=None):
        directory = self.tool_path()
        environment = {**os.environ, "CARGO": str(cargo)}
        if fake_which:
            executable(directory / "which", "#!/usr/bin/env bash\nexit 1\n")
            environment["PATH"] = str(directory)
        for key, value in (overrides or {}).items():
            if value is None:
                environment.pop(key, None)
            else:
                environment[key] = value
        return run_script("script/clippy", self.root, environment)

    def test_a_violation_fails(self):
        self.write("src/lib.rs", "fn main() {}\nVIOLATION\n")
        result = self.run_clippy(self.cargo, fake_which=False, overrides={"PATH": os.environ.get("PATH", "")})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("violation", result.stderr)

    def test_a_missing_dylint_fails_in_ci(self):
        result = self.run_clippy(self.cargo, overrides={"GITHUB_ACTIONS": "true"})
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("required in CI", result.stderr)

    def test_a_crashing_checker_fails(self):
        self.write("src/lib.rs", "fn main() {}\nCRASH\n")
        result = self.run_clippy(self.cargo, fake_which=False, overrides={"GITHUB_ACTIONS": "true", "PATH": os.environ.get("PATH", "")})
        self.assertEqual(result.returncode, 17, result.stderr)

    def test_a_missing_tool_fails(self):
        directory = self.tool_path({})
        result = self.run_clippy(
            directory / "no-such-cargo",
            fake_which=False,
            overrides={"GITHUB_ACTIONS": "true", "PATH": str(directory)},
        )
        self.assertNotEqual(result.returncode, 0)


class ClippyForMacosTest(Fixture):
    def setUp(self):
        super().setUp()
        self.copy("script/clippy-for-macos", "script/check-code-rules")
        for folder in ("bin", "src"):
            self.copy(f"tooling/fast-lints/{folder}")
        self.write("tooling/fast-lints/package.json", '{"type": "module"}')
        self.write("src/lib.rs", "pub fn old() {}\n")
        self.commit()
        self.cargo_home = Path(tempfile.mkdtemp(prefix="checker-cargo-home-"))
        self.addCleanup(shutil.rmtree, self.cargo_home, True)
        build_script = self.cargo_home / "registry/src/test/ffmpeg-sys-next-1/build.rs"
        build_script.parent.mkdir(parents=True, exist_ok=True)
        build_script.write_text('match os { "ios" | "tvos" => "darwin", _ => "other" }\n', encoding="utf-8")
        self.runner_temp = Path(tempfile.mkdtemp(prefix="checker-runner-"))
        self.addCleanup(shutil.rmtree, self.runner_temp, True)
        self.fakes = {
            "uname": "#!/usr/bin/env bash\necho Linux\n",
            "rustup": "#!/usr/bin/env bash\nexit 0\n",
            "rustc": python_script(
                'import sys\nif "--print" in sys.argv and "sysroot" in sys.argv:\n    print("/tmp/sysroot")\n'
                'elif "-vV" in sys.argv:\n    print("host: x86_64-unknown-linux-gnu")\n'
            ),
            "python3": python_script(
                'import os, pathlib, sys\nargs = sys.argv[1:]\n'
                'if len(args) >= 3 and args[0] == "-m" and args[1] == "venv":\n'
                '    folder = pathlib.Path(args[2]) / "bin"\n'
                '    folder.mkdir(parents=True, exist_ok=True)\n'
                '    python = folder / "python"\n'
                '    python.write_text("#!/usr/bin/env bash\\nexit 0\\n")\n'
                '    os.chmod(python, 0o755)\n'
            ),
            "cargo": python_script(
                'import sys\nargs = sys.argv[1:]\n'
                'if args[:1] == ["fetch"] and "--locked" in args and "aarch64-apple-darwin" in args:\n    sys.exit(0)\n'
                'print("unexpected cargo " + " ".join(args), file=sys.stderr); sys.exit(2)\n'
            ),
            "cargo-zigbuild": python_script(
                'import json, pathlib, sys\nargs = sys.argv[1:]\n'
                'required = ["clippy", "--target", "aarch64-apple-darwin", "--locked", "--workspace", "--all-targets", "--message-format=json", "--", "--deny", "warnings", "--force-warn=clippy::unwrap_used"]\n'
                'missing = [item for item in required if item not in args]\n'
                'if missing:\n    print("missing " + " ".join(missing), file=sys.stderr); sys.exit(2)\n'
                'sample = pathlib.Path("src/lib.rs")\n'
                'if not sample.exists():\n    sys.exit(0)\n'
                'lines = sample.read_text().splitlines()\n'
                'for line_number, line in enumerate(lines, 1):\n'
                '    if "unwrap" in line:\n'
                '        span = {"file_name": "src/lib.rs", "line_start": line_number, "line_end": line_number, "column_start": 1, "is_primary": True}\n'
                '        rendered = f"warning: called unwrap\\n --> src/lib.rs:{line_number}:1\\n"\n'
                '        message = {"level": "warning", "code": {"code": "clippy::unwrap_used"}, "message": "called unwrap", "spans": [span], "rendered": rendered}\n'
                '        print(json.dumps({"reason": "compiler-message", "message": message}))\n'
                'sys.exit(0)\n'
            ),
        }
        self.include = SYSTEM_TOOLS

    def run_macos(self, fakes=None, overrides=None):
        bin_dir = self.tool_path(fakes if fakes is not None else self.fakes, self.include)
        environment = {
            **os.environ,
            "PATH": str(bin_dir),
            "HOME": str(bin_dir),
            "CARGO_HOME": str(self.cargo_home),
            "RUNNER_TEMP": str(self.runner_temp),
            "COMPARE_WITH": "HEAD",
            "GITHUB_ACTIONS": "true",
        }
        for key, value in (overrides or {}).items():
            if value is None:
                environment.pop(key, None)
            else:
                environment[key] = value
        return run_script("script/clippy-for-macos", self.root, environment)

    def test_a_violation_fails(self):
        self.write("src/lib.rs", "pub fn old() {}\npub fn fresh(a: Option<u8>) -> u8 { a.unwrap() }\n")
        result = self.run_macos()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("src/lib.rs:2: unwrap_used", result.stderr)

    def test_without_compare_with_ci_fails(self):
        result = self.run_macos(overrides={"COMPARE_WITH": None})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("COMPARE_WITH", result.stderr)

    def test_a_missing_tool_fails(self):
        without = dict(self.fakes)
        del without["cargo-zigbuild"]
        result = self.run_macos(fakes=without)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("the compiler ended with 127", result.stderr)

    def test_a_crashing_checker_fails(self):
        crashing = dict(self.fakes)
        crashing["cargo-zigbuild"] = "#!/usr/bin/env bash\necho boom >&2\nexit 3\n"
        result = self.run_macos(fakes=crashing)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("the compiler ended with 3", result.stderr)


if __name__ == "__main__":
    unittest.main()
