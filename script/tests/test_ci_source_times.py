import contextlib
import io
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from script_loader import load_script

ci_source_times = load_script("ci-source-times")

EMBEDDING_SOURCE = """util::fs_embed! {
    pub struct Assets,
    crate_relative = "../../assets",
    root_relative = "assets",
}
"""


class SourceTimesTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.origin = Path(directory.name) / "origin"
        self.checkouts = Path(directory.name) / "checkouts"
        self.origin.mkdir()
        self.git(self.origin, "init", "--quiet")
        self.write("crates/a/Cargo.toml", "")
        self.write("crates/a/src/lib.rs", "a")
        self.write("crates/b/Cargo.toml", "")
        self.write("crates/b/proto/one.proto", "one")
        self.write("crates/b/proto/two.proto", "two")
        self.write("crates/assets/Cargo.toml", "")
        self.write("crates/assets/src/assets.rs", EMBEDDING_SOURCE)
        self.write("assets/icons/first.svg", "first")
        self.commit()

    def git(self, directory, *arguments):
        identity = ("-c", "user.name=test", "-c", "user.email=test@localhost")
        subprocess.run(["git", *identity, *arguments], cwd=directory, check=True)

    def write(self, path, content):
        target = self.origin / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content)

    def commit(self):
        self.git(self.origin, "add", "--all")
        self.git(self.origin, "commit", "--quiet", "--message", "commit")

    def check_out(self, build=None):
        checkout = self.checkouts / str(len(list(self.checkouts.glob("*"))))
        checkout.parent.mkdir(exist_ok=True)
        self.git(self.origin, "clone", "--quiet", "--depth=1", f"file://{self.origin}", checkout)
        (checkout / "target").mkdir()
        if build is not None:
            record = (build / ci_source_times.RECORD).read_bytes()
            (checkout / ci_source_times.RECORD).write_bytes(record)
            with contextlib.redirect_stdout(io.StringIO()):
                ci_source_times.restore(checkout)
        return checkout

    def build(self, earlier=None):
        checkout = self.check_out(earlier)
        with contextlib.redirect_stdout(io.StringIO()):
            ci_source_times.remember(checkout)
        return checkout

    def times(self, checkout):
        return {
            path: (checkout / path).lstat().st_mtime_ns
            for path in ci_source_times.tracked_versions(checkout)
        }

    def newer(self, build, checkout):
        earlier = self.times(build)
        return {
            path
            for path, modified in self.times(checkout).items()
            if path not in earlier or modified > earlier[path]
        }

    def test_an_unchanged_checkout_gets_exactly_the_times_of_the_build(self):
        build = self.build()

        self.assertEqual(self.times(self.check_out(build)), self.times(build))

    def test_a_changed_file_and_its_folders_are_newer_than_the_build(self):
        build = self.build()
        self.write("crates/a/src/lib.rs", "changed")
        self.commit()

        self.assertEqual(
            self.newer(build, self.check_out(build)),
            {"crates", "crates/a", "crates/a/src", "crates/a/src/lib.rs"},
        )

    def test_a_folder_is_newer_after_a_file_was_added_or_deleted(self):
        build = self.build()
        self.write("crates/b/proto/three.proto", "three")
        self.commit()

        self.assertIn("crates/b/proto", self.newer(build, self.check_out(build)))

        build = self.build()
        (self.origin / "crates/b/proto/one.proto").unlink()
        self.commit()

        newer = self.newer(build, self.check_out(build))
        self.assertIn("crates/b/proto", newer)
        self.assertNotIn("crates/b/proto/two.proto", newer)

    def test_a_change_that_was_taken_back_counts_as_a_change_since_the_build(self):
        self.write("crates/a/src/lib.rs", "changed")
        self.commit()
        build = self.build()
        self.write("crates/a/src/lib.rs", "a")
        self.commit()

        self.assertIn("crates/a/src/lib.rs", self.newer(build, self.check_out(build)))

    def test_the_times_survive_a_build_that_continued_another_one(self):
        first = self.build()
        self.write("crates/a/src/lib.rs", "changed")
        self.commit()
        second = self.build(first)

        self.assertEqual(self.newer(first, second), self.newer(first, self.check_out(second)))
        self.assertEqual(self.times(self.check_out(second)), self.times(second))

    def test_a_new_asset_rebuilds_the_crate_that_embeds_its_folder(self):
        build = self.build()
        self.write("assets/icons/second.svg", "second")
        self.commit()

        self.assertIn("crates/assets/src/assets.rs", self.newer(build, self.check_out(build)))

    def test_a_changed_asset_only_changes_itself(self):
        build = self.build()
        self.write("assets/icons/first.svg", "changed")
        self.commit()

        self.assertEqual(
            self.newer(build, self.check_out(build)),
            {"assets", "assets/icons", "assets/icons/first.svg"},
        )

    def test_a_link_keeps_its_own_time(self):
        (self.origin / "link").symlink_to("crates/missing")
        self.commit()
        build = self.build()

        self.assertEqual(self.times(self.check_out(build)), self.times(build))

    def test_the_history_of_a_new_checkout_is_older_than_the_build(self):
        build = self.build()
        self.write("crates/a/src/lib.rs", "changed")
        self.commit()

        history = self.check_out(build) / ".git/logs/HEAD"

        self.assertLess(history.stat().st_mtime_ns, min(self.times(build).values()))

    def test_the_embedded_folders_of_this_repository_are_found(self):
        root = ci_source_times.REPOSITORY_ROOT
        folders = ci_source_times.embedded_folders(root, ci_source_times.tracked_versions(root))

        self.assertEqual(folders["crates/assets/src/assets.rs"], "assets")
        self.assertEqual(folders["crates/settings/src/settings.rs"], "assets")
        self.assertEqual(folders["crates/grammars/src/grammars.rs"], "crates/grammars/src")
        self.assertNotIn("crates/util/src/util.rs", folders)


class SavedBuildsTest(unittest.TestCase):
    def setUp(self):
        workflows = ci_source_times.REPOSITORY_ROOT / ".github/workflows"
        self.warm = (workflows / "warm-cache.yml").read_text()
        self.readers = "".join(
            path.read_text() for path in workflows.glob("*.yml") if path.name != "warm-cache.yml"
        )
        self.saved = set(re.findall(r"cache-key: (\S+)", self.warm))

    def test_deleting_the_earlier_builds_of_one_name_leaves_the_others(self):
        for name in self.saved:
            for other in self.saved - {name}:
                with self.subTest(name=name, other=other):
                    self.assertFalse(f"build-{other}-".startswith(f"build-{name}-"))

    def test_a_build_is_read_on_the_kind_of_machine_that_saved_it(self):
        def machines(text):
            jobs = re.findall(r"\n    runs-on: (\S+)\n(.*?)(?=\n  [\w-]+:\n|\Z)", text, re.DOTALL)
            return {
                (name, machine)
                for machine, body in jobs
                for name in re.findall(r"cache-key: (\S+)", body)
                if name in self.saved
            }

        self.assertTrue(machines(self.readers))
        self.assertLessEqual(machines(self.readers), machines(self.warm))


if __name__ == "__main__":
    unittest.main()
