import json
import subprocess
import unittest

from script_loader import SCRIPT_DIRECTORY, load_script

hook = load_script("reject-foreground-wait")


class ForegroundWaitTest(unittest.TestCase):
    def test_refuses_commands_that_only_wait(self):
        for command in (
            "sleep 240; tail -5 build.log",
            "make && sleep 2m",
            "sleep 30; date; sleep 30",
            "timeout 595 bash -c 'until grep -q exit build.log; do sleep 5; done'",
            "for i in $(seq 38); do grep -q exit build.log && break\n sleep 15; done",
            "timeout 580 tail --pid=$pid -f /dev/null",
        ):
            self.assertTrue(hook.only_waits(command), command)

    def test_allows_short_pauses_and_ordinary_commands(self):
        for command in (
            "git push && sleep 5 && script/ci-watch status",
            "sleep 20; curl localhost:8080",
            "for i in 1 2 3; do curl -s localhost && break; sleep 1; done",
            "for file in *.rs; do rustfmt $file; done; sleep 10",
            "grep -rn 'sleep' script",
            "cat > wait.sh <<'E'\nuntil test -f done; do sleep 30; done\nE\ncat wait.sh",
            "tail -n 20 build.log",
        ):
            self.assertFalse(hook.only_waits(command), command)

    def run_hook(self, **tool_input):
        return subprocess.run(
            [SCRIPT_DIRECTORY / "reject-foreground-wait"],
            input=json.dumps({"tool_name": "Bash", "tool_input": tool_input}),
            capture_output=True,
            text=True,
            check=False,
        )

    def test_the_agent_sees_the_reason_and_may_wait_in_the_background(self):
        refused = self.run_hook(command="sleep 240")
        self.assertEqual(refused.returncode, 2)
        self.assertIn("run_in_background", refused.stderr)
        self.assertEqual(self.run_hook(command="sleep 240", run_in_background=True).returncode, 0)


if __name__ == "__main__":
    unittest.main()
