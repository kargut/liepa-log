"""Talks to the spike server by hand, with no MCP client.

It starts target/release/mcp-hello(.exe) once for every exchange, sends
JSON-RPC lines on stdin and stores what comes back on stdout, with what was
sent, in exchange.txt beside this file.

    python exchange.py            the exchanges, into exchange.txt
    python exchange.py --timing   time from start to the first answer, 20 runs

Build the server first: cargo build --release
"""

import json
import queue
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXE = HERE / "target" / "release" / ("mcp-hello.exe" if sys.platform == "win32" else "mcp-hello")
OUT = HERE / "exchange.txt"

NEW = "2026-07-28"
OLD = "2025-11-25"
NOWHERE = "1999-01-01"
CLIENT = {"name": "exchange.py", "version": "0.0.0"}


def meta(revision=NEW):
    """What a 2026-07-28 request carries in params._meta."""
    return {
        "io.modelcontextprotocol/protocolVersion": revision,
        "io.modelcontextprotocol/clientInfo": CLIENT,
        "io.modelcontextprotocol/clientCapabilities": {},
    }


def request(id_, method, params=None):
    message = {"jsonrpc": "2.0", "id": id_, "method": method}
    if params is not None:
        message["params"] = params
    return message


def new_request(id_, method, params=None, revision=NEW):
    """A request the 2026-07-28 way: the revision rides in _meta."""
    params = dict(params or {})
    params["_meta"] = meta(revision)
    return request(id_, method, params)


def initialize(id_, revision=OLD):
    """The handshake of the older revisions."""
    return request(id_, "initialize", {"protocolVersion": revision, "capabilities": {}, "clientInfo": CLIENT})


INITIALIZED = {"jsonrpc": "2.0", "method": "notifications/initialized"}
CLOSE = object()  # close stdin here


class Server:
    def __init__(self):
        self.started = time.perf_counter()
        self.process = subprocess.Popen(
            [str(EXE)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=HERE
        )
        self.stdout = queue.Queue()
        self.stderr_lines = 0
        threading.Thread(target=self._read_stdout, daemon=True).start()
        threading.Thread(target=self._read_stderr, daemon=True).start()

    def _read_stdout(self):
        for line in self.process.stdout:
            self.stdout.put((time.perf_counter(), line))
        self.stdout.put((time.perf_counter(), None))

    def _read_stderr(self):
        for _ in self.process.stderr:
            self.stderr_lines += 1

    def send(self, line: bytes):
        self.process.stdin.write(line + b"\n")
        self.process.stdin.flush()

    def read(self, timeout):
        """One line of stdout, or None after the timeout or at the end."""
        try:
            return self.stdout.get(timeout=timeout)
        except queue.Empty:
            return (time.perf_counter(), None)

    def close(self):
        self.process.stdin.close()


def run(title, steps, out):
    """Runs one exchange: a list of messages, raw byte lines and CLOSE."""
    out.append("")
    out.append("=" * 78)
    out.append(title)
    out.append("=" * 78)
    server = Server()
    received = []
    closed = False

    def take(timeout):
        _, line = server.read(timeout)
        if line is None:
            return False
        text = line.decode("utf-8", errors="replace").rstrip("\r\n")
        received.append(text)
        out.append(f"<<< {text}")
        return True

    for step in steps:
        if step is CLOSE:
            out.append("--- stdin closed")
            server.close()
            closed = True
            continue
        if isinstance(step, bytes):
            raw, waits_for_answer = step, True
        else:
            raw, waits_for_answer = json.dumps(step, separators=(",", ":")).encode(), "id" in step
        out.append(f">>> {raw.decode('utf-8', errors='replace')}")
        server.send(raw)
        # A request gets up to 3 seconds for its answer. A notification gets
        # half a second, to catch an answer that should not come.
        if not take(3.0 if waits_for_answer else 0.5):
            out.append("    (no answer)" if waits_for_answer else "    (no answer, as a notification should get)")

    if not closed:
        out.append("--- stdin closed")
        server.close()
    try:
        code = server.process.wait(timeout=5)
        ended = f"the process ended by itself, exit code {code}"
    except subprocess.TimeoutExpired:
        server.process.kill()
        ended = "THE PROCESS DID NOT END within 5 seconds of stdin closing; killed"
    while take(0.2):
        pass

    def is_json_rpc(text):
        try:
            return json.loads(text).get("jsonrpc") == "2.0"
        except (ValueError, AttributeError):
            return False

    stray = [text for text in received if not is_json_rpc(text)]
    out.append(f"--- {ended}")
    out.append(
        f"--- stdout: {len(received)} lines, {len(stray)} that are not JSON-RPC. stderr: {server.stderr_lines} lines"
    )


CALL_VERSION = {"name": "version", "arguments": {}}


def exchanges():
    out = [
        "Exchanges with spikes/mcp-hello, written by exchange.py.",
        ">>> is a line sent on stdin. <<< is a line that came back on stdout.",
        "Each exchange is a new process.",
    ]

    run(
        "1. The 2026-07-28 way: no handshake",
        [
            new_request(1, "server/discover"),
            new_request(2, "tools/list"),
            new_request(3, "tools/call", CALL_VERSION),
        ],
        out,
    )
    run(
        "2. The older way: initialize with 2025-11-25",
        [
            initialize(1),
            INITIALIZED,
            request(2, "tools/list"),
            request(3, "tools/call", CALL_VERSION),
        ],
        out,
    )
    run(
        "3a. A revision that does not exist, the 2026-07-28 way, then a good request",
        [
            new_request(1, "tools/list", revision=NOWHERE),
            new_request(2, "server/discover", revision=NOWHERE),
            new_request(3, "tools/list"),
        ],
        out,
    )
    run(
        "3b. A revision that does not exist, in initialize",
        [
            initialize(1, revision=NOWHERE),
            INITIALIZED,
            request(2, "tools/list"),
        ],
        out,
    )
    run(
        "3c. initialize that asks for 2026-07-28, which has no handshake",
        [
            initialize(1, revision=NEW),
            INITIALIZED,
            request(2, "tools/call", CALL_VERSION),
        ],
        out,
    )
    run(
        "4a. A tool that does not exist, the 2026-07-28 way",
        [new_request(1, "tools/call", {"name": "no_such_tool", "arguments": {}})],
        out,
    )
    run(
        "4b. A tool that does not exist, after the older handshake",
        [initialize(1), INITIALIZED, request(2, "tools/call", {"name": "no_such_tool", "arguments": {}})],
        out,
    )
    run(
        "5a. `version` with an argument it does not have, the 2026-07-28 way",
        [new_request(1, "tools/call", {"name": "version", "arguments": {"file": "app.log"}})],
        out,
    )
    run(
        "5b. `version` with an argument it does not have, after the older handshake",
        [initialize(1), INITIALIZED, request(2, "tools/call", {"name": "version", "arguments": {"file": "app.log"}})],
        out,
    )
    run(
        "6a. A line that is not JSON, as the first line, then a good request",
        [b"this is not JSON", new_request(1, "tools/call", CALL_VERSION)],
        out,
    )
    run(
        "6b. A line that is not JSON, in the middle of a session",
        [
            new_request(1, "tools/list"),
            b"this is not JSON",
            b'{"jsonrpc":"2.0","id":2,"method":',
            new_request(3, "tools/call", CALL_VERSION),
        ],
        out,
    )
    run("7a. stdin closed while the server waits for its first request", [CLOSE], out)
    run(
        "7b. stdin closed while the server waits, after a 2026-07-28 request",
        [new_request(1, "tools/call", CALL_VERSION), CLOSE],
        out,
    )
    run(
        "7c. stdin closed while the server waits, after the older handshake",
        [initialize(1), INITIALIZED, CLOSE],
        out,
    )

    # Not asked for, and cheap: what a client that does half of it gets.
    run(
        "8a. Extra: a request with no handshake before it and no _meta",
        [request(1, "tools/list"), request(2, "tools/call", CALL_VERSION)],
        out,
    )
    run(
        "8b. Extra: the 2026-07-28 way without the client capabilities in _meta",
        [request(1, "tools/list", {"_meta": {"io.modelcontextprotocol/protocolVersion": NEW}})],
        out,
    )
    run(
        "8c. Extra: ping, which 2026-07-28 removed, both ways",
        [new_request(1, "ping"), new_request(2, "tools/list")],
        out,
    )
    run(
        "8d. Extra: ping after the older handshake",
        [initialize(1), INITIALIZED, request(2, "ping")],
        out,
    )
    run(
        "8e. Extra: a 2026-07-28 request inside a session that began with the older handshake",
        [initialize(1), INITIALIZED, new_request(2, "tools/call", CALL_VERSION)],
        out,
    )
    run(
        "8f. Extra: a method that does not exist",
        [new_request(1, "no/such/method")],
        out,
    )

    OUT.write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {OUT}")


def timing(runs=20):
    """Milliseconds from starting the process to its first answer."""
    for name, first in (
        ("2026-07-28, tools/call first", new_request(1, "tools/call", CALL_VERSION)),
        ("2025-11-25, initialize first", initialize(1)),
    ):
        raw = json.dumps(first, separators=(",", ":")).encode()
        times = []
        for _ in range(runs):
            server = Server()
            server.send(raw)
            at, line = server.read(5.0)
            if line is None:
                raise SystemExit("no answer")
            times.append((at - server.started) * 1000)
            server.close()
            server.process.wait(timeout=5)
        print(
            f"{name}: min {min(times):.1f} ms, median {statistics.median(times):.1f} ms, "
            f"max {max(times):.1f} ms, {runs} runs"
        )


if __name__ == "__main__":
    if not EXE.exists():
        raise SystemExit(f"{EXE} is missing. Run: cargo build --release")
    if "--timing" in sys.argv:
        timing()
    else:
        exchanges()
