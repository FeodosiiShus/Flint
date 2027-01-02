import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
import unittest
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

SCRIPT = SCRIPT_DIRECTORY / "agent-omp"

# Stands in for omp in RPC mode: it says what it was started with and what it is told, and answers each
# message with the events that the test gives it.
FAKE_OMP = r'''#!/usr/bin/env python3
import json
import os
import subprocess
import sys
from pathlib import Path

home = Path(os.environ["PI_CODING_AGENT_DIR"])
flags = sys.argv[1:]


def note(**what):
    with open(os.environ["FAKE_RECORD"], "a") as record:
        record.write(json.dumps(what) + "\n")


note(
    flags=flags,
    models=(home / "models.yml").read_text(),
    settings=Path(flags[flags.index("--config") + 1]).read_text(),
    leaked=[name for name in sorted(os.environ)
            if name.upper().endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_ACCESS_TOKEN", "_SECRET_KEY", "_BASE_URL"))
            or name in ("COMMAND_CODE_KEY", "AGENT_OMP_ENDPOINTS", "PI_CONFIG_FILES", "ADAPTER_SECRET")],
    rules=Path(flags[flags.index("--append-system-prompt") + 1]).read_text(),
    token=os.environ.get("AGENT_OMP_TOKEN"),
    hidden=os.listdir(os.environ["AGENT_OMP_HIDE"]),
    outside=os.path.exists("/proc/" + os.environ["FAKE_OUTSIDE"]),
    shell=subprocess.run("echo written > /dev/null && echo works", shell=True, capture_output=True, text=True).stdout.strip(),
)
print(json.dumps({"type": "ready", "protocolVersion": 1}), flush=True)
answers = json.loads(os.environ["FAKE_EVENTS"])
for line in sys.stdin:
    note(command=json.loads(line))
    for event in answers.pop(0) if answers else []:
        print(json.dumps(event), flush=True)
sys.exit(int(os.environ.get("FAKE_EXIT", "0")))
'''

# Stands in for bubblewrap: it says how it was called, and runs the program without a namespace.
FAKE_BWRAP = r'''#!/usr/bin/env bash
printf '%s\n' "$*" >> "$FAKE_BWRAP"
while [ "$1" != "--" ]; do shift; done
shift
exec "$@"
'''


def said(text, reason="stop", **more):
    usage = {"input": 10, "output": 5, "cacheRead": 100, "cacheWrite": 1}
    return {"type": "message_end", "message": {"role": "assistant", "content": [{"type": "text", "text": text}],
                                                "stopReason": reason, "usage": usage, **more}}


END = {"type": "agent_end", "messages": [], "isTerminal": True}


def message(text):
    return json.dumps({"type": "user", "message": {"role": "user", "content": text}}) + "\n"


class CommandCode(BaseHTTPRequestHandler):
    """Stands in for Command Code behind the adapter: one model, and one answer in the form "responses"."""

    def log_message(self, *arguments):
        pass

    def answer(self, kind, text):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.end_headers()
        self.wfile.write(text.encode())

    def do_GET(self):
        self.answer("application/json", json.dumps({"object": "list", "data": [
            {"id": "deepseek/deepseek-v4.1-flash", "object": "model", "context_length": 1000000,
             "supported_endpoints": ["/chat/completions", "/responses", "/messages"]}]}))

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["content-length"])))
        self.server.received.append((self.path, asked["model"], self.headers.get("authorization"),
                                     self.headers.get("CommandCode-Session-Id")))
        part = {"type": "output_text", "text": "ok меню 🙂", "annotations": []}
        item = {"id": "m", "type": "message", "role": "assistant", "status": "completed", "content": [part]}
        whole = {"id": "r", "object": "response", "model": asked["model"], "status": "completed", "output": [item],
                 "usage": {"input_tokens": 10, "output_tokens": 3, "total_tokens": 13}}
        place = {"item_id": "m", "output_index": 0, "content_index": 0}
        events = (
            {"type": "response.created", "response": whole | {"status": "in_progress", "output": []}},
            {"type": "response.output_item.added", "output_index": 0, "item": item | {"status": "in_progress", "content": []}},
            {"type": "response.content_part.added", **place, "part": part | {"text": ""}},
            {"type": "response.output_text.delta", **place, "delta": part["text"]},
            {"type": "response.output_item.done", "output_index": 0, "item": item},
            {"type": "response.completed", "response": whole},
        )
        self.answer("text/event-stream", "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events))


class FakeGateway(BaseHTTPRequestHandler):
    def log_message(self, *arguments):
        pass

    def reply(self, status, kind, text, extra=()):
        self.send_response(status)
        self.send_header("content-type", kind)
        for name, value in extra:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(text.encode())

    def do_GET(self):
        self.server.received.append(("GET", self.path, None, self.headers.get("authorization"),
                                     self.headers.get("CommandCode-Session-Id")))
        if self.path.rstrip("/").endswith("/models"):
            models = [{"id": model_id, "object": "model", "name": model_id, "context_length": 1000000,
                       "context_window": 1000000, "max_tokens": 8192, "tags": ["tool-use", "reasoning"],
                       "supported_endpoints": ["/chat/completions", "/responses", "/messages"],
                       "pricing": {"input": 0.000001, "output": 0.000002, "input_cache_read": 0,
                                   "input_cache_write": 0}} for model_id in self.server.model_ids]
            self.reply(200, "application/json", json.dumps({"object": "list", "data": models}))
        else:
            self.reply(404, "application/json", json.dumps({"error": {"message": "no such path"}}))

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["content-length"])))
        self.server.received.append(("POST", self.path, asked.get("model"), self.headers.get("authorization"),
                                     self.headers.get("CommandCode-Session-Id")))
        if self.path.endswith("/count_tokens"):
            self.reply(200, "application/json", json.dumps({"input_tokens": 10}))
            return
        if self.server.refusing:
            body = {"error": {"type": "insufficient_quota", "code": "insufficient_quota",
                              "message": "You exceeded your current quota. Please check your plan and billing "
                                         "details. Your quota will reset after 2s."}}
            self.reply(429, "application/json", json.dumps(body), (("retry-after", "2"),))
            return
        text = self.server.text
        if self.path.endswith("/responses"):
            part = {"type": "output_text", "text": text, "annotations": []}
            item = {"id": "m", "type": "message", "role": "assistant", "status": "completed", "content": [part]}
            whole = {"id": "r", "object": "response", "model": asked["model"], "status": "completed", "output": [item],
                     "usage": {"input_tokens": 10, "output_tokens": 3, "total_tokens": 13}}
            place = {"item_id": "m", "output_index": 0, "content_index": 0}
            events = (
                {"type": "response.created", "response": whole | {"status": "in_progress", "output": []}},
                {"type": "response.output_item.added", "output_index": 0, "item": item | {"status": "in_progress", "content": []}},
                {"type": "response.content_part.added", **place, "part": part | {"text": ""}},
                {"type": "response.output_text.delta", **place, "delta": part["text"]},
                {"type": "response.output_item.done", "output_index": 0, "item": item},
                {"type": "response.completed", "response": whole},
            )
            self.reply(200, "text/event-stream",
                       "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events))
        elif self.path.endswith("/chat/completions"):
            def chunk(delta, finish=None, usage=None):
                part = {"id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 0,
                        "model": asked["model"],
                        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
                if usage is not None:
                    part["usage"] = usage
                return f"data: {json.dumps(part)}\n\n"

            body = (chunk({"role": "assistant", "content": ""}) + chunk({"content": text})
                    + chunk({}, "stop", {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15})
                    + "data: [DONE]\n\n")
            self.reply(200, "text/event-stream", body)
        elif self.path.endswith("/messages"):
            events = (
                {"type": "message_start",
                 "message": {"id": "msg_1", "type": "message", "role": "assistant", "content": [],
                             "model": asked["model"], "usage": {"input_tokens": 10, "output_tokens": 0}}},
                {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
                {"type": "ping"},
                {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}},
                {"type": "content_block_stop", "index": 0},
                {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}},
                {"type": "message_stop"},
            )
            self.reply(200, "text/event-stream",
                       "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events))
        else:
            self.reply(404, "application/json", json.dumps({"error": {"message": "no such path"}}))


# Only where script/agent-install ran, as in test_agent_scrub.py. There a missing omp fails it.
@unittest.skipUnless(os.environ.get("AGENT_SCRUB_TEST"), "needs script/agent-install on Ubuntu")
class RealOmpTest(unittest.TestCase):
    def test_a_request_to_command_code_names_its_conversation_and_goes_to_the_adapter(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "adapter").mkdir()
        (root / "rules.md").write_text("Rules\n")
        server = ThreadingHTTPServer(("127.0.0.1", 0), CommandCode)
        server.received = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        environment = {name: value for name, value in os.environ.items() if not name.lower().endswith("_proxy")} | {
            "HOME": str(root), "AGENT_OMP_HOME": str(root / "home"), "AGENT_OMP_HIDE": str(root / "adapter"),
            "AGENT_OMP_ENDPOINTS": json.dumps({"commandcode": f"http://127.0.0.1:{server.server_port}/v1"}),
            "AGENT_OMP_TOKEN": "a-token.123",
        }
        conversation = str(uuid.uuid4())
        process = subprocess.Popen(
            ["timeout", "90", str(SCRIPT), "write", "--model", "commandcode/deepseek/deepseek-v4.1-flash", "--effort", "medium",
             "--rules", str(root / "rules.md"), "--session-id", conversation],
            cwd=root, env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.addCleanup(process.stdout.close)
        self.addCleanup(process.kill)
        process.stdin.write(message("Say ok"))
        process.stdin.flush()
        answer = next((json.loads(line) for line in process.stdout if '"type":"result"' in line), None)
        process.stdin.close()
        process.wait(timeout=90)
        self.assertEqual(server.received, [
            ("/v1/responses", "deepseek/deepseek-v4.1-flash", "Bearer a-token.123", conversation)])
        self.assertEqual((answer["is_error"], answer["result"]), (False, "ok меню 🙂"))

    def test_a_usage_limit_moves_to_the_next_configured_provider_and_back_after_the_cooldown(self):
        def serve(model_ids, text, refusing):
            server = ThreadingHTTPServer(("127.0.0.1", 0), FakeGateway)
            server.received, server.model_ids, server.text, server.refusing = [], model_ids, text, refusing
            threading.Thread(target=server.serve_forever, daemon=True).start()
            self.addCleanup(server.server_close)
            self.addCleanup(server.shutdown)
            return server

        def answer_of(process):
            return next((json.loads(line) for line in process.stdout if '"type":"result"' in line), None)

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "adapter").mkdir()
        (root / "rules.md").write_text("Rules\n")
        primary = serve(["muse-ember-1.1"], "ok from opencode-go", True)
        middle = serve(["deepseek/deepseek-v4.1-flash"], "ok from commandcode", True)
        alternate = serve(["meta/muse-ember-1.1"], "ok from vercel-ai-gateway", False)
        endpoints = {"opencode-go": f"http://127.0.0.1:{primary.server_port}/v1",
                     "commandcode": f"http://127.0.0.1:{middle.server_port}/v1",
                     "vercel-ai-gateway": f"http://127.0.0.1:{alternate.server_port}/v1"}
        environment = {name: value for name, value in os.environ.items()
                       if not name.lower().endswith("_proxy")
                       and not name.upper().endswith(("_API_KEY", "_AUTH_TOKEN"))
                       and name not in ("COMMAND_CODE_KEY", "OPENAI_BASE_URL")} | {
            "HOME": str(root), "AGENT_OMP_HOME": str(root / "home"), "AGENT_OMP_HIDE": str(root / "adapter"),
            "AGENT_OMP_ENDPOINTS": json.dumps(endpoints), "AGENT_OMP_TOKEN": "a-token.123",
        }
        conversation = str(uuid.uuid4())
        process = subprocess.Popen(
            ["timeout", "90", str(SCRIPT), "write", "--model", "opencode-go/muse-ember-1.1", "--effort", "medium",
             "--rules", str(root / "rules.md"), "--session-id", conversation],
            cwd=root, env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(process.stdout.close)
        self.addCleanup(process.stderr.close)
        self.addCleanup(process.kill)
        process.stdin.write(message("Say ok"))
        process.stdin.flush()
        first = answer_of(process)
        self.assertEqual((first["is_error"], first["result"]), (False, "ok from vercel-ai-gateway"))
        def posts(server):
            return [received for received in server.received
                    if received[0] == "POST" and not received[1].endswith("/count_tokens")]

        self.assertEqual({received[2] for received in posts(primary)}, {"muse-ember-1.1"})
        self.assertEqual({received[2] for received in posts(middle)}, {"deepseek/deepseek-v4.1-flash"})
        self.assertEqual({received[2] for received in posts(alternate)}, {"meta/muse-ember-1.1"})
        primary.refusing = False
        middle.refusing = False
        time.sleep(3)
        process.stdin.write(message("Say ok again"))
        process.stdin.flush()
        second = answer_of(process)
        self.assertEqual((second["is_error"], second["result"]), (False, "ok from opencode-go"))
        process.stdin.close()
        logged = process.stderr.read()
        self.assertEqual(process.wait(timeout=90), 0, logged)
        self.assertRegex(logged, r"retry_fallback_applied opencode-go/muse-ember-1\.1(?::\w+)? -> "
                                 r"commandcode/deepseek/deepseek-v4\.1-flash")
        self.assertRegex(logged, r"retry_fallback_applied commandcode/deepseek/deepseek-v4\.1-flash(?::\w+)? -> "
                                 r"vercel-ai-gateway/meta/muse-ember-1\.1")
        self.assertIn("retry_fallback_succeeded vercel-ai-gateway/meta/muse-ember-1.1", logged)
        for server in (primary, middle, alternate):
            for received in server.received:
                self.assertIn(received[1].split("?")[0],
                              ("/v1/models", "/v1/messages", "/v1/messages/count_tokens",
                               "/v1/chat/completions", "/v1/responses"))
                if received[0] == "POST" and not received[1].endswith("/count_tokens"):
                    self.assertEqual(received[3], "Bearer a-token.123")
        for server, header in ((primary, None), (middle, conversation), (alternate, None)):
            self.assertEqual({received[4] for received in posts(server)}, {header})


class AgentOmpTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.tools, self.home, self.hide = self.root / "tools", self.root / "home", self.root / "adapter"
        for path in (self.tools, self.hide):
            path.mkdir()
        (self.hide / "nginx.conf").write_text("the key")
        (self.root / "rules.md").write_text("Правила 🙂 of the stage\n")
        self.put("omp", FAKE_OMP)
        self.put("bwrap", FAKE_BWRAP)

    def put(self, name, text):
        (self.tools / name).write_text(text)
        (self.tools / name).chmod(0o755)

    def start(self, events, stage="write", session=("--session-id", "a-session"), model="test/model", **settings):
        environment = os.environ | {
            "PATH": f"{self.tools}{os.pathsep}{os.environ['PATH']}",
            "AGENT_OMP_HOME": str(self.home),
            "AGENT_OMP_ENDPOINTS": json.dumps({
                "opencode-go": "http://127.0.0.1:4321/v1",
                "commandcode": "http://127.0.0.1:4322/v1",
                "vercel-ai-gateway": "http://127.0.0.1:4323/v1",
            }),
            "AGENT_OMP_TOKEN": "a-token.123",
            "AGENT_OMP_HIDE": str(self.hide),
            "FAKE_RECORD": str(self.root / "record"),
            "FAKE_BWRAP": str(self.root / "bwrap"),
            "FAKE_EVENTS": json.dumps(events),
            "FAKE_OUTSIDE": str(os.getpid()),
            **settings,
        }
        call = [str(SCRIPT), stage, "--model", model, "--effort", "high", "--rules", str(self.root / "rules.md"), *session]
        process = subprocess.Popen(call, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=environment)
        self.addCleanup(process.kill)
        for stream in (process.stdin, process.stdout, process.stderr):
            self.addCleanup(stream.close)
        return process

    def until_the_answer(self, process):
        """What the session printed up to the line that says that it has answered."""
        lines = []
        for line in process.stdout:
            lines.append(json.loads(line))
            self.assertIn(line.count('"type":"result"'), (0, 1), "script/agent-task finds an answer by these letters")
            if '"type":"result"' in line:
                break
        return lines

    def record(self):
        return [json.loads(line) for line in (self.root / "record").read_text().splitlines()]

    def test_a_session_of_omp_reads_and_prints_what_one_of_claude_code_does(self):
        used = {"type": "tool_execution_start", "toolCallId": "1", "toolName": "bash", "args": {"command": "ls crates"}}
        result = {"type": "tool_execution_end", "toolCallId": "1", "toolName": "bash",
                  "result": {"content": [{"type": "text", "text": "editor\nменю 🙂"}]}}
        # Work in the background wakes the model again, so the run before it isn't the answer yet.
        waiting = {"type": "agent_end", "messages": [], "awaitingAsyncWork": True}
        process = self.start([
            [{"type": "turn_start"}, said("I look", "toolUse"), used, result, waiting, said("Done: меню 🙂"), END],
            [said("More is done"), END],
        ])
        process.stdin.write(message("Stage: write\n\nПривет 🙂"))
        process.stdin.flush()
        first = self.until_the_answer(process)
        self.assertEqual([line["type"] for line in first], ["assistant", "assistant", "user", "assistant", "result"])
        self.assertEqual(first[0]["message"]["content"], [{"type": "text", "text": "I look"}])
        self.assertEqual(first[1]["message"]["content"], [{"type": "tool_use", "name": "bash", "input": {"command": "ls crates"}}])
        self.assertEqual(first[2]["message"]["content"], [{"type": "tool_result", "content": "editor\nменю 🙂"}])
        answer = first[-1]
        self.assertEqual((answer["is_error"], answer["result"]), (False, "Done: меню 🙂"))
        self.assertEqual(answer["usage"], {"input_tokens": 20, "output_tokens": 10, "cache_read_input_tokens": 200,
                                           "cache_creation_input_tokens": 2})
        # What comes after an answer goes on in the same session.
        process.stdin.write(message("You aren't done"))
        process.stdin.flush()
        self.assertEqual(self.until_the_answer(process)[-1]["result"], "More is done")
        process.stdin.close()
        self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
        commands = [entry["command"] for entry in self.record()[1:]]
        # Steered, so that one which comes while the model still works reaches it at its next step.
        self.assertEqual(commands, [
            {"type": "prompt", "message": "Stage: write\n\nПривет 🙂", "streamingBehavior": "steer"},
            {"type": "prompt", "message": "You aren't done", "streamingBehavior": "steer"},
        ])

    def test_what_omp_is_started_with(self):
        cases = (
            ("a writer", "write", ("--session-id", "a-session"), "read,edit,write,bash,grep,glob,wait,todo"),
            ("a fix in the session of the writer", "fix", ("--resume", "a-session"), "read,edit,write,bash,grep,glob,wait,todo"),
            # It writes its answer, and changes no code.
            ("a reviewer", "review", ("--session-id", "another"), "read,write,bash,grep,glob,wait"),
        )
        for name, stage, session, tools in cases:
            with self.subTest(name):
                (self.root / "record").unlink(missing_ok=True)
                process = self.start([[said("ok"), END]], stage=stage, session=session)
                process.stdin.write(message("Stage"))
                process.stdin.close()
                self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
                started = self.record()[0]
                flags = started["flags"]

                def value(flag):
                    return flags[flags.index(flag) + 1]

                self.assertEqual((value("--mode"), value("--model"), value("--thinking"), value("--tools")),
                                 ("rpc", "opencode-go/test/model", "high", tools))
                self.assertEqual(value(session[0]), session[1])
                # Nobody answers a question here, and nothing of the project changes what the session is told.
                for flag in ("--yolo", "--no-tools", "--no-context-files", "--no-skills", "--no-rules", "--no-title"):
                    self.assertIn(flag, flags)
                # A helper of the session is the same model, not a paid one of the same key.
                self.assertEqual({value("--smol"), value("--slow"), value("--plan")}, {"opencode-go/test/model"})
                self.assertIn("Правила 🙂 of the stage", started["rules"])
                # The requests go to the adapter, with the token of this run and not with a key.
                for provider, port in (("opencode-go", 4321), ("commandcode", 4322), ("vercel-ai-gateway", 4323)):
                    self.assertIn(f"  {provider}:\n    baseUrl: http://127.0.0.1:{port}/v1\n"
                                  "    apiKey: AGENT_OMP_TOKEN\n", started["models"])
                self.assertEqual(started["token"], "a-token.123")
                self.assertEqual(started["leaked"], [])
                self.assertEqual(value("--config"), str(self.home / "trusted.yml"))
                for command in ("cargo build", "cargo test", "cargo nextest", "git push", "git log", "git blame"):
                    self.assertRegex(started["settings"], rf'match: "{command}\*"\s+approval: deny')
                self.assertIn("modelFallback: true", started["settings"])
                self.assertIn("fallbackOn: usage-limit", started["settings"])
                self.assertIn("fallbackRevertPolicy: cooldown-expiry", started["settings"])
                self.assertIn("rateLimitWalksChain: true", started["settings"])
                self.assertNotIn("modelFallback: false", started["settings"])
                chain = ("      - commandcode/deepseek/deepseek-v4.1-flash\n"
                         "      - vercel-ai-gateway/meta/muse-ember-1.1\n")
                self.assertIn("    default:\n" + chain, started["settings"])
                self.assertIn('    "opencode-go/test/model":\n' + chain, started["settings"])
                self.assertIn('    "opencode-go/*":\n' + chain, started["settings"])
                self.assertIn("enabledModels:\n  - opencode-go/test/model\n"
                              "  - commandcode/deepseek/deepseek-v4.1-flash\n"
                              "  - vercel-ai-gateway/meta/muse-ember-1.1\n", started["settings"])
                self.assertIn("disabledProviders: []", started["settings"])

    def test_a_model_of_command_code_is_asked_through_the_adapter(self):
        model = "commandcode/deepseek/deepseek-v4.1-flash"
        process = self.start([[said("ok"), END]], model=model)
        process.stdin.write(message("Stage"))
        process.stdin.close()
        self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
        started = self.record()[0]
        flags = started["flags"]
        self.assertEqual({flags[flags.index(flag) + 1] for flag in ("--model", "--smol", "--slow", "--plan")}, {model})
        self.assertIn("  opencode-go:\n    baseUrl: http://127.0.0.1:4321/v1\n    apiKey: AGENT_OMP_TOKEN\n", started["models"])
        self.assertIn("  commandcode:\n    baseUrl: http://127.0.0.1:4322/v1\n    apiKey: AGENT_OMP_TOKEN\n"
                      "    compat:\n      sessionHeader: CommandCode-Session-Id\n", started["models"])
        self.assertIn("  vercel-ai-gateway:\n    baseUrl: http://127.0.0.1:4323/v1\n"
                      "    apiKey: AGENT_OMP_TOKEN\n", started["models"])
        # Command Code refuses a request that doesn't name its conversation.
        self.assertEqual(started["models"].count("sessionHeader: CommandCode-Session-Id"), 1)
        # With a form of its own omp 19.9.2 asks the real address instead of the adapter.
        self.assertNotRegex(started["models"], r"(?m)^\s+api:")
        self.assertNotIn("openai", started["models"])
        self.assertEqual(started["leaked"], [])
        chain = ("      - opencode-go/muse-ember-1.1\n"
                 "      - vercel-ai-gateway/meta/muse-ember-1.1\n")
        self.assertIn("    default:\n" + chain, started["settings"])
        self.assertIn('    "commandcode/deepseek/deepseek-v4.1-flash":\n' + chain, started["settings"])
        self.assertIn('    "commandcode/*":\n' + chain, started["settings"])

    def test_a_qualified_vercel_review_model_and_an_unqualified_writer_keep_their_provider(self):
        cases = (
            ("vercel-ai-gateway/meta/muse-ember-1.1", "vercel-ai-gateway/meta/muse-ember-1.1", "review",
             "read,write,bash,grep,glob,wait",
             "      - opencode-go/muse-ember-1.1\n      - commandcode/deepseek/deepseek-v4.1-flash\n"),
            ("muse-ember-1.1", "opencode-go/muse-ember-1.1", "write",
             "read,edit,write,bash,grep,glob,wait,todo",
             "      - commandcode/deepseek/deepseek-v4.1-flash\n      - vercel-ai-gateway/meta/muse-ember-1.1\n"),
        )
        for model, qualified, stage, tools, chain in cases:
            with self.subTest(model):
                (self.root / "record").unlink(missing_ok=True)
                process = self.start([[said("ok"), END]], stage=stage, model=model)
                process.stdin.write(message("Stage"))
                process.stdin.close()
                self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
                started = self.record()[0]
                flags = started["flags"]
                self.assertEqual({flags[flags.index(flag) + 1] for flag in ("--model", "--smol", "--slow", "--plan")},
                                 {qualified})
                self.assertEqual(flags[flags.index("--tools") + 1], tools)
                self.assertIn("    default:\n" + chain, started["settings"])
                self.assertIn(f'    "{qualified}":\n' + chain, started["settings"])
                self.assertIn(f'    "{qualified.partition("/")[0]}/*":\n' + chain, started["settings"])

    def test_only_the_scoped_token_reaches_omp(self):
        process = self.start([[said("ok"), END]], OPENCODE_API_KEY="raw-opencode", COMMAND_CODE_KEY="raw-command",
                             AI_GATEWAY_API_KEY="raw-vercel", ANTHROPIC_AUTH_TOKEN="raw-anthropic",
                             OPENAI_BASE_URL="https://example.invalid/v1", PI_CONFIG_FILES="/tmp/repo.yml")
        process.stdin.write(message("Stage"))
        process.stdin.close()
        self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
        started = self.record()[0]
        self.assertEqual(started["token"], "a-token.123")
        self.assertEqual(started["leaked"], [])
        self.assertNotIn("raw-", json.dumps(started))

    def test_a_primary_without_an_endpoint_fails_before_omp_starts(self):
        process = self.start([[said("ok"), END]],
                             AGENT_OMP_ENDPOINTS=json.dumps({"commandcode": "http://127.0.0.1:4322/v1"}))
        process.stdin.close()
        self.assertNotEqual(process.wait(timeout=20), 0)
        self.assertIn("no endpoint for opencode-go", process.stderr.read())
        self.assertFalse((self.root / "record").exists())

    def test_a_request_that_the_service_refuses_ends_the_session_as_an_error(self):
        cases = (
            ("the key is wrong", 401, "This API key has expired"),
            ("the service fails", 503, "Upstream request failed"),
        )
        for name, status, text in cases:
            with self.subTest(name):
                process = self.start([[said("", "error", errorStatus=status, errorMessage=text), END]])
                process.stdin.write(message("Stage"))
                process.stdin.flush()
                answer = self.until_the_answer(process)[-1]
                self.assertEqual((answer["is_error"], answer["api_error_status"], answer["result"]), (True, status, text))
                # script/agent-task asks again only after a session that failed, and the input is still open.
                self.assertEqual(process.wait(timeout=20), 1, process.stderr.read())

    def test_a_session_that_breaks_off_is_not_an_answer(self):
        process = self.start([[said("I begin", "toolUse")]], FAKE_EXIT="7")
        process.stdin.write(message("Stage"))
        process.stdin.close()
        printed = process.stdout.read()
        self.assertNotIn('"type":"result"', printed)
        self.assertEqual(process.wait(timeout=20), 7, process.stderr.read())

    def test_omp_runs_apart_from_whatever_holds_the_key(self):
        process = self.start([[said("ok"), END]])
        process.stdin.write(message("Stage"))
        process.stdin.close()
        self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
        called = (self.root / "bwrap").read_text()
        self.assertIn("--unshare-pid", called)
        # Not --bind: that one takes the devices away, and no command of the session runs without /dev/null.
        self.assertIn("--dev-bind / /", called)
        self.assertIn("--proc /proc", called)
        self.assertIn(f"--tmpfs {self.hide}", called)

    @unittest.skipUnless(os.environ.get("CI") or shutil.which("bwrap"), "needs bubblewrap")
    def test_omp_sees_neither_the_adapter_nor_the_processes_outside(self):
        """omp gives its commands all that it has itself, and a command can read what the user of the job can."""
        (self.tools / "bwrap").unlink()
        process = self.start([[said("ok"), END]])
        process.stdin.write(message("Stage"))
        process.stdin.close()
        self.assertEqual(process.wait(timeout=20), 0, process.stderr.read())
        started = self.record()[0]
        self.assertEqual(started["hidden"], [])
        self.assertFalse(started["outside"], "the environment of a process outside is in /proc")
        self.assertEqual(started["shell"], "works", "every command of a session opens /dev/null")
        self.assertEqual((self.hide / "nginx.conf").read_text(), "the key", "it is only hidden")


if __name__ == "__main__":
    unittest.main()
