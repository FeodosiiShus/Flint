import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import agent_factory


class ScriptedWorker:
    def __init__(self, script):
        self.script = {"budget": "open", "fail": "FAIL", "fresh_writer": ""}
        for operation, answer in script.items():
            self.script[operation] = list(answer) if isinstance(answer, list) else answer
        self.calls = []

    def __call__(self, operation, argument=""):
        self.calls.append((operation, argument))
        if operation == "finish":
            return argument
        if operation not in self.script:
            raise AssertionError(f"unexpected operation {operation!r}")
        answer = self.script[operation]
        if isinstance(answer, list):
            if len(answer) > 1:
                return answer.pop(0)
            return answer[0]
        return answer

    def operations(self):
        return [operation for operation, _ in self.calls]

    def times(self, operation, argument=None):
        return sum(
            1
            for called, given in self.calls
            if called == operation and (argument is None or given == argument)
        )

    def finished_with(self):
        return [given for called, given in self.calls if called == "finish"]


class AgentFactoryTest(unittest.TestCase):
    def test_full_write_review_pass(self):
        worker = ScriptedWorker({
            "begin": "write",
            "write": "check",
            "check": "pass",
            "proof": "PASS",
        })
        result = agent_factory.run_round(worker)
        self.assertEqual("PASS", result)
        self.assertEqual(["begin", "write", "check", "proof", "finish"], worker.operations())
        self.assertEqual(["PASS"], worker.finished_with())
        self.assertEqual(0, worker.times("fix"))
        self.assertEqual(0, worker.times("fail"))

    def test_resume_direct_fix_without_write(self):
        worker = ScriptedWorker({
            "begin": "fix",
            "fix": "check",
            "check": "pass",
            "proof": "PASS",
        })
        result = agent_factory.run_round(worker, go_on=True)
        self.assertEqual("PASS", result)
        self.assertEqual(0, worker.times("write"))
        self.assertEqual(1, worker.times("fix", "normal"))
        self.assertLess(worker.operations().index("fix"), worker.operations().index("check"))
        self.assertEqual(["PASS"], worker.finished_with())

    def test_linter_exemption_is_bounded(self):
        worker = ScriptedWorker({
            "begin": "write",
            "write": "check",
            "check": "lint",
            "fix": "check",
        })
        result = agent_factory.run_round(worker, most_fixes=1)
        self.assertEqual("FAIL", result)
        self.assertEqual(["FAIL"], worker.finished_with())
        self.assertEqual(4, worker.times("fix"))
        self.assertEqual(0, worker.times("proof"))

    def test_missing_proof_is_requested_once_and_cannot_pass(self):
        worker = ScriptedWorker({
            "begin": "write",
            "write": "check",
            "check": "pass",
            "proof": ["fix", "UNPROVEN"],
            "fix": "check",
        })
        result = agent_factory.run_round(worker)
        self.assertEqual("UNPROVEN", result)
        self.assertEqual(["UNPROVEN"], worker.finished_with())
        self.assertEqual(1, worker.times("fix", "proof"))
        self.assertEqual(1, worker.times("fix"))
        self.assertEqual(2, worker.times("check"))
        self.assertEqual(2, worker.times("proof"))

    def test_unchanged_fix_is_not_reviewed(self):
        worker = ScriptedWorker({
            "begin": "write",
            "write": "check",
            "check": "findings",
            "fix": "unchanged",
        })
        result = agent_factory.run_round(worker, most_fixes=2)
        self.assertEqual("FAIL", result)
        self.assertEqual(["FAIL"], worker.finished_with())
        self.assertEqual(2, worker.times("fix", "normal"))
        self.assertEqual(1, worker.times("check"))
        operations = worker.operations()
        self.assertNotIn("check", operations[operations.index("fix") + 1:])
        self.assertEqual(0, worker.times("proof"))

    def test_invalid_protocol_fails_closed(self):
        worker = ScriptedWorker({
            "begin": "surprise",
            "write": "check",
            "check": "pass",
            "proof": "PASS",
        })
        result = agent_factory.run_round(worker)
        self.assertEqual("FAIL", result)
        self.assertEqual(["FAIL"], worker.finished_with())
        self.assertEqual(0, worker.times("write"))
        self.assertEqual(0, worker.times("check"))
        self.assertEqual(0, worker.times("proof"))
        self.assertEqual(1, worker.times("fail"))


if __name__ == "__main__":
    unittest.main()
