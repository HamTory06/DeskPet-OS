"""Check the interactive launcher with disposable credentials in a private PTY."""
import os
from pathlib import Path
import pty
import re
import select
import signal
import sys
import tempfile
import time


def need(test, detail):
    if not test:
        raise RuntimeError(detail)


def invoke(home, node, entry, action, expect):
    pid, terminal = pty.fork()
    if pid == 0:
        os.execve(node, [str(node), "--no-warnings", str(entry), action],
                  {"HOME": home, "XDG_STATE_HOME": home, "TMPDIR": home,
                   "TERM": "xterm-256color", "LANG": "C.UTF-8", "DESKPET_OPENBOT_PORT": "16485"})
    trace = b""
    exited = False
    deadline = time.monotonic() + 25

    def until(marker):
        nonlocal trace
        while marker not in trace:
            need(time.monotonic() < deadline and len(trace) < 20480, "terminal waiting")
            if select.select([terminal], [], [], .2)[0]:
                block = os.read(terminal, 4096)
                need(block, "terminal closed")
                trace += block

    try:
        if action == "start":
            until(b"Ollama")
            os.write(terminal, b"1\n")
            until(b"model ID")
            os.write(terminal, b"fixture\n")
        until(b"\x1b[?1049h")
        until(b"Press Enter")
        written = (Path(home) / "deskpet-openbot/engine.token").read_bytes().strip()
        need(re.fullmatch(rb"[A-Za-z0-9_-]{43}", written), "expected a random token")
        if expect is not None:
            need(written == expect, "pairing token changed")
        os.write(terminal, b"\n")
        until(b"\x1b[?1049l")
        if action == "start":
            until(b"MOMO_ENGINE_READY")
            os.kill(pid, signal.SIGTERM)
        prefix, inside = trace.split(b"\x1b[?1049h", 1)
        shown, suffix = inside.split(b"\x1b[?1049l", 1)
        need(written in shown and written not in prefix + suffix, "pairing isolation")
        for _ in range(120):
            child, rc = os.waitpid(pid, os.WNOHANG)
            if child:
                exited = True
                need(os.waitstatus_to_exitcode(rc) == 0, "unexpected exit")
                break
            time.sleep(.05)
        need(exited, "launcher did not exit")
        return written
    finally:
        if not exited:
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
        os.close(terminal)


if __name__ == "__main__":
    need(sys.platform == "linux" and os.getuid() != 0 and not sys.stdin.isatty(), "isolated Linux fixture only")
    binary, worker = map(lambda name: Path(name).resolve(), sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="momo-launcher-") as home:
        value = invoke(home, binary, worker / "launch.mjs", "start", None)
        invoke(home, binary, worker / "launch.mjs", "code", value)
    print("PASS local launcher, synthetic setup and private pairing code redisplay via alternate terminal")
