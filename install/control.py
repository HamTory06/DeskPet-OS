#!/usr/bin/python3
"""One request from the deskpet uid over a systemd-accepted private AF_UNIX socket."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import time
import uuid


def connect_wifi(ssid, password):
    # Never pass a password through argv, the environment, logs, or a shell.
    if (not isinstance(ssid, str) or not 1 <= len(ssid.encode()) <= 32 or not ssid.isprintable()
            or not isinstance(password, str) or not password.isprintable()
            or (password and not 8 <= len(password.encode()) <= 63)):
        return False
    import dbus
    bus = dbus.SystemBus()
    name = "org.freedesktop.NetworkManager"

    def iface(path, suffix=""):
        return dbus.Interface(bus.get_object(name, path), name+suffix)

    def prop(path, suffix, field):
        return dbus.Interface(bus.get_object(name, path),
                              "org.freedesktop.DBus.Properties").Get(name+suffix, field)
    nm = iface("/org/freedesktop/NetworkManager")
    dev = next((d for d in nm.GetDevices() if prop(d,".Device","DeviceType")==2), None)
    if dev is None:
        return False
    settings = {"connection":{"id":"DeskPet-"+str(uuid.uuid4())[:8], "uuid":str(uuid.uuid4()),
                             "type":"802-11-wireless","autoconnect":dbus.Boolean(True)},
                "802-11-wireless":{"ssid":dbus.ByteArray(ssid.encode()), "mode":"infrastructure",
                                   "hidden":dbus.Boolean(True)},
                "ipv4":{"method":"auto"}, "ipv6":{"method":"auto"}}
    if password:
        settings["802-11-wireless-security"] = {"key-mgmt":"wpa-psk", "psk":password}
    # Save the system connection only on successful activation. Keep Imager and
    # other existing profiles intact even if the new network rejects the PSK.
    profile, active, _ = nm.AddAndActivateConnection2(
        dbus.Dictionary(settings, signature="sa{sv}"), dbus.ObjectPath(dev),
        dbus.ObjectPath("/"), dbus.Dictionary({"persist":"memory"}, signature="sv"), timeout=6)
    conn = iface(profile, ".Settings.Connection")
    success = False
    try:
        for _ in range(54):
            state = int(prop(active, ".Connection.Active", "State"))
            if state == 2:
                conn.Save(timeout=4)
                success = True
                return True
            if state >= 3:
                break
            time.sleep(.5)
        return False
    finally:
        if not success:
            conn.Delete(timeout=2)


def perform(d):
    op = d.get("op")
    if op == "wifi" and set(d)=={"ssid","password","op"}:
        return connect_wifi(d["ssid"], d["password"])
    if op == "brightness" and set(d)=={"op","value"}:
        v = d["value"]
        if type(v) is not int or not 10 <= v <= 100:
            return False
        for node in sorted(Path("/sys/class/backlight").glob("*")):
            real = node.resolve()
            if not real.is_relative_to("/sys/devices"):
                continue
            maximum = int((real/"max_brightness").read_text())
            if not 1 <= maximum <= 65535:
                continue
            (real/"brightness").write_text(str(max(1, round(maximum*v/100))))
            return True
    if op in ("poweroff","reboot") and len(d)==1:
        # No shell and no user-supplied command line.
        return subprocess.run(["/usr/bin/systemctl","--no-block",op],
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, timeout=4).returncode==0
    return False


def main():
    import pwd
    conn = socket.socket(fileno=os.dup(0))
    conn.settimeout(5)
    ok = False
    try:
        pid, uid, gid = struct.unpack("3i", conn.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
        if uid == pwd.getpwnam("deskpet").pw_uid:
            data = conn.makefile("rb").readline(2049)
            if len(data) <= 2048 and data.endswith(b"\n"):
                ok = perform(json.loads(data))
    except Exception:
        # No D-Bus messages or socket content to journald.
        pass
    try:
        conn.sendall(b'{"ok":true}\n' if ok else b'{"ok":false}\n')
    except OSError:
        pass
    finally:
        conn.close()


if __name__ == "__main__":
    main()
