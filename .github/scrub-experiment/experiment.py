"""Every placeholder that the scrub puts into a project, and what a killed session leaves."""
import json, os, subprocess, tempfile, time
from pathlib import Path
from fake_model import serve

TOKEN = "synthetic-canary-0123456789abcdefghijklmnopqrstuvwxyz"
LIST = r"find . -path ./.git -prune -o -printf '%y %s %P\n' | sort -k 3; echo ---; ls -la .git | head -n 30"

def run(name, project, calls, limit):
    with tempfile.TemporaryDirectory() as folder:
        seen = {}
        server = serve(TOKEN, calls, seen)
        environment = os.environ | {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": TOKEN,
            "CLAUDE_CONFIG_DIR": f"{folder}/config", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB": "1"}
        ran = subprocess.run(["timeout", "--kill-after=10", str(limit), "claude", "-p", "--model", "muse-ember-1.1", "--output-format", "stream-json", "--verbose",
            "--allowedTools", "Bash", "Read", "Edit", "Write"], cwd=project, input="go", env=environment, capture_output=True, text=True)
        server.shutdown()
        print(f"--- {name}: exit={ran.returncode}")
        for result in seen.get("results", []):
            print(result.get("is_error", False), result["content"] if isinstance(result["content"], str) else json.dumps(result["content"]))
        time.sleep(2)
        listed = subprocess.run(["ps", "-eo", "args="], capture_output=True, text=True).stdout.split("\n")
        print("left running:", [line for line in listed if "sleep 31" in line])
        subprocess.run(["pkill", "-f", "^sleep 31"])
        print("left in the project:", subprocess.run(["git", "status", "--porcelain", "--untracked-files=all"], cwd=project, capture_output=True, text=True).stdout.split("\n"))
        print("new entries:", sorted(path.name for path in Path(project).iterdir() if path.name != ".git"))

with tempfile.TemporaryDirectory() as project:
    subprocess.run(["git", "init", "--quiet"], cwd=project, check=True)
    (Path(project) / "code").write_text("x")
    run("placeholders", project, [("Bash", {"command": LIST})], 60)
    run("killed in the middle of a command", project, [("Bash", {"command": "sleep 319"})], 20)
    run("killed with a background process", project, [("Bash", {"command": 'bash -c "nohup setsid sleep 317 > /dev/null 2>&1 & sleep 319"'})], 20)
    run("a command over its limit", project, [("Bash", {"command": 'bash -c "sleep 317 & sleep 319"', "timeout": 3000}), ("Bash", {"command": "echo alive"})], 60)
run("placeholders in this repository", os.getcwd(), [("Bash", {"command": "git status --porcelain --untracked-files=all"})], 60)
