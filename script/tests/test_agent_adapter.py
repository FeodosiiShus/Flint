import json
import os
import shutil
import socket
import ssl
import subprocess
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

ADAPTER = SCRIPT_DIRECTORY / "agent-adapter"
# A synthetic canary: the provider of these tests is on this machine.
KEY = "synthetic-canary-0123456789-abcdefghijklmnopqrstuvwxyz"
SECRET = "synthetic-secret-0123456789"


def provider(certificate, private_key, received, more, waited):
    """A provider that says what it got, and sends the second part of its answer only after "more"."""

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *arguments):
            pass

        def do_GET(self):
            received.append((self.path, self.headers.get("authorization"), self.headers.get("x-api-key")))
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", "12")
            self.end_headers()
            self.wfile.write(b'{"data": []}')

        def do_POST(self):
            self.rfile.read(int(self.headers["content-length"]))
            received.append((self.path, self.headers.get("authorization"), self.headers.get("x-api-key")))
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.send_header("transfer-encoding", "chunked")
            self.end_headers()
            for number, part in enumerate((b"data: first\n\n", "data: Привет 🙂\n\n".encode())):
                if number:
                    waited.append(more.wait(20))
                self.wfile.write(b"%x\r\n%s\r\n" % (len(part), part))
                self.wfile.flush()
            self.wfile.write(b"0\r\n\r\n")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(certificate, private_key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def free_port():
    with socket.create_server(("127.0.0.1", 0)) as server:
        return server.getsockname()[1]


@unittest.skipUnless(os.environ.get("CI") or shutil.which("nginx"), "needs nginx")
class AgentAdapterTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        certificate, private_key = self.root / "provider.crt", self.root / "provider.key"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=localhost",
                        "-addext", "subjectAltName=DNS:localhost", "-keyout", str(private_key), "-out", str(certificate)],
                       check=True, capture_output=True)
        self.received, self.more, self.waited = [], threading.Event(), []
        server = provider(certificate, private_key, self.received, self.more, self.waited)
        self.addCleanup(server.shutdown)
        self.port = free_port()
        self.folder = self.root / "adapter"
        self.environment = os.environ | {"ADAPTER_KEY": KEY, "ADAPTER_SECRET": SECRET, "ADAPTER_MOST_REQUESTS": "3"}
        self.start = [str(ADAPTER), "start", str(self.folder), str(self.port), f"localhost:{server.server_port}",
                      "/inference/go/anthropic", str(certificate)]

    def run_adapter(self):
        subprocess.run(self.start, env=self.environment, check=True, capture_output=True, timeout=30)
        self.addCleanup(lambda: os.kill(int((self.folder / "nginx.pid").read_text()), 15))

    def token(self, seconds=600):
        ran = subprocess.run([str(ADAPTER), "token", str(seconds)], env=self.environment, check=True, capture_output=True, text=True)
        return ran.stdout.strip()

    def ask(self, token, path="/v1/messages", body=b"{}", method="POST"):
        headers = {"authorization": f"Bearer {token}", "x-api-key": "synthetic-other-key"}
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", body, headers, method=method)
        try:
            return urllib.request.urlopen(request, timeout=30)
        except urllib.error.HTTPError as error:
            return error

    def refusal(self, *arguments, **settings):
        response = self.ask(*arguments, **settings)
        with response:
            body = response.read()
        return response.status, body.decode()

    def test_a_request_gets_the_key_and_its_answer_comes_as_it_is_sent(self):
        self.run_adapter()
        with self.ask(self.token(), "/v1/messages?beta=true") as response:
            # The provider still waits, so the first part came before the answer ended.
            first = response.read1(100)
            self.more.set()
            rest = response.read()
        self.assertEqual(first, b"data: first\n\n")
        self.assertEqual(rest, "data: Привет 🙂\n\n".encode())
        self.assertEqual(self.waited, [True])
        self.assertEqual(self.received, [("/inference/go/anthropic/v1/messages?beta=true", f"Bearer {KEY}", None)])
        # Only the user who started it can read the key.
        self.assertEqual(self.folder.stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.folder / "nginx.conf").stat().st_mode & 0o777, 0o600)

    def test_the_other_paths_of_the_clients_and_a_long_conversation_pass(self):
        self.more.set()
        self.environment["ADAPTER_MOST_REQUESTS"] = "10"
        self.run_adapter()
        token = self.token()
        # Claude Code counts tokens, and omp asks in the form that the model has and for the models that there are.
        asked = ["/v1/messages/count_tokens", "/v1/chat/completions", "/v1/responses"]
        for path in asked:
            self.assertEqual(self.refusal(token, path)[0], 200, path)
        status, models = self.refusal(token, "/v1/models", body=None, method="GET")
        self.assertEqual((status, models), (200, '{"data": []}'))
        self.assertEqual(self.refusal(token, body=b"x" * (8 * 1024 * 1024))[0], 200)
        self.assertEqual([path for path, *_ in self.received],
                         [f"/inference/go/anthropic{path}" for path in (*asked, "/v1/models", "/v1/messages")])
        self.assertEqual({key for _, key, _ in self.received}, {f"Bearer {KEY}"})

    def test_what_it_refuses_never_reaches_the_provider(self):
        self.run_adapter()
        token = self.token()
        large = b"x" * (33 * 1024 * 1024)
        cases = [
            ("no token", ("",), {}, 401, "missing or wrong"),
            ("a wrong token", ("A" * 22 + token[22:],), {}, 401, "missing or wrong"),
            ("the key instead of a token", (KEY,), {}, 401, "missing or wrong"),
            ("an expired token", (self.token(-10),), {}, 401, "expired"),
            ("an expired token with a later end", (self.token(-10).split(".")[0] + ".9999999999",), {}, 401, "missing or wrong"),
            ("another path", (token, "/v1/files"), {}, 404, "not passed on"),
            ("a path that leaves the allowed one", (token, "/v1/messages/%2e%2e/files"), {}, 404, "not passed on"),
            ("a request for the models that changes something", (token, "/v1/models"), {}, 403, ""),
            ("another method", (token,), {"method": "PUT"}, 403, ""),
        ]
        for what, arguments, settings, status, message in cases:
            with self.subTest(what):
                got, body = self.refusal(*arguments, **settings)
                self.assertEqual(got, status, body)
                self.assertIn(message, body)
        with self.subTest("a request that is too large"):
            # The adapter may close the connection before all of it is sent.
            try:
                self.assertEqual(self.refusal(token, body=large)[0], 413)
            except (BrokenPipeError, ConnectionResetError, urllib.error.URLError):
                pass
        self.assertEqual(self.received, [])

    def test_a_run_has_a_budget_of_requests_and_its_logs_have_no_secrets(self):
        self.more.set()
        self.run_adapter()
        token = self.token()
        # Both paths count.
        paths = ["/v1/messages", "/v1/messages/count_tokens"] * 3
        statuses = [self.refusal(token, path)[0] for path in paths]
        self.assertEqual(statuses, [200, 200, 200, 403, 403, 403])
        self.assertEqual(len(self.received), 3)
        logs = "".join(path.read_text() for path in self.folder.glob("*.log"))
        self.assertIn("/v1/messages", logs)
        for secret in (KEY, SECRET, token):
            self.assertNotIn(secret, logs)

    def test_a_key_that_would_change_the_configuration_is_refused_without_showing_it(self):
        key = 'synthetic"; return 200 $host; #'
        ran = subprocess.run(self.start, env=self.environment | {"ADAPTER_KEY": key}, capture_output=True, text=True, timeout=30)
        self.assertNotEqual(ran.returncode, 0)
        self.assertNotIn("synthetic", ran.stdout + ran.stderr)
        self.assertFalse((self.folder / "nginx.conf").exists())


if __name__ == "__main__":
    unittest.main()
