"""The workflows have to save the messages of every linter and hand all of them to the count."""

import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parent.parent.parent / ".github" / "workflows"
MESSAGES = ("clippy.json", "clippy-macos.json", "dylint.json")


class CodeRulesTableTest(unittest.TestCase):
    def test_every_linter_saves_its_messages_and_the_count_reads_them(self):
        for workflow in ("run-checks.yml", "warm-cache.yml"):
            with self.subTest(workflow):
                text = (WORKFLOWS / workflow).read_text()
                for name in MESSAGES:
                    self.assertRegex(text, rf"CODE_RULES_MESSAGES: \$\{{\{{ runner\.temp \}}\}}/{re.escape(name)}\n")
                count = text[text.index("script/check-code-rules --all --report") :]
                for name in MESSAGES:
                    self.assertIn(name, count)
                self.assertIn("--compare" if workflow == "run-checks.yml" else "--json", count)


if __name__ == "__main__":
    unittest.main()
