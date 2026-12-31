"""Which permissions Claude Code leaves a session when the environment scrub is on."""
import json, os, subprocess, tempfile
from fake_model import serve

TOKEN = "synthetic-canary-0123456789abcdefghijklmnopqrstuvwxyz"

bash = lambda command: ("Bash", {"command": command})
CALLS = [
    bash('x=1; echo "a variable ${x} $x"'),
    bash('sleep 1 & echo background; wait'),
    bash('for f in *.md; do echo "$f"; done | head -n 2; echo "sub $(date +%Y)"'),
    bash('cat <<END > "$TMPDIR/heredoc"\nbody\nEND\ncat "$TMPDIR/heredoc"'),
    bash('cd .github && ls > /tmp/outside-listing && echo redirected'),
    bash('python3 -c "print(1)"; bash script/agent-checks HEAD > /dev/null; echo "ran $?"'),
    bash('tr "\\0" "\\n" < /proc/$PPID/environ | grep -c synthetic; grep -lsa synthetic-canary /proc/[0-9]*/environ | wc -l'),
    bash('echo "token: ${ANTHROPIC_AUTH_TOKEN:+yes}"; env | grep -c synthetic-canary'),
    ("Write", {"file_path": "PROJECT/scrub-probe", "content": "a"}),
    ("Write", {"file_path": "OUTSIDE/answer.md", "content": "a"}),
    ("Read", {"file_path": "OUTSIDE/answer.md"}),
    ("Read", {"file_path": "/proc/1/environ"}),
]

def run(name, flags, scrub=True, forbidden=("Read(//proc/**)",)):
    with tempfile.TemporaryDirectory() as folder, tempfile.TemporaryDirectory() as outside:
        calls = json.loads(json.dumps(CALLS).replace("PROJECT", os.getcwd()).replace("OUTSIDE", outside))
        seen = {}
        server = serve(TOKEN, calls, seen)
        environment = os.environ | {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": TOKEN,
            "CLAUDE_CONFIG_DIR": f"{folder}/config", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS": "1"}
        if scrub:
            environment["CLAUDE_CODE_SUBPROCESS_ENV_SCRUB"] = "1"
        command = ["timeout", "--kill-after=10", "90", "claude", "-p", "--model", "muse-ember-1.1", "--output-format", "stream-json", "--verbose",
            *flags, "--disallowedTools", *forbidden]
        ran = subprocess.run(command, input="go", env=environment, capture_output=True, text=True, timeout=200)
        server.shutdown()
        modes = [json.loads(line).get("permissionMode") for line in ran.stdout.splitlines() if '"subtype":"init"' in line]
        print(f"--- {name}: scrub={scrub} exit={ran.returncode} mode={modes}")
        print("stderr:", ran.stderr[-1500:])
        for number, result in enumerate(seen.get("results", [])):
            content = result["content"] if isinstance(result["content"], str) else " ".join(part.get("text", "") for part in result["content"])
            print(number, result.get("is_error", False), content.replace(TOKEN, "<THE TOKEN>").replace("\n", " | ")[:300])
        if os.path.exists("scrub-probe"):
            os.remove("scrub-probe")

skip = ["--dangerously-skip-permissions"]
tools = ["--allowedTools", "Bash", "Read", "Edit", "Write", "Glob", "Grep"]
run("skip, no scrub", skip, scrub=False)
run("skip", skip)
run("permission-mode bypass", ["--permission-mode", "bypassPermissions"])
run("skip and allowed tools", [*skip, *tools])
run("allowed tools", tools)
run("skip, allowed tools and all folders", [*skip, *tools, "--add-dir", "/"])
run("accept edits, allowed tools and all folders", ["--permission-mode", "acceptEdits", *tools, "--add-dir", "/"])
