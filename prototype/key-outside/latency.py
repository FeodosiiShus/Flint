"""Times requests to the provider, direct and through the adapter, in turns.

Usage: DIRECT_TOKEN=... ADAPTER_TOKEN=... latency.py <direct url> <adapter url> <CA file> <how many> <result file>
"""
import http.client
import json
import os
import ssl
import statistics
import sys
import time
from urllib.parse import urlsplit

direct, adapter, ca, count, result = sys.argv[1:]
context = ssl.create_default_context(cafile=ca)


def connect(url):
    parts = urlsplit(url)
    if parts.scheme == "https":
        return http.client.HTTPSConnection(parts.hostname, parts.port, context=context), parts.path
    return http.client.HTTPConnection(parts.hostname, parts.port), parts.path


def ask(connection, path, token, size):
    body = json.dumps({"model": "muse-ember-1.1", "stream": True, "messages": [{"role": "user", "content": "x" * size}]})
    start = time.perf_counter()
    connection.request("POST", path + "/v1/messages", body, {"authorization": "Bearer " + token, "content-type": "application/json"})
    response = connection.getresponse()
    response.read(1)
    first = time.perf_counter()
    response.read()
    assert response.status == 200, response.status
    return (first - start) * 1000, (time.perf_counter() - start) * 1000


ways = {"direct": (direct, os.environ["DIRECT_TOKEN"]), "adapter": (adapter, os.environ["ADAPTER_TOKEN"])}
measured = {}
# A new connection for each request, and one that stays open, as Claude Code's does.
for connection_kind in ("new connection", "open connection"):
    # 1 kB and 500 kB, a session late in its work.
    for size in (1_000, 500_000):
        kept = {name: connect(url) for name, (url, _) in ways.items()}
        times = {name: [] for name in ways}
        for number in range(int(count) + 5):
            for name in (("direct", "adapter") if number % 2 else ("adapter", "direct")):
                url, token = ways[name]
                connection, path = kept[name] if connection_kind == "open connection" else connect(url)
                taken = ask(connection, path, token, size)
                if number >= 5:
                    times[name].append(taken)
        for name, values in times.items():
            for index, moment in enumerate(("first byte", "whole answer")):
                column = sorted(value[index] for value in values)
                quarters = statistics.quantiles(column, n=4)
                measured[f"{connection_kind}, {size // 1000} kB, {moment}, {name}"] = {
                    "median": round(statistics.median(column), 3), "p25": round(quarters[0], 3),
                    "p75": round(quarters[2], 3), "p95": round(column[int(len(column) * 0.95)], 3), "n": len(column)}
for name, numbers in measured.items():
    print(name, numbers)
with open(result, "w") as file:
    json.dump(measured, file)
