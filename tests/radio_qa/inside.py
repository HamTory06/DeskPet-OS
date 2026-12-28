"""In-guest functional QA on an isolated pair of synthetic radios only."""
from __future__ import annotations

import contextlib
import ipaddress
import json
import os
from pathlib import Path
import pwd
import re
import secrets
import select
import socket
import stat
import struct
import subprocess
import sys
import time

BASE = Path("/var/lib/momo-radio-qa")
NET = "momo-lab"
NS = ("ip", "netns", "exec", NET)
RADIOS = Path("/sys/class/ieee80211")
PROFILES = Path("/etc/NetworkManager/system-connections")
START = time.monotonic()
NOW = time.monotonic


class CheckFailed(Exception):
    pass


def require(ok, label):
    if not ok:
        raise CheckFailed(label)


def emit(event, **measurements):
    print("RADIO_EVENT", json.dumps(dict(event=event, t=round(NOW()-START, 2), **measurements),
                                    ensure_ascii=True, sort_keys=True), flush=True)


def run(*args, optional=False):
    """CLI output and arguments stay private, including on a failed command."""
    r = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                       env={**os.environ, "LC_ALL":"C.UTF-8"}, timeout=12)
    if r.returncode:
        if optional:
            return ""
        raise CheckFailed("command_" + Path(args[0]).name + "_" + str(r.returncode))
    return r.stdout.decode("utf-8", "replace").strip()


def wait(test, seconds, why):
    start = NOW()
    while not test():
        if NOW()-start > seconds:
            raise CheckFailed(why)
        time.sleep(.75)
    return round(NOW()-start, 2)


def panel_request(op, body=None):
    """Same private newline JSON protocol as the native panel. No app import."""
    message = {"op": op}
    if body is not None:
        message["body"] = body
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as channel:
        channel.settimeout(52 if body else 8)
        channel.connect("/run/deskpet-session/momo.sock")
        peer = channel.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
        require(struct.unpack("3i", peer)[1] == pwd.getpwnam("deskpet").pw_uid, "service_peer")
        channel.sendall(json.dumps(message, ensure_ascii=False).encode("utf8")+b"\n")
        with channel.makefile("rb") as stream:
            data = stream.readline(1048577)
    require(len(data) <= 1048576 and data.endswith(b"\n"), "service_frame")
    result = json.loads(data)
    require(isinstance(result, dict), "service_type")
    return result


def panel():
    """Talk to the unmodified service as its ordinary display account."""
    require(os.geteuid() == pwd.getpwnam("deskpet-display").pw_uid, "panel_uid")
    for line in sys.stdin:
        request = json.loads(line)
        op = request["op"]
        name = request.get("ssid")
        try:
            if op == "health":
                health = panel_request("health")
                answer = dict(ready=bool(health["ok"] and health["display"]), native=health.get("native")=="rust")
            elif op == "state":
                state = panel_request("state")
                ip = state.get("ip")
                leased = bool(ip and ipaddress.ip_address("198.51.100.20") <= ipaddress.ip_address(ip)
                              <= ipaddress.ip_address("198.51.100.25"))
                answer = dict(leased=leased, identity=state["wifi"] == name, online=bool(state["online"]),
                              closed=not ip and not state["wifi"] and not state["online"],
                              native=not state["simulator"] and state.get("native") == "rust")
            elif op == "nearby":
                rows = panel_request("action", {"action": "wifi_scan"}).get("networks", [])
                own = [r for r in rows if r["ssid"] == name]
                answer = dict(seen=bool(own), protected=bool(own and own[0]["secure"]))
            elif op == "join":
                result = panel_request("action", {"action": "wifi", "ssid": name, "password": request["key"]})
                answer = dict(join_ack=result.get("ok") is True)
            else:
                raise CheckFailed("unknown_panel_operation")
        except Exception:
            answer = dict(ready=False, failed=True)
        print(json.dumps(answer), flush=True)


@contextlib.contextmanager
def client():
    command = ["runuser", "-u", "deskpet-display", "--", "/usr/bin/python3", "-IB", __file__, "--panel"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          text=True, encoding="utf8") as child:
        def ask(op, **fields):
            child.stdin.write(json.dumps(dict(op=op, **fields))+"\n")
            child.stdin.flush()
            require(select.select([child.stdout], [], [], 60)[0], "panel_timeout")
            result = json.loads(child.stdout.readline())
            require(result.get("native", True), "wrong_session")
            return result
        try:
            yield ask
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=6)
            except subprocess.TimeoutExpired:
                child.terminate()


def child_proc(args):
    return subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL)


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(3)


def setup_pair():
    """Separate the AP and station inside the VM before creating an AP."""
    require(sorted(p.name for p in RADIOS.iterdir()) == ["phy0", "phy1"], "radio_count")
    for radio in ("phy0", "phy1"):
        link = (RADIOS/radio/"device"/"driver"/"module").resolve()
        require(link.name == "mac80211_hwsim", "virtual_only")
    require(set(os.listdir("/sys/class/net")) == {"lo", "hwsim0", "wlan0", "wlan1"}, "other_link")
    flags = int(Path("/sys/class/net/hwsim0/flags").read_text(), 16)
    require(not (flags & 1), "auxiliary_device_up")
    require((Path("/sys/class/net/wlan1/phy80211").resolve().name == "phy1"), "station_order")
    run("ip", "netns", "add", NET)
    run("iw", "phy", "phy1", "set", "netns", "name", NET)
    require(set(os.listdir("/sys/class/net")) == {"lo", "hwsim0", "wlan0"}, "AP_not_separate")
    run("ip", "-n", NET, "link", "set", "lo", "up")
    run("ip", "-n", NET, "addr", "add", "198.51.100.1/24", "dev", "wlan1")
    run("ip", "-n", NET, "link", "set", "wlan1", "up")
    require(not run("ip", "-n", NET, "route", "show", "default"), "AP_external_route")
    emit("isolated_station_and_AP", synthetic_radios=2, host_interfaces=0, upstream=False)


def new_ap():
    """Random test-only values, kept entirely inside the temporary overlay."""
    BASE.mkdir(mode=0o700)
    ssid = "Momo-"+secrets.token_hex(6)
    key = secrets.token_urlsafe(18)
    config = (f'network={{\n ssid="{ssid}"\n mode=2\n frequency=2412\n'
              f' proto=RSN\n key_mgmt=WPA-PSK\n pairwise=CCMP\n group=CCMP\n psk="{key}"\n}}\n')
    (BASE/"ap.conf").write_text(config)
    (BASE/"id").write_text(ssid)
    return ssid, key


def launch_ap():
    proc = child_proc([*NS, "wpa_supplicant", "-q", "-Dnl80211", "-i", "wlan1",
                       "-c", str(BASE/"ap.conf")])
    def active():
        require(proc.poll() is None, "AP_start_failed")
        return "type AP" in run(*NS, "iw", "dev", "wlan1", "info", optional=True)
    wait(active, 20, "AP_not_ready")
    return proc


def dhcp():
    return child_proc([*NS, "dnsmasq", "--keep-in-foreground", "--conf-file=/dev/null",
                       "--interface=wlan1", "--bind-interfaces", "--no-hosts", "--no-resolv", "--port=0",
                       "--dhcp-authoritative", "--dhcp-range=198.51.100.20,198.51.100.25,255.255.255.0,1h",
                       "--dhcp-option=option:router,198.51.100.1", "--dhcp-option=option:dns-server",
                       "--pid-file=/run/momo-lab-dhcp.pid", "--dhcp-leasefile=/run/momo-lab.leases"])


def station_connected(ask, ssid):
    state = ask("state", ssid=ssid)
    return all(state.get(n) for n in ("online", "identity", "leased"))


def nmcli_observation():
    """Retry the same lab-only list operation under the service UID without a PAM login."""
    require(os.geteuid() == 0 and Path("/sys/module/mac80211_hwsim").is_dir(), "not_fixture")
    require(set(os.listdir("/sys/class/net")) == {"lo", "hwsim0", "wlan0"}, "other_link")
    lab = (RADIOS/"phy0"/"device"/"driver"/"module").resolve()
    require(lab.name == "mac80211_hwsim", "wrong_driver")
    try:
        completed = subprocess.run(
            ["/usr/bin/nmcli", "-t", "-e", "yes", "-g", "SSID,SIGNAL,SECURITY",
             "device", "wifi", "list", "--rescan", "yes"],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            user="deskpet", group="deskpet-view", extra_groups=("deskpet","gpio","video","render"),
            env={"LC_ALL":"C.UTF-8", "LANG":"ko_KR.UTF-8", "TZ":"Asia/Seoul",
                 "PATH":"/usr/bin:/usr/sbin:/bin:/sbin", "HOME":"/var/lib/deskpet"},
            timeout=18, check=False,
        )
        return dict(status=completed.returncode, rows=sum(bool(line) for line in completed.stdout.splitlines()))
    except subprocess.TimeoutExpired:
        return dict(status=-1, rows=0)


def profile():
    files = [p for p in PROFILES.glob("*.nmconnection") if p.is_file()]
    require(len(files)==1 and not files[0].is_symlink(), "saved_profile_count")
    mode = files[0].stat()
    require(mode.st_uid == 0 and stat.S_IMODE(mode.st_mode)==0o600, "profile_not_private")
    uuid = run("nmcli", "-g", "GENERAL.CON-UUID", "device", "show", "wlan0")
    require(re.fullmatch(r"[0-9a-f-]{36}", uuid), "saved_uuid")
    require(run("nmcli", "-g", "connection.autoconnect", "connection", "show", "uuid", uuid)=="yes",
            "autoconnect_disabled")
    require(run("nmcli", "-g", "802-11-wireless-security.key-mgmt", "connection", "show", "uuid", uuid)
            == "wpa-psk", "profile_mode")
    require("via 198.51.100.1 dev wlan0" in run("ip", "-4", "route", "show", "default"), "wrong_route")
    return uuid


def exercise():
    restore = "deskpet.radio_restore=1" in Path("/proc/cmdline").read_text().split()
    require(BASE.exists() == restore, "wrong_fixture")
    if not restore:
        require(not any(PROFILES.glob("*.nmconnection")), "expected_clean_image")
    socket = Path("/run/deskpet-control.sock").stat()
    require(stat.S_ISSOCK(socket.st_mode) and stat.S_IMODE(socket.st_mode)==0o600
            and socket.st_uid==pwd.getpwnam("deskpet").pw_uid, "socket_access")
    require(run("systemctl","show","-p","User","--value","deskpet.service")=="deskpet", "service_account")
    version = run("nmcli", "--version").split()[-1]
    require(re.fullmatch(r"\d+\.\d+(\.\d+)?", version), "NM_version")
    emit("boot", restoration=restore, network_manager=version, private_control=True,
         assistant_unprivileged=True)
    setup_pair()
    if restore:
        name = (BASE/"id").read_text()
    else:
        name, password = new_ap()
    with contextlib.ExitStack() as stack:
        ap = launch_ap()
        stack.callback(stop, ap)
        server = dhcp()
        stack.callback(stop, server)
        ask = stack.enter_context(client())
        wait(lambda:ask("health").get("ready"), 95, "panel_not_ready")
        require(server.poll() is None, "DHCP_ended")
        emit("native_panel_and_fixture_ready", display_account=True, rust_service=True)
        if not restore:
            for attempt in range(1, 4):
                seen = ask("nearby", ssid=name)
                emit("settings_list", attempt=attempt, **seen)
                if seen.get("seen") and seen.get("protected"):
                    break
                if attempt < 3:
                    emit("service_uid_nmcli", attempt=attempt, **nmcli_observation())
                    time.sleep(1.7 if attempt == 1 else 4)
            start = NOW()
            ack = ask("join", ssid=name, key=password)
            del password
            emit("join_response", elapsed_s=round(NOW()-start,2), **ack)
            require(ack.get("join_ack"), "join_failed")
        duration = wait(lambda:station_connected(ask, name), 155, "no_lease_or_name")
        require(server.poll() is None and Path("/run/momo-lab.leases").stat().st_size > 0, "DHCP_lease")
        identity = profile()
        emit("restored_on_boot" if restore else "connected", wait_s=duration, saved_profiles=1,
             mode="0600", owner_root=True, automatic=True, ip_lease=True, same_ssid=True,
             default_route_in_lab=True)
        if restore:
            require(identity == (BASE/"uuid").read_text(), "different_on_reboot")
            emit("same_profile_after_reboot")
            return
        (BASE/"uuid").write_text(identity)
        stop(ap)
        seconds = wait(lambda:ask("state", ssid=name).get("closed"), 100, "did_not_notice_loss")
        emit("offline", wait_s=seconds, lease_cleared=True, name_cleared=True)
        start = NOW()
        renewed = launch_ap()
        stack.callback(stop, renewed)
        require(server.poll() is None, "DHCP_restart_required")
        wait(lambda:station_connected(ask, name), 160, "autoconnect_timeout")
        require(profile()==identity, "duplicate_on_reconnect")
        emit("reconnected", elapsed_s=round(NOW()-start, 2), same_profile=True, ip_lease=True)
        require(seen.get("seen") and seen.get("protected"), "not_listed")


def main():
    require(sys.platform.startswith("linux") and os.uname().machine == "aarch64", "guest_only")
    require("deskpet.radio_qa=1" in Path("/proc/cmdline").read_text().split(), "guest_only")
    require(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes(), "virt_only")
    if sys.argv[1:] == ["--panel"]:
        panel()
        return
    require(os.geteuid() == 0, "guest_harness")
    os.umask(0o077)
    exercise()
    emit("passed")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        # Never emit subprocess output, AP settings, addresses or exception details.
        if not sys.argv[1:]:
            emit("failed", reason=str(error) if isinstance(error, CheckFailed) else type(error).__name__)
        raise SystemExit(1)
