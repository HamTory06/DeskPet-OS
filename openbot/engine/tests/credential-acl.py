"""One-shot synthetic systemd credentials. Run only through credential-acl.sh."""
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import struct
import subprocess
import sys
import time


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def synthetic_acl(path, uid, owner, granted):
    # Linux POSIX ACL v2. Grant only the named non-root uid. The mask is
    # visible in stat's group bits, but the actual owning group gets nothing.
    entries = [(1, owner, 0xffffffff), (2, granted, uid), (4, 0, 0xffffffff),
               (16, granted, 0xffffffff), (32, 0, 0xffffffff)]
    value = struct.pack("<I", 2) + b"".join(struct.pack("<HHI", *entry) for entry in entries)
    os.setxattr(path, "system.posix_acl_access", value)


def command(*args):
    return subprocess.check_output(args, text=True, stdin=subprocess.DEVNULL).strip()


def fixture(case, uid, gid):
    require(os.geteuid() == 0 and uid >= 1000 and gid >= 1000, "separate account required")
    require(case in ("accepted", "write", "others", "hardlink", "symlink", "directory", "unreadable", "group"),
            "unknown case")
    for name in ("mnt", "net"):
        require(os.readlink("/proc/self/ns/" + name) != os.readlink("/proc/1/ns/" + name), "private namespace required")
    require(command("/usr/bin/findmnt", "-nro", "PROPAGATION", "/") == "private", "private mounts required")
    # Overlay the namespace's /run before touching any service path. Existing
    # runtime files and other namespaces stay untouched and invisible here.
    command("/usr/bin/mount", "-t", "tmpfs", "-o", "size=8m,mode=0755,nosuid,nodev,noexec", "deskpet-openbot-acl-fixture", "/run")
    directory_fd = os.open("/run", os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        mount_id, = [row.split()[1] for row in Path(f"/proc/self/fdinfo/{directory_fd}").read_text().splitlines()
                     if row.startswith("mnt_id:")]
        entry, = [row.split() for row in Path("/proc/self/mountinfo").read_text().splitlines()
                  if row.split()[0] == mount_id]
        separator = entry.index("-")
        require(entry[4] == "/run" and entry[separator + 1:separator + 3] == ["tmpfs", "deskpet-openbot-acl-fixture"]
                and not any(v.startswith(("shared:", "master:")) for v in entry[6:separator]),
                "private tmpfs mount required")
    finally:
        os.close(directory_fd)
    require(not list(Path("/run").iterdir()), "empty /run required")
    require(all(r.strip().startswith("lo:") for r in Path("/proc/net/dev").read_text().splitlines()[2:]),
            "empty private network required")
    os.umask(0o077)
    directory = Path("/run/credentials/deskpet-openbot.service")
    directory.mkdir(parents=True)
    directory.parent.chmod(0o755)
    synthetic_acl(directory, uid, 5, 5)
    file = directory / "engine.token"
    secret = secrets.token_urlsafe(39)
    file.write_bytes(secret.encode("ascii") + b"\r\n")
    synthetic_acl(file, uid, 4, 4)
    st = file.stat()
    require(st.st_uid == st.st_gid == 0 and st.st_nlink == 1 and st.st_mode & 0o7777 == 0o440
            and st.st_size == 54, "expected root:root ACL credential")
    if case == "write":
        file.chmod(0o640)
    elif case == "others":
        file.chmod(0o444)
    elif case == "hardlink":
        os.link(file, directory / "alias")
    elif case == "symlink":
        file.rename(directory / "real")
        file.symlink_to("real")
    elif case == "directory":
        synthetic_acl(directory, uid, 5, 7)
    elif case == "unreadable":
        file.chmod(0o400)
    elif case == "group":
        os.chown(file, 0, gid)
    listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    addr = "/run/deskpet-openbot.sock"
    listener.bind(addr)
    listener.listen(4)
    synthetic_acl(addr, uid, 6, 6)
    require(listener.fileno() == 3, "inherited socket expected at fd3")
    # Drop privileges permanently in this test process. No account changes.
    os.setgroups([])
    os.setresgid(gid, gid, gid)
    os.setresuid(uid, uid, uid)
    require(os.getuid() == os.geteuid() == uid and not os.getgroups()
            and "CapEff:\t0000000000000000" in Path("/proc/self/status").read_text(), "drop privilege")
    return listener, directory, file, secret


def start(listener, directory, file, patch=None):
    env = {"DESKPET_OPENBOT_APPLIANCE": "1", "LISTEN_FDS": "1", "CREDENTIALS_DIRECTORY": str(directory),
           "DESKPET_OPENBOT_TOKEN_FILE": str(file), "HOME": "/nonexistent"}
    env.update(patch or {})
    pid = os.fork()
    if not pid:
        try:
            env["LISTEN_PID"] = str(os.getpid())
            listener.set_inheritable(True)
            os.execve(node, [str(node), "--no-warnings", str(worker / "server.mjs")], env)
        finally:
            os._exit(127)
    return pid


def wait(pid, timeout=10):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        child, status = os.waitpid(pid, os.WNOHANG)
        if child:
            return os.waitstatus_to_exitcode(status)
        time.sleep(.08)
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)
    raise RuntimeError("unexpectedly running worker")


if __name__ == "__main__":
    require(sys.flags.isolated and sys.flags.no_site and len(sys.argv) == 6, "isolated Python interpreter required")
    node, worker = Path(sys.argv[1]), Path(sys.argv[2])
    case = sys.argv[3]
    listener, directory, file, token = fixture(case, int(sys.argv[4]), int(sys.argv[5]))
    if case == "accepted":
        require(file.read_bytes() == token.encode("ascii") + b"\r\n", "missing named ACL access")
        for patch in [{"CREDENTIALS_DIRECTORY": ""}, {"CREDENTIALS_DIRECTORY": "/run/credentials/other.service"},
                      {"DESKPET_OPENBOT_TOKEN_FILE": str(directory) + "/./engine.token"}]:
            require(wait(start(listener, directory, file, patch)) == 1, "noncanonical path accepted")
        # The same ACL-readable root file must never qualify as a private standalone credential.
        env = {"DESKPET_OPENBOT_TOKEN_FILE": str(file), "DESKPET_OPENBOT_MODEL": "fixture"}
        proc = subprocess.run([node, "--no-warnings", worker / "server.mjs"], env=env,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=10)
        require(proc.returncode == 1, "standalone worker accepted systemd ACL")
        pid = start(listener, directory, file)
        try:
            client = HTTPConnection("127.0.0.1:4215", timeout=18)
            client.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            client.sock.settimeout(18)
            client.sock.connect("/run/deskpet-openbot.sock")
            client.request("GET", "/capabilities", headers={"x-openbot-agent-token": token})
            reply = client.getresponse()
            require(reply.status == 200 and json.loads(reply.read())["momo"] == {"version": 1, "model": "qwen3-momo"},
                    "ACL credential not accepted")
            client.close()
        finally:
            os.kill(pid, signal.SIGTERM)
            require(wait(pid) == 0, "worker shutdown")
        print("PASS root:root 0440, 54 bytes, named read ACL, inherited AF_UNIX, HTTP 200, four guard checks")
    else:
        require(wait(start(listener, directory, file)) == 1, "unexpected credential accepted")
        print("PASS credential rejected", case)
    listener.close()
