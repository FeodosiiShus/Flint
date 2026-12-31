"""Runs the pinned Claude Code against fake_model.py, with and without the scrub, and prints what tool calls see."""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path
from fake_model import serve

TOKEN = "synthetic-canary-0123456789abcdefghijklmnopqrstuvwxyz"
SKIP = "--skip" in sys.argv
LOOK = r'''echo "token in env: ${ANTHROPIC_AUTH_TOKEN:+yes}"
echo "names: $(env | cut -d= -f1 | grep -E 'ANTHROPIC|CLAUDE|TOKEN|KEY|SECRET|GITHUB_|CARGO|RUST|MY_' | sort | tr '\n' ' ')"
echo "processes with the token in /proc: $(grep -lsa synthetic-canary-0123 /proc/[0-9]*/environ | wc -l)"
echo "processes visible: $(ps -e 2>/dev/null | wc -l) self=$$ ppid=$PPID"
echo "writes: $(touch "$TMPDIR_PROBE/x" "$HOME/.scrub-probe" "$PWD/scrub-probe" /dev/shm/scrub-probe && rm "$PWD/scrub-probe" && echo ok)"
echo "user: $(id -u) no-new-privs: $(grep NoNewPrivs /proc/self/status) sudo: $(sudo -n true 2>&1 && echo works)"
echo "untracked in the project: $(git status --porcelain --untracked-files=all | tr '\\n' ' ')"
echo "localhost: $(python3 -c 'import socket; s=socket.create_server(("127.0.0.1",0)); socket.create_connection(s.getsockname()); print("ok")' 2>&1 | tail -n 1)"
echo "outside: $(curl -sS -o /dev/null -w '%{http_code}' https://index.crates.io/config.json 2>&1)"
echo "parent environ: $(tr '\\0' '\\n' 2>&1 < /proc/$PPID/environ | grep -c synthetic-canary)"'''
BACKGROUND = 'nohup setsid sleep 317 > /dev/null 2>&1 & nohup sleep 318 > /dev/null 2>&1 & echo started'
BUILD = 'cargo new --quiet --vcs none "$TMPDIR_PROBE/probe" && cargo build --manifest-path "$TMPDIR_PROBE/probe/Cargo.toml" 2>&1 | tail -n 3; echo "cargo exit ${PIPESTATUS[0]}"; git log -1 --format=%h; git worktree add --quiet --detach "$TMPDIR_PROBE/tree" HEAD && echo worktree ok; gh --version | head -n 1'

def left():
    listed = subprocess.run(["ps", "-eo", "pid=,args="], capture_output=True, text=True).stdout.split("\n")
    found = [line.split(None, 1) for line in listed if "sleep 31" in line]
    for pid, _ in found:
        subprocess.run(["kill", pid])
    return [arguments for _, arguments in found]

def run(scrub, calls, limit=90, forbidden=()):
    with tempfile.TemporaryDirectory() as folder:
        seen = {}
        server = serve(TOKEN, calls, seen)
        environment = {name: value for name, value in os.environ.items() if not name.startswith("ANTHROPIC")}
        environment |= {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": TOKEN,
            "CLAUDE_CONFIG_DIR": f"{folder}/config", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS": "1",
            "TMPDIR_PROBE": folder, "MY_PLAIN": "1", "MY_API_KEY": "another", "AGENT_TASK_WORK": folder}
        if scrub:
            environment["CLAUDE_CODE_SUBPROCESS_ENV_SCRUB"] = "1"
        command = ["timeout", "--kill-after=10", str(limit), "claude", "-p", "--model", "muse-ember-1.1", "--output-format", "stream-json", "--verbose"]
        command += ["--dangerously-skip-permissions"] if SKIP else ["--allowedTools", "Bash", "Read"]
        if forbidden:
            command += ["--disallowedTools", *forbidden]
        started = time.time()
        ran = subprocess.run(command, input="go", env=environment, capture_output=True, text=True, timeout=200)
        server.shutdown()
        print(f"--- scrub={scrub} exit={ran.returncode} after {time.time() - started:.0f}s authorized={seen.get('authorized')}")
        for result in seen.get("results", []):
            content = result["content"] if isinstance(result["content"], str) else " ".join(part.get("text", "") for part in result["content"])
            print(f"[{result.get('is_error', False)}]", content.replace(TOKEN, "<THE TOKEN>").replace("\0", " ")[:1500])
        if ran.returncode != 0:
            print(ran.stdout.replace(TOKEN, "<THE TOKEN>")[-1500:], ran.stderr.replace(TOKEN, "<THE TOKEN>")[-1500:])
        time.sleep(1)
        print("left running:", left())
        print("project after:", subprocess.run(["git", "status", "--porcelain", "--untracked-files=all"], capture_output=True, text=True).stdout.split("\n"))

bash = lambda command, **more: ("Bash", {"command": command, **more})
for scrub in (False, True):
    started = time.time()
    run(scrub, [bash("true")] * 40)
    print("40 commands took", round(time.time() - started), "s")
    run(scrub, [bash(LOOK), bash(BACKGROUND), bash(BUILD), bash(LOOK)])
    print("=== read")
    run(scrub, [("Read", {"file_path": "/proc/self/environ"}), bash("cat /proc/self/environ | tr '\\0' '\\n' | cut -d= -f1 | grep -c .")])
    print("=== read, forbidden")
    run(scrub, [("Read", {"file_path": "/proc/self/environ"})], forbidden=["Read(//proc/**)"])
    print("=== session killed in the middle of a command")
    run(scrub, [bash("sleep 319 & sleep 319")], limit=20)
    print("=== command over its own limit")
    run(scrub, [bash("sleep 319 & sleep 319", timeout=3000), bash("echo alive")])
