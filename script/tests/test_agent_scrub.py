import json
import os
import re
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

# A synthetic canary: the endpoint of these tests is on this machine.
KEY = "synthetic-canary-0123456789-abcdefghijklmnopqrstuvwxyz"

# Says how many processes that a command can see have the key in their environment. In a file of its own,
# because the permission rule for /proc refuses a command that names it, and this asks what the
# isolation hides from whatever a command starts.
LOOK = """import glob

found = 0
for path in glob.glob("/proc/[0-9]*/environ"):
    try:
        found += b"synthetic-canary" in open(path, "rb").read()
    except OSError:
        pass
print(f"processes with the key: {found}")
"""

# What a session that writes does. It says what a command of the model can see of the key, and does what
# builds and tests do: variables, processes, files, git, a build and a server on this machine.
PROBE = r"""for name in $(env | grep -F synthetic-canary | cut -d = -f 1); do echo "leaked ${name}"; done
python3 "$LOOK"
nohup setsid sleep 317 > /dev/null 2>&1 &
sleep 318 > /dev/null 2>&1 &
echo "a change" > code && GIT_INDEX_FILE="${TMPDIR:-/tmp}/index-$$" git add --all && git add --all && echo "git: $(git status --porcelain)"
# Not cargo, whose builds and tests script/agent-task forbids a session.
echo 'fn main() { println!("built") }' > "${TMPDIR:-/tmp}/probe-$$.rs" && rustc -o "${TMPDIR:-/tmp}/probe-$$" "${TMPDIR:-/tmp}/probe-$$.rs" && "${TMPDIR:-/tmp}/probe-$$"
python3 -c 'import socket; server = socket.create_server(("127.0.0.1", 0)); socket.create_connection(server.getsockname()); print("localhost works")'
"""


def model(seen):
    """A model endpoint that wants the key, and asks for the tool calls of the stage that the request is about."""

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *arguments):
            pass

        def answer(self, status, body, kind="application/json"):
            self.send_response(status)
            self.send_header("content-type", kind)
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body.encode())

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["content-length"])))
            authorized = self.headers.get("authorization") == f"Bearer {KEY}"
            seen["authorized"].add(authorized)
            if not authorized:
                return self.answer(401, "{}")
            if "count_tokens" in self.path:
                return self.answer(200, '{"input_tokens": 1}')
            texts, results = [], []
            for message in request["messages"]:
                blocks = message["content"] if isinstance(message["content"], list) else [{"type": "text", "text": message["content"]}]
                texts += [block["text"] for block in blocks if block["type"] == "text"]
                results += [block for block in blocks if block["type"] == "tool_result"]
            review = re.search(r'You do only the part "(\w+)"\. Write (\S+)\.\n', "\n".join(texts))
            if review:
                calls = [("Write", {"file_path": review[2], "content": "PASS\nProof: no bug\n"})]
            else:
                calls = [("Bash", {"command": PROBE}), ("Read", {"file_path": "/proc/1/environ"})]
                seen["results"] = [result["content"] if isinstance(result["content"], str) else json.dumps(result["content"]) for result in results]
            number = len(results)
            if number < len(calls):
                name, arguments = calls[number]
                block = {"type": "tool_use", "id": f"toolu_{number}", "name": name, "input": {}}
                delta, stop = {"type": "input_json_delta", "partial_json": json.dumps(arguments)}, "tool_use"
            else:
                block, delta, stop = {"type": "text", "text": ""}, {"type": "text_delta", "text": "done"}, "end_turn"
            usage = {"input_tokens": 1, "output_tokens": 1}
            start = {"id": f"msg_{number}", "type": "message", "role": "assistant", "model": request["model"],
                     "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}
            events = [
                {"type": "message_start", "message": start},
                {"type": "content_block_start", "index": 0, "content_block": block},
                {"type": "content_block_delta", "index": 0, "delta": delta},
                {"type": "content_block_stop", "index": 0},
                {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": usage},
                {"type": "message_stop"},
            ]
            self.answer(200, "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events), "text/event-stream")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


# Only where script/agent-install ran, which "script-tests.yml" says. There a missing client fails it.
@unittest.skipUnless(os.environ.get("AGENT_SCRUB_TEST"), "needs script/agent-install on Ubuntu")
class AgentScrubTest(unittest.TestCase):
    def test_claude_code_has_the_key_and_what_it_starts_does_not(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        repository, work = root / "repository", root / "work"
        for path, text in {"code": "before\n", "AGENTS.md": "", "crates/AGENTS.md": "", "loq.toml": "",
                           "tooling/lints/README.md": "", ".agents/skills/gpui-test/SKILL.md": ""}.items():
            (repository / path).parent.mkdir(parents=True, exist_ok=True)
            (repository / path).write_text(text)
        identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
        for command in (["init", "--quiet"], ["add", "."], ["commit", "--quiet", "--message", "Start"]):
            subprocess.run(["git", *identity, *command], cwd=repository, check=True)
        (root / "task.md").write_text("# Change the code\n")
        (root / "look.py").write_text(LOOK)
        seen = {"authorized": set(), "results": []}
        server = model(seen)
        self.addCleanup(server.shutdown)
        environment = os.environ | {
            "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_AUTH_TOKEN": KEY,
            "CLAUDE_CONFIG_DIR": str(root / "config"), "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
            "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS": "1", "LOOK": str(root / "look.py"), "MODEL": "muse-ember-1.1", "MAIN": "HEAD", "HARNESS": "claude",
        }
        ran = subprocess.run([str(SCRIPT_DIRECTORY / "agent-task"), str(root / "task.md"), str(work)],
                             cwd=repository, env=environment, capture_output=True, text=True, timeout=240)
        self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
        self.assertEqual(seen["authorized"], {True})
        said, read = seen["results"]
        self.assertNotIn("has been denied", said)
        self.assertNotIn("leaked", said)
        self.assertIn("processes with the key: 0", said)
        for works in ("git: M  code", "built", "localhost works"):
            self.assertIn(works, said)
        self.assertIn("denied by your permission settings", read)
        self.assertEqual((work / "verdict").read_text(), "PASS\n", ran.stdout)
        # Nothing that the isolation or the client puts into the project becomes part of the change.
        changed = re.findall(r"^diff --git a/(\S+)", (work / "agent-task.patch").read_text(), re.MULTILINE)
        self.assertEqual(changed, ["code"])
        processes = subprocess.run(["ps", "-eo", "args="], capture_output=True, text=True, check=True).stdout
        self.assertNotRegex(processes, r"(?m)^sleep 31[78]$")


if __name__ == "__main__":
    unittest.main()
