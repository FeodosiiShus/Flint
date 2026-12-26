import re
import unittest

from script_loader import SCRIPT_DIRECTORY

WORKFLOWS = SCRIPT_DIRECTORY.parent / ".github" / "workflows"


class DylintCacheTest(unittest.TestCase):
    def test_every_selection_that_the_checks_lint_is_warmed(self):
        # A selection that isn't warmed compiles its dependencies again in every pull request.
        checks = (WORKFLOWS / "checks.yml").read_text()
        warm = (WORKFLOWS / "warm-cache.yml").read_text()
        selections = re.findall(r"cargo dylint --all -- (.+?)(?: 2>&1.*)?$", checks, re.MULTILINE)
        self.assertTrue(selections)
        for selection in selections:
            with self.subTest(selection):
                self.assertIn(f"cargo dylint --all -- {selection}\n", warm)


if __name__ == "__main__":
    unittest.main()
