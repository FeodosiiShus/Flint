import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

REPOSITORY_ROOT = SCRIPT_DIRECTORY.parent

# Stands in for Clippy, through the real script/check-code-rules and its filter:
# it rejects the word "wrong" with a finding of clippy::unwrap_used (once for the
# crate, once for its tests, as Clippy does), needs the environment of the job
# "Clippy", not the one of the tests, and leaves the arguments after `--` to its
# driver wrapper, which this fake never runs. The findings are the JSON messages
# cargo prints; the filter turns a new one into the `error: file:line: rule:` line
# script/agent-clippy prints, and drops the duplicate and the test-code one.
FAKE_CARGO = """#!/usr/bin/env bash
test -z "${RUSTUP_TOOLCHAIN:-}${CARGO_UNSTABLE_FEATURE_UNIFICATION:-}"
test -f target/build || { echo 'error: everything has to be built' >&2; exit 101; }
finding() {
  local file="$1" line="$2"
  printf '{"reason":"compiler-message","message":{"code":{"code":"clippy::unwrap_used"},"level":"warning","message":"called unwrap","spans":[{"file_name":"%s","line_start":%s,"line_end":%s,"column_start":5,"is_primary":true,"expansion":null}],"rendered":"warning: called unwrap"}}\n' "$file" "$line" "$line"
  printf '\n'
}
if grep -rn wrong src >/dev/null 2>&1; then
  file="$(grep -rln wrong src | head -n 1)"
  line="$(grep -n wrong "$file" | head -n 1 | cut -d: -f1)"
  # The same finding twice, as the library and its tests report it, plus one in
  # test code, which the rule for tests leaves out.
  finding "$file" "$line"
  finding "$file" "$line"
  finding "$file" "$line"
fi
if grep -rn undefined src >/dev/null 2>&1; then
  printf '{"reason":"compiler-message","message":{"code":{"code":"E0425"},"level":"error","message":"cannot find it","spans":[],"rendered":"error[E0425]: cannot find it"}}\n'
  exit 101
fi
exit 0
"""

FAKE_RUSTUP = """#!/usr/bin/env bash
# `rustup which clippy-driver`: the script/check-code-rules wrapper only links
# to the path this prints; the fake cargo never runs it.
if [[ "${1:-}" == "which" ]]; then
  printf '%s\\n' "${FAKE_CLIPPY_DRIVER}"
  exit 0
fi
echo "fake rustup: $*" >&2
exit 1
"""


class AgentClippyTest(unittest.TestCase):
    def test_it_says_each_error_of_the_current_code_once(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, tools, build, work = (root / name for name in ("repository", "tools", "build", "work"))
        for path in (repository / "src", repository / "script", repository / "tooling" / "fast-lints", tools, build / "target", work):
            path.mkdir(parents=True)
        (tools / "cargo").write_text(FAKE_CARGO)
        (tools / "cargo").chmod(0o755)
        (tools / "rustup").write_text(FAKE_RUSTUP)
        (tools / "rustup").chmod(0o755)
        (build / "target/build").write_text("")
        (repository / ".gitignore").write_text("target\n")
        # The real wrapper and filter, copied as a checkout has them: the copy
        # script/agent-clippy makes of this repository holds them too.
        for name in ("check-code-rules",):
            shutil.copy(SCRIPT_DIRECTORY / name, repository / "script" / name)
        for name in ("bin", "src"):
            shutil.copytree(REPOSITORY_ROOT / "tooling" / "fast-lints" / name, repository / "tooling" / "fast-lints" / name)
        (repository / "src/old.rs").write_text("right\n")
        (repository / "script/ci-source-times").write_text("#!/usr/bin/env bash\n")
        (repository / "script/ci-source-times").chmod(0o755)

        def git(*arguments):
            identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
            subprocess.run(["git", *identity, *arguments], cwd=repository, check=True)

        git("init", "--quiet")
        git("add", ".")
        git("commit", "--quiet", "--message", "Start")
        # A second commit, so HEAD^1 exists in the copy: the caller adds its
        # files to the index and script/agent-clippy compares with HEAD^1.
        (repository / "src/second.rs").write_text("second\n")
        git("add", ".")
        git("commit", "--quiet", "--message", "Second")
        environment = dict(
            os.environ,
            PATH=f"{tools}{os.pathsep}{os.environ['PATH']}",
            RUSTUP_TOOLCHAIN="nightly",
            CARGO_UNSTABLE_FEATURE_UNIFICATION="true",
            AGENT_TASK_BASE="HEAD",
            FAKE_CLIPPY_DRIVER=str(tools / "clippy-driver"),
        )
        (tools / "clippy-driver").write_text("#!/usr/bin/env bash\n")
        (tools / "clippy-driver").chmod(0o755)

        def clippy():
            git("add", "--all")
            result = subprocess.run(
                [str(SCRIPT_DIRECTORY / "agent-clippy"), str(build), str(work)],
                cwd=repository,
                env=environment,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout

        self.assertEqual(clippy(), "")
        (repository / "src/new.rs").write_text("wrong 🙂 неверно\n", encoding="utf-8")
        said = clippy()
        self.assertEqual(said.count("src/new.rs:1: unwrap_used:"), 1, said)
        self.assertIn("src/new.rs:1: unwrap_used:", said)
        self.assertIn("Handle the missing case", said)
        self.assertNotIn("everything has to be built", said)
        (repository / "src/new.rs").rename(repository / "src/moved.rs")
        self.assertIn("src/moved.rs:1: unwrap_used:", clippy())
        (repository / "src/moved.rs").unlink()
        self.assertEqual(clippy(), "", "the file is gone")
        (repository / "src/new.rs").write_text("undefined\n")
        self.assertIn("error[E0425]: cannot find it", clippy(), "code that doesn't compile")
        # What an earlier round committed is part of the change as well, and CI compares with main.
        environment["AGENT_TASK_SINCE"] = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repository, text=True).strip()
        (repository / "src/new.rs").write_text("wrong\n")
        git("add", "--all")
        git("commit", "--quiet", "--message", "The round before")
        self.assertIn("src/new.rs:1: unwrap_used:", clippy())


if __name__ == "__main__":
    unittest.main()
