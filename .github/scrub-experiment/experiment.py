"""Builds and tests of the repository as commands of a session with the scrub on, and what a time limit leaves."""
import json, os, subprocess, tempfile, time
from fake_model import serve

TOKEN = "synthetic-canary-0123456789abcdefghijklmnopqrstuvwxyz"
bash = lambda command: ("Bash", {"command": command, "timeout": 900000})

def run(name, calls, limit, scrub=True):
    with tempfile.TemporaryDirectory() as folder:
        seen = {}
        server = serve(TOKEN, calls, seen)
        environment = os.environ | {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": TOKEN,
            "CLAUDE_CONFIG_DIR": f"{folder}/config", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS": "1",
            "BASH_DEFAULT_TIMEOUT_MS": "900000", "BASH_MAX_TIMEOUT_MS": "900000", "AGENT_TASK_WORK": folder, "AGENT_TASK_SINCE": "HEAD", "AGENT_TASK_BASE": "HEAD"}
        if scrub:
            environment["CLAUDE_CODE_SUBPROCESS_ENV_SCRUB"] = "1"
        command = ["timeout", "--kill-after=10", str(limit), "claude", "-p", "--model", "muse-ember-1.1", "--output-format", "stream-json", "--verbose",
            "--allowedTools", "Bash", "Read", "Edit", "Write", "Glob", "Grep", "--disallowedTools", "Read(//proc/**)"]
        started = time.time()
        ran = subprocess.run(command, input="go", env=environment, capture_output=True, text=True, timeout=1200)
        server.shutdown()
        print(f"--- {name}: scrub={scrub} exit={ran.returncode} after {time.time() - started:.0f}s")
        for number, result in enumerate(seen.get("results", [])):
            content = result["content"] if isinstance(result["content"], str) else " ".join(part.get("text", "") for part in result["content"])
            print(number, result.get("is_error", False), content.replace(TOKEN, "<THE TOKEN>")[-1500:])
        time.sleep(2)
        listed = subprocess.run(["ps", "-eo", "pid=,args="], capture_output=True, text=True).stdout.split("\n")
        left = [line.split(None, 1) for line in listed if "sleep 31" in line]
        print("left running:", [arguments for _, arguments in left])
        for pid, _ in left:
            subprocess.run(["kill", pid])
        print("project:", subprocess.run(["git", "status", "--porcelain", "--untracked-files=all"], capture_output=True, text=True).stdout.split("\n"))

for scrub in (True, False):
    run("a test of the repository", [bash("bash script/local-ci-tests -p project git 2>&1 | grep -E 'Summary|FAIL|TRY|error' | tail -n 30")], 1100, scrub)
    run("the time limit of a stage", [bash("sleep 317 & nohup setsid sleep 318 > /dev/null 2>&1 & sleep 319")], 25, scrub)
    run("the limit of a command", [("Bash", {"command": "sleep 317 & sleep 319", "timeout": 3000}), ("Bash", {"command": "echo alive"})], 60, scrub)
    run("the end of a session", [("Bash", {"command": "sleep 317 > /dev/null 2>&1 & nohup setsid sleep 318 > /dev/null 2>&1 & echo started"})], 60, scrub)
run("protected folders", [bash("for f in .claude/probe .github/probe .agents/probe .git/hooks/probe \"$HOME/.scrub-probe\"; do if echo a > \"$f\"; then echo \"written $f\"; rm \"$f\"; fi; done 2>&1")], 60)
