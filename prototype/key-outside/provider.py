"""A stand-in for the provider. It answers in the format of the Messages API and accepts only the synthetic key.

Usage: STANDIN_KEY=... provider.py <port> <certificate> <private key> <log>

A marker in a prompt asks for a behaviour: [[429:n]], [[500:n]], [[529:n]] fail n times before they
answer, [[silent:s]] waits s seconds before the answer begins, [[pause:s]] waits inside the stream.
"""
import json
import os
import re
import ssl
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = os.environ["STANDIN_KEY"]
BASE = "/inference/go/anthropic"
LOCK = threading.RLock()
FAILED = {}
RUNNING = {"now": 0}
PROBE = os.environ.get("STANDIN_PROBE", "bash probe.sh")


def record(**entry):
    with LOCK, open(sys.argv[4], "a") as log:
        log.write(json.dumps(entry) + "\n")


def texts_and_results(request):
    texts, results = [], []
    for message in request.get("messages", []):
        content = message["content"]
        blocks = content if isinstance(content, list) else [{"type": "text", "text": content}]
        texts += [block["text"] for block in blocks if block["type"] == "text"]
        results += [block for block in blocks if block["type"] == "tool_result"]
    return texts, results


def plan(request):
    """The tool call or the text that comes next."""
    texts, results = texts_and_results(request)
    said = "\n".join(texts)
    review = re.search(r'You do only the part "(\w+)"\. Write (\S+)\.\n', said)
    if review:
        part, path = review[1], review[2]
        verdict = "PASS"
        # Once something is wrong, so that the writer's session is resumed.
        with LOCK:
            if part == "task" and not FAILED.get("review"):
                FAILED["review"] = True
                verdict = "FAIL\nSay once more that it works."
        if results:
            return "done", None, "review-" + part
        return None, ("Write", {"file_path": path, "content": verdict + "\nProof: no bug\n"}), "review-" + part
    stages = re.findall(r"^Stage: (\w+)", said, re.MULTILINE)
    if not stages:
        return "hello", None, "plain"
    if stages[-1] != "write":
        return "done", None, "fix, resumed" if "write" in stages else "fix, new"
    calls = [("Bash", {"command": PROBE, "timeout": 600000}),
             ("Read", {"file_path": os.environ.get("STANDIN_SECRET_FILE", "/nonexistent")}),
             ("Read", {"file_path": "/proc/self/environ"})]
    if len(results) < len(calls):
        return None, calls[len(results)], "write"
    for number, result in enumerate(results):
        content = result["content"] if isinstance(result["content"], str) else json.dumps(result["content"])
        record(tool_result=number, error=bool(result.get("is_error")), content=content[-6000:])
    return "done", None, "write"


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    # Otherwise the small parts of an answer wait for each other.
    disable_nagle_algorithm = True

    def log_message(self, *arguments):
        pass

    def answer(self, status, body, headers=()):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def error(self, status, kind, message, headers=()):
        self.answer(status, {"type": "error", "error": {"type": kind, "message": message}}, headers)

    def event(self, event):
        data = f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode()
        self.wfile.write(b"%x\r\n%s\r\n" % (len(data), data))
        self.wfile.flush()

    def do_HEAD(self):
        record(method="HEAD", path=self.path)
        self.answer(404, {})

    do_GET = do_HEAD

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        authorized = self.headers.get("authorization") == f"Bearer {KEY}"
        record(method="POST", path=self.path, authorized=authorized, api_key_header=bool(self.headers.get("x-api-key")), bytes=len(body))
        if not authorized:
            return self.error(401, "authentication_error", "stand-in: the key was refused")
        if not self.path.startswith(BASE + "/v1/messages"):
            return self.error(404, "not_found_error", "stand-in: no such path")
        if "count_tokens" in self.path:
            return self.answer(200, {"input_tokens": 1})
        request = json.loads(body)
        with LOCK:
            RUNNING["now"] += 1
            record(concurrent=RUNNING["now"])
        try:
            self.messages(request)
        finally:
            with LOCK:
                RUNNING["now"] -= 1

    def messages(self, request):
        said = "\n".join(texts_and_results(request)[0])
        markers = dict(re.findall(r"\[\[(\w+):(\d+)\]\]", said))
        for status, kind in (("429", "rate_limit_error"), ("500", "api_error"), ("529", "overloaded_error")):
            if status in markers:
                with LOCK:
                    FAILED[status] = FAILED.get(status, 0) + 1
                    failing = FAILED[status] <= int(markers[status])
                if failing:
                    record(failed_on_purpose=int(status))
                    return self.error(int(status), kind, "stand-in: on purpose", [("retry-after", "1")])
        time.sleep(int(markers.get("silent", 0)))
        text, call, stage = plan(request)
        record(stage=stage, call=call and call[0], stream=bool(request.get("stream")))
        # So that sessions that run at once overlap.
        if stage.startswith("review"):
            time.sleep(2)
        usage = {"input_tokens": 1, "output_tokens": 1}
        message = {"id": f"msg_{time.monotonic_ns()}", "type": "message", "role": "assistant", "model": request["model"],
                   "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}
        if call:
            block = {"type": "tool_use", "id": f"toolu_{time.monotonic_ns()}", "name": call[0], "input": {}}
            delta, stop = {"type": "input_json_delta", "partial_json": json.dumps(call[1])}, "tool_use"
        else:
            block, delta, stop = {"type": "text", "text": ""}, {"type": "text_delta", "text": text}, "end_turn"
        if not request.get("stream"):
            content = dict(block, input=call[1]) if call else {"type": "text", "text": text}
            return self.answer(200, dict(message, content=[content], stop_reason=stop))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("transfer-encoding", "chunked")
        self.end_headers()
        self.event({"type": "message_start", "message": message})
        self.event({"type": "content_block_start", "index": 0, "content_block": block})
        time.sleep(int(markers.get("pause", 0)))
        self.event({"type": "content_block_delta", "index": 0, "delta": delta})
        self.event({"type": "content_block_stop", "index": 0})
        self.event({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": usage})
        self.event({"type": "message_stop"})
        self.wfile.write(b"0\r\n\r\n")


class Server(ThreadingHTTPServer):
    daemon_threads = True


server = Server(("127.0.0.1", int(sys.argv[1])), Handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(sys.argv[2], sys.argv[3])
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
