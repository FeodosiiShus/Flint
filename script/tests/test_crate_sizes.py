import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from script_loader import SCRIPT_DIRECTORY, load_script

check_crate_sizes = load_script("check-crate-sizes")

PACKAGES = {"small": "crates/small", "big": "crates/big", "nested": "crates/big/nested"}


def report(path, code=0, comments=0, blanks=0):
    return {"name": path, "stats": {"code": code, "comments": comments, "blanks": blanks}}


def sizes(packages, test_only=frozenset(), reports=()):
    parsed = check_crate_sizes.parse_tokei(
        json.dumps({"Rust": {"reports": reports}}).encode()
    )
    return {
        crate.name: crate
        for crate in check_crate_sizes.counts_from_reports(parsed, packages, test_only)
    }


def crate(name, directory, lines):
    return check_crate_sizes.CrateSize(name, directory, lines)


class CountsTest(unittest.TestCase):
    def counts(self, reports, test_only=frozenset()):
        return sizes(PACKAGES, test_only, reports)

    def test_counts_code_comments_and_blanks_but_not_test_targets_or_outside(self):
        counts = self.counts(
            [
                report("./crates/small/src/small.rs", code=3, comments=1, blanks=1),
                report("./crates/small/tests/integration.rs", code=100),
                report("./crates/small/benches/bench.rs", code=100),
                report("./crates/small/examples/example.rs", code=100),
                report("./crates/small/build.rs", code=2),
                report("./tooling/lints/src/lib.rs", code=50),
                report("./README.rs", code=50),
            ]
        )
        self.assertEqual(
            counts,
            {
                "small": crate("small", "crates/small", 7),
                "big": crate("big", "crates/big", 0),
                "nested": crate("nested", "crates/big/nested", 0),
            },
        )

    def test_test_only_files_are_left_out(self):
        counts = self.counts(
            [
                report("./crates/small/src/small.rs", code=5),
                report("./crates/small/src/small_tests.rs", code=500),
                report("./crates/small/src/deep.rs", code=9),
            ],
            test_only={"crates/small/src/small_tests.rs", "crates/small/src/deep.rs"},
        )
        self.assertEqual(counts["small"].lines, 5)

    def test_a_nested_crate_counts_for_itself_not_its_parent(self):
        counts = self.counts(
            [
                report("./crates/big/src/big.rs", code=4),
                report("./crates/big/nested/src/nested.rs", code=6),
            ]
        )
        self.assertEqual(
            counts,
            {
                "small": crate("small", "crates/small", 0),
                "big": crate("big", "crates/big", 4),
                "nested": crate("nested", "crates/big/nested", 6),
            },
        )


class ViolationsTest(unittest.TestCase):
    def test_a_crate_over_the_limit_may_not_grow(self):
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("big", "crates/big", 90_112)], [crate("big", "crates/big", 89_900)]
            ),
            [
                "crate big has 90,112 lines, 212 more than on main. "
                "Limit for new crates 10,000: put the new code into a crate for its topic"
            ],
        )

    def test_a_crate_over_the_limit_may_shrink_or_stay(self):
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("big", "crates/big", 89_900)], [crate("big", "crates/big", 90_112)]
            ),
            [],
        )
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("big", "crates/big", 90_112)], [crate("big", "crates/big", 90_112)]
            ),
            [],
        )

    def test_a_crate_below_the_limit_may_go_over_only_up_to_it(self):
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("small", "crates/small", 10_000)], [crate("small", "crates/small", 9_999)]
            ),
            [],
        )
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("small", "crates/small", 10_001)], [crate("small", "crates/small", 9_999)]
            ),
            [
                "crate small has 10,001 lines, 2 more than on main. "
                "Limit for new crates 10,000: put the new code into a crate for its topic"
            ],
        )

    def test_a_new_crate_over_the_limit_is_rejected(self):
        self.assertEqual(
            check_crate_sizes.violations([crate("fresh", "crates/fresh", 10_001)], []),
            [
                "crate fresh has 10,001 lines. "
                "Limit for new crates 10,000: put the new code into a crate for its topic"
            ],
        )
        self.assertEqual(
            check_crate_sizes.violations([crate("fresh", "crates/fresh", 10_000)], []), []
        )

    def test_moving_code_between_crates_needs_room_in_the_receiving_crate(self):
        base = [crate("big", "crates/big", 90_000), crate("small", "crates/small", 9_900)]
        self.assertEqual(
            check_crate_sizes.violations(
                [crate("big", "crates/big", 89_900), crate("small", "crates/small", 10_000)], base
            ),
            [],
        )
        problems = check_crate_sizes.violations(
            [crate("big", "crates/big", 89_900), crate("small", "crates/small", 10_050)], base
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("crate small has 10,050 lines, 150 more than on main", problems[0])

    def test_a_removed_crate_is_not_counted(self):
        self.assertEqual(
            check_crate_sizes.violations([], [crate("gone", "crates/gone", 99_999)]), []
        )

    def test_a_renamed_crate_is_compared_with_itself_by_directory(self):
        base = [crate("old_name", "crates/big", 90_000)]
        self.assertEqual(
            check_crate_sizes.violations([crate("new_name", "crates/big", 90_000)], base), []
        )
        problems = check_crate_sizes.violations([crate("new_name", "crates/big", 90_100)], base)
        self.assertEqual(
            problems,
            [
                "crate new_name has 90,100 lines, 100 more than on main. "
                "Limit for new crates 10,000: put the new code into a crate for its topic"
            ],
        )

    def test_a_moved_crate_is_compared_with_itself_by_name(self):
        base = [crate("big", "crates/old_place/big", 90_000)]
        self.assertEqual(
            check_crate_sizes.violations([crate("big", "crates/big", 90_000)], base), []
        )


def write(path, content):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)


def make_repository(directory):
    write(
        directory / "Cargo.toml",
        '[workspace]\nresolver = "2"\nmembers = ["crates/*"]\n',
    )
    write(
        directory / "crates/fresh/Cargo.toml",
        '[package]\nname = "fresh"\nversion = "0.1.0"\nedition = "2021"\n'
        '[lib]\npath = "src/fresh.rs"\n',
    )
    write(directory / "crates/fresh/src/fresh.rs", "pub fn fresh() {}\n")
    write(
        directory / "crates/engine/Cargo.toml",
        '[package]\nname = "engine"\nversion = "0.1.0"\nedition = "2021"\n'
        '[lib]\npath = "src/engine.rs"\n',
    )
    write(
        directory / "crates/engine/src/engine.rs",
        '#[cfg(test)]\n#[path = "engine_tests.rs"]\nmod tests;\npub fn engine() {}\n',
    )
    write(directory / "crates/engine/src/engine_tests.rs", "pub fn tested() {}\n\n\n")
    subprocess.run(["git", "init", "-q"], cwd=directory, check=True)
    subprocess.run(["git", "add", "-A"], cwd=directory, check=True)
    subprocess.run(
        ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
         "commit", "-qm", "base"],
        cwd=directory,
        check=True,
    )


class EndToEndTest(unittest.TestCase):
    def run_check(self, directory):
        return subprocess.run(
            [
                "python3",
                str(SCRIPT_DIRECTORY / "check-crate-sizes"),
                "--root",
                str(directory),
                "--base",
                "HEAD",
            ],
            capture_output=True,
            text=True,
            env={**os.environ, "TOKEI": self.tokei},
        )

    def test_the_script_finds_no_violations_in_a_small_repository(self):
        fake = Path(tempfile.mkdtemp(prefix="tokei-"))
        self.tokei = str(fake / "tokei")
        write(
            self.tokei,
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "if '--version' in sys.argv:\n"
            "    print('tokei 13.0.0')\n"
            "    sys.exit(0)\n"
            "reports = []\n"
            "for current, _, files in os.walk('.'):\n"
            "    if '.git' in current: continue\n"
            "    for name in files:\n"
            "        if name.endswith('.rs'):\n"
            "            path = os.path.join(current, name)\n"
            "            reports.append({'name': path, 'stats': {'code': 3, 'comments': 0, 'blanks': 0}})\n"
            "print(json.dumps({'Rust': {'reports': reports}}))\n",
        )
        os.chmod(self.tokei, 0o755)
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            make_repository(directory)
            result = self.run_check(directory)
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_script_uses_the_pinned_tokei_version(self):
        # The workflow step that runs it is added by the maintainer (see summary.md);
        # until then this test only pins the version the script asks for.
        self.assertEqual(check_crate_sizes.TOKEI_VERSION, "13.0.0")
        self.assertTrue((SCRIPT_DIRECTORY / "check-crate-sizes").is_file())

    def test_a_wrong_tokei_version_is_rejected_before_counting(self):
        with tempfile.TemporaryDirectory() as temporary:
            fake = Path(tempfile.mkdtemp(prefix="tokei-", dir=temporary))
            wrong = fake / "tokei"
            write(wrong, "#!/bin/sh\necho 'tokei 12.0.0'\n")
            os.chmod(wrong, 0o755)
            with self.assertRaises(SystemExit) as raised:
                check_crate_sizes.require_pinned_tokei(str(wrong), Path(temporary))
            self.assertIn("13.0.0 is required", str(raised.exception))

    def test_a_missing_base_revision_is_an_error_not_head(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            make_repository(directory)
            with self.assertRaises(SystemExit) as raised:
                check_crate_sizes.default_base(directory)
            self.assertIn("no base revision", str(raised.exception))

    def test_cargo_metadata_never_touches_the_lockfile(self):
        source = (SCRIPT_DIRECTORY / "check-crate-sizes").read_text()
        self.assertIn('"cargo", "metadata", "--no-deps", "--locked"', source)

    def test_check_static_stays_out_of_the_per_commit_path(self):
        # Counting the base tree (a `git archive` plus a full tokei scan) is too much
        # for every commit; the job "Format and dependencies" runs it (see summary.md).
        check_static = (SCRIPT_DIRECTORY / "check-static").read_text()
        self.assertNotIn("check-crate-sizes", check_static)
        self.assertTrue((SCRIPT_DIRECTORY / "check-crate-sizes").is_file())


# Counts the lines of every Rust file below the folder, as tokei reports them.
FAKE_TOKEI = """#!/usr/bin/env python3
import json, os, sys
if "--version" in sys.argv:
    sys.exit(print("tokei 13.0.0"))
reports = []
for current, _, files in os.walk("."):
    for name in files:
        if name.endswith(".rs"):
            path = os.path.join(current, name)
            with open(path, errors="replace") as file:
                reports.append({"name": path, "stats": {"code": len(file.readlines())}})
print(json.dumps({"Rust": {"reports": reports}}))
"""


class FactoryChecksTest(unittest.TestCase):
    """The writer of "Agent task" hears it with its other fast checks, before anything waits for CI."""

    def test_a_crate_that_grows_past_the_limit_is_a_finding_of_the_fast_checks(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            directory, tools = root / "repository", root / "tools"
            make_repository(directory)
            write(directory / "rustfmt.toml", "")
            write(directory / "crates/engine/src/engine.rs", "pub fn engine() {}\n" * 10_001)
            git = ["git", "-c", "user.name=t", "-c", "user.email=t@localhost"]
            subprocess.run([*git, "commit", "-qam", "big"], cwd=directory, check=True)
            write(tools / "tokei", FAKE_TOKEI)
            (tools / "tokei").chmod(0o755)

            def checks(tokei):
                return subprocess.run(
                    [str(SCRIPT_DIRECTORY / "agent-checks"), "HEAD"], cwd=directory, capture_output=True,
                    text=True, env={**os.environ, "TOKEI": str(tokei)},
                )

            self.assertNotIn("crate engine", checks(tools / "tokei").stdout)
            with open(directory / "crates/engine/src/engine.rs", "a") as file:
                file.write("// один рядок 🙂\n")
            self.assertIn("crate engine has 10,005 lines, 1 more than on main", checks(tools / "tokei").stdout)
            missing = checks(root / "no-tokei")
            self.assertNotIn("crate engine", missing.stdout)
            self.assertIn("CI checks the size of crates", missing.stderr)

    def test_the_workflow_of_the_factory_installs_the_pinned_tokei(self):
        round_workflow = (SCRIPT_DIRECTORY.parent / ".github/workflows/agent-task-round.yml").read_text()
        self.assertIn(f"tool: tokei@{check_crate_sizes.TOKEI_VERSION}", round_workflow)


class WorkflowTest(unittest.TestCase):
    def test_the_checks_run_it_with_the_pinned_tokei(self):
        checks = (SCRIPT_DIRECTORY.parent / ".github" / "workflows" / "run-checks.yml").read_text()
        self.assertIn(f"tool: tokei@{check_crate_sizes.TOKEI_VERSION}", checks)
        self.assertIn("script/check-crate-sizes --base", checks)

if __name__ == "__main__":
    unittest.main()
