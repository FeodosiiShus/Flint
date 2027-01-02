"""Replays recorded answers of reviewers through the real script/agent-task and compares what it decides.

This says how the reading of an answer and the rules behind it decide, not how good a model judges.

    python3 script/tests/test_agent_replay.py <another agent-task>

prints where that script decides differently on the same cases, for a change of the rules before it is made.
The other script needs its helpers beside it, such as in a copy of script/ of another commit.
"""

import sys
import unittest
from dataclasses import dataclass, field
from pathlib import Path

import test_agent_task as task_tests
from test_agent_task import GREEN, RED, SHOWN, STEPS, ASSERTION, bug

FINDING = "the finding of task"
FEATURE = STEPS + f"code 'close();' '{ASSERTION}'\n" + 'rm "$AGENT_TASK_WORK/cause.md"\n'
BUG_WITHOUT_A_RUN = STEPS + f"code 'close();' '{ASSERTION}'\n"


def answers(part, text):
    """The reviewer of one part answers this, each time it is asked."""
    return f'if [ "$part" = {part} ]; then printf \'%b\' "{text}" > "$AGENT_TASK_WORK/review-$part.md"; fi'


@dataclass(frozen=True)
class Case:
    name: str
    # PASS, FAIL, UNPROVEN, or NONE if the run ends without a verdict.
    expected: str
    # "protocol": the answer can't be used. "judgement": it can, and what it says decides.
    kind: str
    reason: str
    run: dict = field(default_factory=dict)


CASES = (
    Case("feature", "PASS", "judgement", "new behaviour needs no proof", {"FAKE_WRITES": FEATURE}),
    Case("reproduced-bug", "PASS", "judgement", "its test failed without the fix and passes with it",
         {"FAKE_WRITES": STEPS + bug(RED), "FAKE_PROOF": SHOWN}),
    Case("use-review-without-a-proof-line", "PASS", "protocol", "the reviewer of the use judges no proof",
         {"FAKE_WRITES": STEPS + bug(RED), "FAKE_PROOF": SHOWN, "FAKE_REVIEWS": answers("use", "PASS\\n")}),
    Case("pass-with-a-finding", "NONE", "protocol", "a finding contradicts the verdict",
         {"FAKE_WRITES": FEATURE, "FAKE_REVIEWS": answers("task", "PASS\\n- editor.rs:1 loses text 🙂\\nProof: no bug\\n")}),
    Case("not-pass", "NONE", "protocol", "no exact verdict",
         {"FAKE_WRITES": FEATURE, "FAKE_REVIEWS": answers("task", "NOT PASS\\nProof: no bug\\n")}),
    Case("a-finding", "FAIL", "judgement", "the reviewer found a mistake",
         {"FAKE_WRITES": FEATURE, "review": "FAIL", "MOST_FIXES": "0"}),
    Case("missing-evidence", "UNPROVEN", "judgement", "the writer names a cause, and no test ran",
         {"FAKE_WRITES": BUG_WITHOUT_A_RUN, "LAST_FIX": "0"}),
    Case("green-without-the-fix", "UNPROVEN", "judgement", "the test never failed",
         {"FAKE_WRITES": STEPS + bug(GREEN), "FAKE_PROOF": SHOWN, "LAST_FIX": "0"}),
    Case("same-name-in-another-crate", "UNPROVEN", "judgement", "the test that failed is another one",
         {"FAKE_WRITES": STEPS + bug(RED.replace("editor tests", "git_ui tests")), "FAKE_PROOF": SHOWN, "LAST_FIX": "0"}),
    Case("wrong-reason", "UNPROVEN", "judgement", "the reviewer says that the setup broke",
         {"FAKE_WRITES": STEPS + bug(RED), "FAKE_PROOF": "missing - the setup broke", "LAST_FIX": "0"}),
    Case("branch-nobody-reviewed", "FAIL", "judgement", "a resumed branch is reviewed whole after its fix",
         {"GO_ON": "true", "review": "FAIL", "MOST_FIXES": "1", "branch": {"crates/editor/editor.rs": "fn open() {} // 🙂\n"},
          "logs": {"Clippy": "error[E0425]: cannot find `a`\n"}}),
)


def decide(case, script=None):
    """What script/agent-task decides for the case."""
    test = task_tests.AgentTaskTest("run_task")
    before = task_tests.SCRIPT
    task_tests.SCRIPT = script or before
    try:
        test.run_task(**case.run)
        return test.left.get("verdict", "NONE\n").strip()
    finally:
        task_tests.SCRIPT = before
        test.doCleanups()


def differences(cases, decided):
    """The false acceptances, the false refusals and the other differences, each with the names of the cases."""
    found = {"false acceptances": [], "false refusals": [], "other": []}
    for case in cases:
        got = decided[case.name]
        if got == case.expected:
            continue
        kind = "false acceptances" if got == "PASS" else "false refusals" if case.expected == "PASS" else "other"
        found[kind].append(f"{case.name} ({case.kind}): {got} instead of {case.expected}, {case.reason}")
    return {kind: names for kind, names in found.items() if names}


class ReplayTest(unittest.TestCase):
    def test_every_recorded_answer_is_decided_as_expected(self):
        decided = {case.name: decide(case) for case in CASES}
        self.assertEqual(differences(CASES, decided), {})

    def test_a_wrong_expectation_is_reported_by_name(self):
        cases = (Case("a", "UNPROVEN", "judgement", "r"), Case("b", "PASS", "protocol", "r"), Case("c", "FAIL", "judgement", "r"))
        found = differences(cases, {"a": "PASS", "b": "NONE", "c": "UNPROVEN"})
        self.assertEqual(
            {kind: [line.split()[0] for line in lines] for kind, lines in found.items()},
            {"false acceptances": ["a"], "false refusals": ["b"], "other": ["c"]})


if __name__ == "__main__":
    if len(sys.argv) < 2:
        unittest.main()
    else:
        baseline = Path(sys.argv[1]).resolve()
        before = {case.name: decide(case, baseline) for case in CASES}
        now = {case.name: decide(case) for case in CASES}
        print(f"{baseline}: {differences(CASES, before) or 'as expected'}")
        print(f"{task_tests.SCRIPT}: {differences(CASES, now) or 'as expected'}")
        changed = [f"{name}: {before[name]} -> {now[name]}" for name in now if now[name] != before[name]]
        print("changed decisions: " + ("; ".join(changed) or "none"))
