import fcntl
import os
import signal
import subprocess
import sys
from typing import TypedDict

from langgraph.graph import END, START, StateGraph
from langgraph.types import Command

TERMINALS = frozenset({"PASS", "FAIL", "STOPPED", "UNRELATED", "UNPROVEN"})


class FactoryState(TypedDict, total=False):
    go_on: bool
    most_fixes: int
    fixes: int
    not_counted: int
    corrections: int
    proving: bool
    correction_pending: bool
    fix_argument: str
    after_budget: str
    terminal: str
    result: str


class WorkerDied(Exception):
    def __init__(self, returncode):
        super().__init__(returncode)
        self.returncode = returncode


class SubprocessWorker:
    def __init__(self, command, log_fd=None):
        env = {**os.environ, "AGENT_FACTORY_LOG_FD": str(log_fd)} if log_fd is not None else None
        pass_fds = (log_fd,) if log_fd is not None else ()
        try:
            self.process = subprocess.Popen(
                command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                text=True, bufsize=1, env=env, pass_fds=pass_fds)
        finally:
            if log_fd is not None:
                os.close(log_fd)
        self.returncode = None

    def __call__(self, operation, argument=""):
        if self.returncode is not None:
            raise WorkerDied(self.returncode)
        try:
            self.process.stdin.write(f"{operation} {argument}\n" if argument else f"{operation}\n")
            self.process.stdin.flush()
        except (BrokenPipeError, OSError):
            raise WorkerDied(self._wait()) from None
        line = self.process.stdout.readline()
        if line == "":
            raise WorkerDied(self._wait())
        return line.rstrip("\r\n")

    def _wait(self):
        if self.returncode is None:
            self.returncode = self.process.wait()
        return self.returncode

    def close(self):
        try:
            if self.process.stdin is not None and not self.process.stdin.closed:
                self.process.stdin.close()
        except (BrokenPipeError, OSError):
            pass
        return self._wait()


def ask(worker, operation, allowed, argument=""):
    answer = worker(operation, argument)
    return answer if isinstance(answer, str) and answer in allowed else None


def budget_command(worker, state):
    answer = ask(worker, "budget", {"open", "closed"})
    if answer is None:
        return Command(goto="fail")
    if answer == "closed":
        return Command(goto="fail")
    if state.get("after_budget") == "fresh_fix" and ask(worker, "fresh_writer", {""}) is None:
        return Command(goto="fail")
    return Command(update={"fix_argument": "normal"}, goto="fix")


def build_graph(worker):
    def begin(state):
        answer = ask(worker, "begin", {"write", "check", "fix"} | TERMINALS, "resume" if state["go_on"] else "")
        if answer is None:
            return Command(goto="fail")
        if answer in TERMINALS:
            return Command(update={"terminal": answer}, goto="finish")
        if answer == "fix":
            return Command(update={"fix_argument": "normal"}, goto="fix")
        if answer == "check":
            return Command(update={"correction_pending": False}, goto="check")
        return Command(goto="write")

    def write(state):
        answer = ask(worker, "write", {"check"} | TERMINALS)
        if answer is None:
            return Command(goto="fail")
        if answer == "check":
            return Command(update={"correction_pending": False}, goto="check")
        return Command(update={"terminal": answer}, goto="finish")

    def fix(state):
        argument = state.get("fix_argument") or "normal"
        fixes = state["fixes"] + (argument == "normal")
        update = {"fixes": fixes, "correction_pending": False}
        answer = ask(worker, "fix", {"check", "unchanged"} | TERMINALS, argument)
        if answer is None:
            return Command(update=update, goto="fail")
        if answer == "check":
            return Command(update=update, goto="check")
        if answer == "unchanged":
            if argument == "proof":
                return Command(update=update, goto="proof")
            if fixes >= state["most_fixes"] + state["not_counted"]:
                return Command(update=update, goto="fail")
            return Command(update={**update, "after_budget": "fix"}, goto="budget")
        return Command(update={**update, "terminal": answer}, goto="finish")

    def check(state):
        answer = ask(worker, "check", {"pass", "findings", "lint", "correction", "UNRELATED"}, "correction" if state["correction_pending"] else "")
        if answer is None:
            return Command(goto="fail")
        if answer == "pass":
            return Command(goto="proof")
        if answer == "UNRELATED":
            return Command(update={"terminal": "UNRELATED"}, goto="finish")
        if answer == "correction":
            if state["corrections"] >= 3:
                return Command(goto="fail")
            return Command(update={"correction_pending": True, "corrections": state["corrections"] + 1}, goto="check")
        not_counted = state["not_counted"] + (answer == "lint" and state["fixes"] > 0 and state["not_counted"] < 3)
        update = {"correction_pending": False, "not_counted": not_counted}
        if state["fixes"] >= state["most_fixes"] + not_counted:
            return Command(update=update, goto="fail")
        return Command(update={**update, "after_budget": "fresh_fix" if state["fixes"] == 2 else "fix"}, goto="budget")

    def proof(state):
        proving = bool(state["proving"])
        answer = ask(worker, "proof", {"PASS", "UNPROVEN", "fix"}, "final" if proving else "offer")
        if answer is None:
            return Command(goto="fail")
        if answer == "fix" and not proving:
            return Command(update={"proving": True, "fix_argument": "proof"}, goto="fix")
        return Command(update={"terminal": "UNPROVEN" if answer == "fix" else answer}, goto="finish")

    def budget(state):
        return budget_command(worker, state)

    def fail(state):
        worker("fail", str(state["fixes"]))
        return Command(update={"terminal": "FAIL"}, goto="finish")

    def finish(state):
        terminal = state.get("terminal") or "FAIL"
        if terminal not in TERMINALS:
            terminal = "FAIL"
        answer = worker("finish", terminal)
        return Command(update={"result": terminal if answer == terminal else "FAIL"}, goto=END)

    graph = StateGraph(FactoryState)
    for name, node in [("begin", begin), ("write", write), ("fix", fix), ("check", check),
                       ("proof", proof), ("budget", budget), ("fail", fail), ("finish", finish)]:
        graph.add_node(name, node)
    graph.add_edge(START, "begin")
    return graph.compile()


def step_line(node, state):
    line = (f"=== step {node}: fixes {state['fixes']} of {state['most_fixes']}, "
            f"not counted {state['not_counted']}, corrections {state['corrections']}")
    if state["proving"]:
        line += ", proof asked"
    verdict = state["result"] or state["terminal"]
    if verdict:
        line += f", verdict {verdict}"
    return line


def run_round(worker, *, go_on=False, most_fixes=3, say=None):
    state = {"go_on": go_on, "most_fixes": most_fixes, "fixes": 0, "not_counted": 0, "corrections": 0,
             "proving": False, "correction_pending": False, "fix_argument": "normal", "after_budget": "", "terminal": "", "result": ""}
    steps = build_graph(worker).stream(dict(state), config={"recursion_limit": 10000}, stream_mode="updates")
    for step in steps:
        for node, update in step.items():
            if isinstance(update, dict):
                state.update(update)
            if say is not None:
                say(step_line(node, state))
    result = state["result"]
    return result if result in TERMINALS else "FAIL"


def say_in_the_log(line):
    print(line, flush=True)


def main(argv=None):
    argv = sys.argv if argv is None else argv
    if len(argv) != 4:
        print(f"usage: {argv[0] if argv else 'agent_factory.py'} <agent-task> <task> <work>", file=sys.stderr)
        return 2
    _, script, task, work = argv
    try:
        log_fd = fcntl.fcntl(sys.stdout.fileno(), fcntl.F_DUPFD_CLOEXEC, 4)
    except (AttributeError, OSError, ValueError):
        log_fd = None
    worker = SubprocessWorker(["bash", script, "--worker", task, work], log_fd=log_fd)

    def forward(signum, frame):
        try:
            worker.process.send_signal(signum)
        except Exception:
            pass
        signal.signal(signum, signal.SIG_DFL)
        os.kill(os.getpid(), signum)

    for name in ("SIGINT", "SIGTERM", "SIGHUP"):
        signum = getattr(signal, name, None)
        try:
            signal.signal(signum, forward)
        except (AttributeError, OSError, TypeError, ValueError):
            pass
    try:
        most_fixes = int(os.environ.get("MOST_FIXES") or "3")
    except ValueError:
        most_fixes = 3
    failure = None
    try:
        run_round(worker, go_on=os.environ.get("GO_ON") == "true", most_fixes=most_fixes, say=say_in_the_log)
    except WorkerDied as error:
        failure = error.returncode
    finally:
        returncode = worker.close()
    if returncode is None:
        returncode = failure
    if returncode is None:
        return 1
    if returncode < 0:
        signum = -returncode
        try:
            signal.signal(signum, signal.SIG_DFL)
        except (OSError, ValueError):
            pass
        os.kill(os.getpid(), signum)
        return 128 + signum
    return returncode


if __name__ == "__main__":
    raise SystemExit(main())
