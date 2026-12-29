"""Keeps the lists of script/ci-plan complete: a file that a crate reads from outside its own
folder has to retest that crate."""

import re
import unittest
from pathlib import Path, PurePosixPath

from script_loader import load_script

ci_plan = load_script("ci-plan")

STRING = r'"((?:[^"\\\n]|\\.)*)"'
MANIFEST_DIRECTORY = r'(?:env!|env::var)\(\s*"CARGO_MANIFEST_DIR"\s*\)'
# A file that is included, from the folder of the source or from the one of the crate.
INCLUDE = re.compile(rf"\binclude(?:_str|_bytes)?!\s*\(\s*{STRING}")
# A path that starts at the folder of the crate, up to the end of the statement.
FROM_MANIFEST = re.compile(rf"{MANIFEST_DIRECTORY}(?P<rest>[^;]*)")
EMBEDDED = re.compile(rf"\b(?:crate_relative|folder)\s*=\s*{STRING}")
# The argument of a macro such as `bindgen!`, from the folder of the crate.
MACRO_PATH = re.compile(r'\bpath:\s*"(\.\./(?:[^"\\\n]|\\.)*)"')
COMMENT_LINE = re.compile(r"^[ \t]*//.*$", re.MULTILINE)
# Build scripts run in the folder of their crate.
BUILD_SCRIPT_PATH = re.compile(r'"(\.\./(?:[^"\\\n]|\\.)*)"')
PATH_STEP = re.compile(rf"\.(?P<parent>parent)\(\)|(?:\.join\(\s*|,\s*)(?:{STRING}|(?P<other>\w))")

# Where a path goes on with a name that is only known when the program runs: the folders below it
# that are really read. Everything else counts as read as a whole.
NARROWED = {
    # Names of icons and of the pictures of the default icon theme.
    ("icons", "assets"): ("assets/icons",),
    ("theme", "assets"): ("assets/icons", "assets/images"),
    # The design pictures of the crates whose surfaces it draws.
    ("zed", "crates"): (
        "crates/agents_window/design",
        "crates/markdown_preview/design",
        "crates/ui/design",
        "crates/workspace/design",
    ),
    # cbindgen reads the sources that define the types of the shaders.
    ("gpui_apple", "crates/gpui"): tuple(
        f"crates/gpui/src/{name}.rs"
        for name in ("color", "geometry", "platform", "scene", "window")
    ),
    # A tool that writes and reads its own results there.
    ("perf", "."): (),
    # Scans every source, which ci-plan handles by itself.
    ("ui", "."): (),
}
# The build output, which isn't part of the repository.
OUTPUT_PREFIX = "target"


def normalized(base: str, *parts: str) -> str:
    resolved: list[str] = []
    for part in (base, *parts):
        for name in PurePosixPath(part.lstrip("/")).parts:
            if name == "..":
                if resolved:
                    resolved.pop()
            elif name != ".":
                resolved.append(name)
    return "/".join(resolved) or "."


def paths_in(text: str, source: str, crate: str) -> set[str]:
    """The repository paths that the source names, as far as they are literals."""
    text = COMMENT_LINE.sub("", text)
    found = {normalized(crate, path[1]) for path in MACRO_PATH.finditer(text)}
    for include in INCLUDE.finditer(text):
        found.add(normalized(PurePosixPath(source).parent.as_posix(), include[1]))
    for start in FROM_MANIFEST.finditer(text):
        parts: list[str] = []
        for step in PATH_STEP.finditer(start["rest"]):
            if step["other"]:
                break
            parts.append(".." if step["parent"] else step[2])
        if parts:
            found.add(normalized(crate, *parts))
    for embedded in EMBEDDED.finditer(text):
        found.add(normalized(crate, embedded[1]))
    if PurePosixPath(source).name == "build.rs":
        found.update(normalized(crate, path[1]) for path in BUILD_SCRIPT_PATH.finditer(text))
    return found


class OutsidePathTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.snapshot = ci_plan.take_snapshot(ci_plan.REPOSITORY_ROOT)
        cls.files = sorted(cls.snapshot.source_digests)

    def files_below(self, target: str) -> list[str]:
        if target in self.snapshot.source_digests:
            return [target]
        return [path for path in self.files if target == "." or path.startswith(f"{target}/")]

    def is_retested(self, reader: str, path: str, members: set[str]) -> bool:
        # What ci-plan doesn't know retests everything.
        if path in self.snapshot.global_inputs or reader in self.snapshot.packages_reading(path):
            return True
        # A file of a dependency retests the reader if the program of the dependency contains it.
        return any(
            path in self.snapshot.shipped_files[user]
            for user in self.snapshot.packages_using(path) & members
        )

    def unknown_reads(self) -> tuple[list[str], set]:
        unknown, narrowed_used = [], set()
        for source in self.files:
            reader = self.snapshot.package_containing(source)
            if reader is None or not source.endswith(".rs"):
                continue
            crate = self.snapshot.packages[reader].directory
            text = (ci_plan.REPOSITORY_ROOT / source).read_text(errors="replace")
            outside = {
                target
                for target in paths_in(text, source, crate)
                if target != crate and not target.startswith((f"{crate}/", OUTPUT_PREFIX))
            }
            if not outside:
                continue
            members = self.snapshot.reachable(reader, with_tests=True)[0]
            for target in sorted(outside):
                if (reader, target) in NARROWED:
                    narrowed_used.add((reader, target))
                for read in NARROWED.get((reader, target), (target,)):
                    missed = [
                        path
                        for path in self.files_below(read)
                        if not path.endswith(".md")
                        and not self.is_retested(reader, path, members)
                    ]
                    if missed:
                        unknown.append(f"{source} reads {read}, but {missed[0]} doesn't test {reader}")
        return unknown, narrowed_used

    def test_every_file_outside_a_crate_retests_the_crate_that_reads_it(self):
        unknown, narrowed_used = self.unknown_reads()
        self.maxDiff = None
        self.assertEqual(unknown, [], "add the path to the lists in script/ci-plan")
        self.assertEqual(set(NARROWED) - narrowed_used, set(), "no longer read")


class PathTest(unittest.TestCase):
    def found(self, text, source="crates/a/src/deep/b.rs"):
        return paths_in(text, source, "crates/a")

    def test_the_ways_to_name_a_file(self):
        for text, path in (
            ('include_str!("../../../../assets/x.json")', "assets/x.json"),
            ('include_bytes!(\n    "../data.bin"\n)', "crates/a/src/data.bin"),
            (
                'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../b/x"))',
                "crates/b/x",
            ),
            ('concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/y");', "assets/y"),
            ('Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("docs");', "docs"),
            ('PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("b");', "crates/b"),
            ('PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../b")', "crates/b"),
            ('crate_relative = "../../assets",', "assets"),
            ('bindgen!({\n    path: "../b/wit",\n})', "crates/b/wit"),
            ('Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(folder).join("d");', "crates"),
        ):
            with self.subTest(text):
                self.assertIn(path, self.found(text))

    def test_a_comment_names_nothing(self):
        self.assertEqual(self.found('/// include_str!("../../../x")'), set())

    def test_a_build_script_runs_in_the_folder_of_its_crate(self):
        self.assertIn("crates/b/wit", self.found('from("../b/wit")', "crates/a/build.rs"))


if __name__ == "__main__":
    unittest.main()
