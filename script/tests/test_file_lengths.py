import tomllib
import unittest

from script_loader import SCRIPT_DIRECTORY

ROOT = SCRIPT_DIRECTORY.parent


class FileLengthTest(unittest.TestCase):
    def test_the_limits_are_the_agreed_ones(self):
        rules = tomllib.loads((ROOT / "loq.toml").read_text())["rules"]
        general = {rule["path"]: rule["max_lines"] for rule in rules if "*" in rule["path"]}
        self.assertEqual(
            general,
            {
                "**/*.rs": 1000,
                "**/{tests,benches}/**/*.rs": 1500,
                "**/{tests,*_tests}.rs": 1500,
            },
        )

    def test_the_checks_and_the_hook_run_the_same_version(self):
        checks = (ROOT / ".github" / "workflows" / "run-checks.yml").read_text()
        self.assertIn("pipx run loq==0.2.0 check", checks)
        # What the hook tells to install.
        hook = (ROOT / "tooling" / "fast-lints" / "src" / "tools" / "run.js").read_text()
        self.assertIn("cargo install --locked loq --version 0.2.0", hook)
        self.assertIn("pipx install lizard==1.26.2", checks)
        self.assertIn("pipx install lizard==1.26.2", hook)


if __name__ == "__main__":
    unittest.main()
