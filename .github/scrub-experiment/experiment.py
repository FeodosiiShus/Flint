"""What the scrub leaves of ordinary commands: which are refused, and what appears in the project."""
import json, os, subprocess, tempfile
from fake_model import serve

TOKEN = "synthetic-canary-0123456789abcdefghijklmnopqrstuvwxyz"
COMMANDS = [
    'git status --porcelain --untracked-files=all',
    'ls -la | head -n 40',
    'git add --all --dry-run 2>&1 | head',
    'GIT_INDEX_FILE=/tmp/i git read-tree HEAD && GIT_INDEX_FILE=/tmp/i git add --all && echo added',
    'git stash list; git commit --allow-empty -qm probe && git reset -q HEAD~1 && echo committed',
    'grep -rn "fn main" crates/zed/src/main.rs | head -n 1; sed -n 1,2p Cargo.toml',
    'for f in *.md; do echo "$f"; done | head -n 2',
    'cd crates && ls | head -n 1; cd .. && git diff --stat | tail -n 1',
    'sleep 1 & sleep 1; echo after',
    'sleep 1 > /dev/null 2>&1 & echo started',
    'timeout 5 bash -c "echo sub shell"',
    'find . -maxdepth 1 -name "*.toml" -exec wc -l {} +',
    'x=$(git rev-parse HEAD); echo ${x:0:8}',
    'python3 - <<\'END\'\nprint("heredoc")\nEND',
    'export A=1; (cd /tmp && echo "$A")',
    'echo a > /tmp/x && rm /tmp/x && echo removed',
    'kill %1 2>/dev/null; eval "echo evaluated"',
    'cargo --version; rustc --version',
]

with tempfile.TemporaryDirectory() as folder:
    seen = {}
    server = serve(TOKEN, [("Bash", {"command": command}) for command in COMMANDS], seen)
    environment = os.environ | {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": TOKEN,
        "CLAUDE_CONFIG_DIR": f"{folder}/config", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB": "1"}
    subprocess.run(["timeout", "90", "claude", "-p", "--model", "muse-ember-1.1", "--output-format", "stream-json", "--verbose",
        "--allowedTools", "Bash", "Read", "Edit", "Write", "Glob", "Grep"], input="go", env=environment, capture_output=True, text=True)
    server.shutdown()
    for number, result in enumerate(seen.get("results", [])):
        content = result["content"] if isinstance(result["content"], str) else " ".join(part.get("text", "") for part in result["content"])
        print(f"### {COMMANDS[number]!r} error={result.get('is_error', False)}\n{content[:2500]}")
