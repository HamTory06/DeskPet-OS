"""Run via appliance.sh only. No external listener, model, or systemd instance."""
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import socketserver
import sys
import threading
import time
from uuid import uuid4


def require(condition, why):
    if not condition:
        raise RuntimeError(why)


def isolated():
    require(sys.platform == "linux" and os.getuid() != 0, "unprivileged Linux user required")
    runtime = Path("/run")
    require(os.path.ismount(runtime) and not list(runtime.iterdir())
            and runtime.stat().st_uid == os.getuid() and not runtime.stat().st_mode & 0o077,
            "a fresh private tmpfs is required")
    require(all(os.readlink("/proc/self/ns/" + name) != os.environ["OUTER_NS_" + name.upper()]
                for name in ("mnt", "net", "user")), "isolated namespaces required")
    require("CapEff:\t0000000000000000" in Path("/proc/self/status").read_text(), "drop all capabilities")
    require(all(row.strip().startswith("lo:") for row in Path("/proc/net/dev").read_text().splitlines()[2:]),
            "test guest has a network interface")


def no_tcp():
    for name in ("tcp", "tcp6"):
        listing = Path("/proc/self/net") / name
        if listing.exists():
            require(not listing.read_text().splitlines()[1:], "unexpected TCP socket")


isolated()
NODE, ROOT = map(Path, sys.argv[1:3])
TOKEN = secrets.token_urlsafe(32)
CREDS = Path("/run/credentials/deskpet-openbot.service")
CREDS.mkdir(mode=0o700, parents=True)
KEY = CREDS / "engine.token"
KEY.write_text(TOKEN + "\n", encoding="ascii")
KEY.chmod(0o400)
ADDRESS = "/run/deskpet-openbot.sock"
MODEL = "/run/deskpet-model/model.sock"
Path(MODEL).parent.mkdir(mode=0o700)
LOG = "/run/worker.log"
listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
listener.bind(ADDRESS)
listener.listen(8)
listener.set_inheritable(False)
other = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
other.bind("/run/other.sock")
other.listen(1)


def launch(fd, patch=None):
    pid = os.fork()
    if pid:
        return pid
    try:
        out = os.open(LOG, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
        os.dup2(out, 1)
        os.dup2(out, 2)
        if fd != 3:
            os.dup2(fd, 3)
        os.set_inheritable(3, True)
        env = {"LISTEN_PID": str(os.getpid()), "LISTEN_FDS": "1",
               "DESKPET_OPENBOT_APPLIANCE": "1", "DESKPET_OPENBOT_TOKEN_FILE": str(KEY),
               "CREDENTIALS_DIRECTORY": str(CREDS), "HOME": "/run", "TMPDIR": "/run"}
        env.update(patch or {})
        os.execve(NODE, [str(NODE), "--no-warnings", str(ROOT / "server.mjs")], env)
    finally:
        os._exit(127)


def wait(pid, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        got, status = os.waitpid(pid, os.WNOHANG)
        if got:
            return os.waitstatus_to_exitcode(status)
        time.sleep(.08)
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)
    raise RuntimeError("worker deadline")


def rejected(fd, patch):
    require(wait(launch(fd, patch), 12) == 1, "a bad launch was admitted")
    no_tcp()


for bad in ({"LISTEN_PID": "1"}, {"LISTEN_FDS": "2"}, {"DESKPET_OPENBOT_APPLIANCE": "0"},
            {"DESKPET_OPENBOT_BASE_URL": "http://127.0.0.1:1234/v1"},
            {"DESKPET_OPENBOT_PORT": "4215"}, {"DESKPET_OPENBOT_MODEL": "other"},
            {"DESKPET_OPENBOT_API_KEY": "fixture-refused"}):
    rejected(listener.fileno(), bad)
rejected(other.fileno(), {})
with KEY.open("rb") as ordinary:
    rejected(ordinary.fileno(), {})
KEY.chmod(0o644)
rejected(listener.fileno(), {})
KEY.chmod(0o400)
print("PASS 10 fail-closed socket, credential, model and route checks")

count = {"health": 0, "inference": 0}


class Model(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        require(self.path == "/health" and "authorization" not in self.headers, "wrong readiness request")
        count["health"] += 1
        self.send_response(503 if count["health"] == 1 else 200)
        self.end_headers()

    def do_POST(self):
        require(self.path == "/v1/chat/completions" and "authorization" not in self.headers,
                "wrong model request")
        body = self.rfile.read(int(self.headers["content-length"]))
        require(TOKEN.encode() not in body, "credential leaked")
        data = json.loads(body)
        require(data["model"] == "qwen3-momo" and data["stream"], "wrong local model")
        count["inference"] += 1
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        for delta, finish in (({"role": "assistant"}, None), ({"content": "Offline fixture"}, None), ({}, "stop")):
            message = {"model": "qwen3-momo", "object": "chat.completion.chunk",
                       "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            self.wfile.write(b"data: " + json.dumps(message).encode() + b"\n\n")
        self.wfile.write(b"data: [DONE]\n\n")


class LocalClient(HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(ADDRESS)


def call(path, body=None, authorized=True, host="127.0.0.1:4215"):
    c = LocalClient(host, timeout=110)
    headers = {"host": host, "content-type": "application/json"}
    if authorized:
        headers["x-openbot-agent-token"] = TOKEN
    c.request("POST" if body else "GET", path, json.dumps(body) if body else None, headers)
    res = c.getresponse()
    raw = res.read().decode()
    c.close()
    require(TOKEN not in raw, "credential in response")
    return res.status, raw


pid = launch(listener.fileno())
closed = False
with socketserver.UnixStreamServer(MODEL, Model) as fixture:
    thread = threading.Thread(target=fixture.serve_forever, daemon=True)
    thread.start()
    try:
        code, _ = call("/capabilities", authorized=False)
        require(code == 401, "credential validation")
        code, caps = call("/capabilities", host="localhost")
        require(code == 200 and json.loads(caps)["momo"] == {"model": "qwen3-momo", "version": 1},
                "capability contract")
        require(count["health"] == 0, "model should still be asleep")
        data = {"threadId": str(uuid4()), "runId": str(uuid4()), "state": {}, "tools": [], "context": [],
                "messages": [{"id": "m-0", "role": "user", "content": "Local fixture"}],
                "forwardedProps": {"language": "ko", "openbotModel": {"model": "auto"}}}
        code, result = call("/", data)
        events = [json.loads(line[len("data:"):]) for line in result.splitlines() if line.startswith("data:")]
        require(code == 200 and events[-1]["type"] == "RUN_FINISHED"
                and any(v.get("delta") == "Offline fixture" for v in events), "model stream")
        require(count == {"health": 2, "inference": 1}, "one deliberate 503 and one inference required")
        no_tcp()
        require(TOKEN not in Path(LOG).read_text(), "credential in output")
        print("PASS fd 3 Unix listener, no TCP, lazy readiness 503->200, one inference, AG-UI result")
        if "--idle" in sys.argv:
            began = time.monotonic()
            code = wait(pid, 200)
            closed = True
            elapsed = time.monotonic() - began
            require(code == 0 and 178 <= elapsed <= 194 and Path(ADDRESS).is_socket(), "idle shutdown")
            print("PASS idle release", round(elapsed, 1), "seconds")
    finally:
        if not closed:
            try:
                os.kill(pid, signal.SIGTERM)
                require(wait(pid, 10) == 0, "shutdown")
            except ProcessLookupError:
                pass
        fixture.shutdown()
        thread.join(timeout=3)
listener.close()
other.close()
