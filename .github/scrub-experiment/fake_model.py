"""A model endpoint on this machine: checks for a synthetic token and asks for one tool call after the other."""
import json, sys, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

def serve(token, calls, seen):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *arguments):
            pass

        def answer(self, status, body, kind="application/json"):
            self.send_response(status)
            self.send_header("content-type", kind)
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["content-length"])))
            authorized = self.headers.get("authorization") == f"Bearer {token}"
            seen.setdefault("authorized", []).append(authorized)
            if not authorized:
                return self.answer(401, b'{"type":"error","error":{"type":"authentication_error","message":"no"}}')
            if "count_tokens" in self.path:
                return self.answer(200, b'{"input_tokens":1}')
            results = [block for message in request["messages"] if isinstance(message["content"], list)
                       for block in message["content"] if block.get("type") == "tool_result"]
            seen["results"] = results
            if len(results) < len(calls):
                name, arguments = calls[len(results)]
                block = {"type": "tool_use", "id": f"toolu_{len(results)}", "name": name, "input": {}}
                delta = {"type": "input_json_delta", "partial_json": json.dumps(arguments)}
                stop = "tool_use"
            else:
                block, delta, stop = {"type": "text", "text": ""}, {"type": "text_delta", "text": "done"}, "end_turn"
            usage = {"input_tokens": 1, "output_tokens": 1}
            events = [
                {"type": "message_start", "message": {"id": f"msg_{len(results)}", "type": "message", "role": "assistant",
                    "model": request["model"], "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}},
                {"type": "content_block_start", "index": 0, "content_block": block},
                {"type": "content_block_delta", "index": 0, "delta": delta},
                {"type": "content_block_stop", "index": 0},
                {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": usage},
                {"type": "message_stop"},
            ]
            body = "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events)
            self.answer(200, body.encode(), "text/event-stream")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server
