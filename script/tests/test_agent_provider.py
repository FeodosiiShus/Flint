"""Each provider of models gets its own key and never that of another one."""

import unittest

from test_agent_retry import evaluate
from test_agent_snapshot import load


class AgentProviderTest(unittest.TestCase):
    def test_a_run_gets_only_the_key_of_the_provider_of_its_model(self):
        handed_on = load("agent-task.yml")["jobs"]["task"]["secrets"]
        both = {"OPENCODE_API_KEY": "of-opencode", "COMMAND_CODE_KEY": "of-command-code"}
        ours = "commandcode/deepseek/deepseek-v4.1-flash"
        cases = (
            ("a label event has no inputs", "", both, "of-opencode"),
            ("OpenCode Go", "muse-ember-1.1", both, "of-opencode"),
            ("Command Code", ours, both, "of-command-code"),
            ("Command Code without its key", ours, {"OPENCODE_API_KEY": "of-opencode"}, ""),
            ("OpenCode Go without its key", "muse-ember-1.1", {"COMMAND_CODE_KEY": "of-command-code"}, ""),
        )
        for name, model, secrets, expected in cases:
            with self.subTest(name):
                context = {"inputs": {"model": model}, "secrets": secrets}
                self.assertEqual({key: evaluate(value, context) for key, value in handed_on.items()}, {"MODEL_KEY": expected})

    def test_every_round_gets_that_key_to_use_and_to_search_for(self):
        for name, job in load("agent-task-one.yml")["jobs"].items():
            if "agent-task-round.yml" in job.get("uses", ""):
                with self.subTest(name):
                    self.assertEqual(job["secrets"], {"MODEL_KEY": "${{ secrets.MODEL_KEY }}"})
        steps = load("agent-task-round.yml")["jobs"]["work"]["steps"]
        keys = {step["name"]: {name for name, value in step.get("env", {}).items() if "secrets." in str(value)}
                for step in steps if "secrets." in str(step)}
        self.assertEqual(keys, {
            "Show the work while it runs and take messages for it": {"MODEL_KEY"},
            "Write, review and fix": {"ANTHROPIC_AUTH_TOKEN"},
            "Search what is uploaded for the key of the model": {"MODEL_KEY"},
        })
        for step in steps:
            for value in step.get("env", {}).values():
                if "secrets." in str(value):
                    self.assertEqual(value, "${{ secrets.MODEL_KEY }}")


if __name__ == "__main__":
    unittest.main()
