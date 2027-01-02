import unittest

from test_agent_retry import evaluate
from test_agent_snapshot import load

PROVIDERS = ("OPENCODE_API_KEY", "COMMAND_CODE_KEY", "AI_GATEWAY_API_KEY")
NAMED = {name: "${{ secrets." + name + " }}" for name in PROVIDERS}


def secret_env(step):
    return {name: value for name, value in step.get("env", {}).items() if "secrets." in str(value)}


class AgentProviderTest(unittest.TestCase):
    def test_three_named_secrets_reach_every_round(self):
        workflows = {name: load(name) for name in ("agent-task.yml", "agent-task-one.yml", "agent-task-round.yml")}
        for workflow in workflows.values():
            self.assertNotIn("MODEL_KEY", str(workflow))
        self.assertEqual(workflows["agent-task.yml"]["jobs"]["task"]["secrets"], NAMED)
        for name in ("agent-task-one.yml", "agent-task-round.yml"):
            declared = workflows[name]["true"]["workflow_call"]["secrets"]
            self.assertEqual({provider: declared[provider]["required"] for provider in PROVIDERS},
                             {provider: False for provider in PROVIDERS})
        for job in workflows["agent-task-one.yml"]["jobs"].values():
            if "agent-task-round.yml" in job.get("uses", ""):
                self.assertEqual(job["secrets"], NAMED)

    def test_steps_use_named_secrets_and_only_claude_gets_the_opencode_token(self):
        steps = {step["name"]: step for step in load("agent-task-round.yml")["jobs"]["work"]["steps"]}
        live = steps["Show the work while it runs and take messages for it"]
        scan = steps["Search what is uploaded for the key of the model"]
        work = steps["Write, review and fix"]
        self.assertEqual(secret_env(live), NAMED)
        self.assertEqual(secret_env(scan), NAMED)
        self.assertEqual({name: work["env"][name] for name in PROVIDERS}, NAMED)
        self.assertEqual(set(secret_env(work)), set(PROVIDERS) | {"ANTHROPIC_AUTH_TOKEN"})
        given = {name: "of-" + name for name in PROVIDERS}
        for harness, expected in (("claude", given["OPENCODE_API_KEY"]), ("omp", "")):
            with self.subTest(harness):
                context = {"inputs": {"harness": harness}, "secrets": given}
                self.assertEqual(evaluate(work["env"]["ANTHROPIC_AUTH_TOKEN"], context), expected)
        script = live["with"]["script"]
        self.assertIn("agent-scan.mjs", script)
        self.assertIn("keys: providerKeys(process.env)", script)
        install = steps["Install the program of the sessions and the linters"]["run"]
        self.assertIn('"${RUNNER_TEMP}/factory/bin/pip" install', install)
        self.assertIn("--require-hashes", install)
        self.assertIn('"${RUNNER_TEMP}/pipeline/script/agent-requirements.txt"', install)
        self.assertEqual(work["env"]["AGENT_FACTORY_PYTHON"], "${{ runner.temp }}/factory/bin/python")


if __name__ == "__main__":
    unittest.main()
