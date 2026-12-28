"""Local devices. The PC adapter never changes the host network or power state."""
from __future__ import annotations

import base64
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import threading
import time

from . import Problem

CONTROL = "/run/deskpet-control.sock"


def command(args, timeout=6):
    try:
        return subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, check=True, timeout=timeout,
                              env={**os.environ, "LC_ALL":"C.UTF-8"}).stdout
    except (OSError, subprocess.SubprocessError):
        return b""


def number(path, scale=1):
    try:
        return round(int(Path(path).read_text().strip()) / scale, 1)
    except (ValueError, OSError):
        return None


def memory_percent():
    if os.name == "nt":
        class Memory(ctypes.Structure):
            _fields_ = [("size", ctypes.c_uint32), ("load", ctypes.c_uint32),
                        ("counts", ctypes.c_ulonglong*7)]
        data = Memory()
        data.size = ctypes.sizeof(Memory)
        if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(data)):
            return int(data.load)
    else:
        try:
            fields = dict((k,int(v.split()[0])) for k,v in
                          (l.split(":",1) for l in Path("/proc/meminfo").read_text().splitlines()))
            return round((1-fields["MemAvailable"]/fields["MemTotal"])*100)
        except (KeyError, ValueError, OSError, ZeroDivisionError):
            pass
    return None


def parse_networks(raw):
    # nmcli -t escapes colons and backslashes. Parse from the fixed numeric suffix.
    found = {}
    for line in raw.decode("utf8", "replace").splitlines():
        try:
            ssid, signal, security = line.rsplit(":", 2)
            ssid = re.sub(r"\\([:\\])", r"\1", ssid)
            strength = int(signal)
            if not ssid or not ssid.isprintable() or not 0 <= strength <= 100:
                continue
        except ValueError:
            continue
        if ssid not in found or strength > found[ssid]["signal"]:
            found[ssid] = dict(ssid=ssid, signal=strength, secure=security not in ("","--"))
    return sorted(found.values(), key=lambda r: -r["signal"])[:40]


def control(op, **args):
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(42 if op == "wifi" else 16)
            sock.connect(CONTROL)
            sock.sendall(json.dumps(dict(op=op, **args), ensure_ascii=False).encode()+b"\n")
            with sock.makefile("rb") as stream:
                r = json.loads(stream.readline(1024))
                if isinstance(r, dict) and r.get("ok") is True:
                    return
    except (ValueError, OSError):
        pass
    if op == "wifi":
        raise Problem("Wi-Fi에 연결하지 못했어요. 신호, 네트워크 이름과 암호를 확인해 주세요.")
    raise Problem("기기 제어에 실패했어요. 연결과 권한을 확인해 주세요.")


class Hardware:
    def __init__(self, home, simulator=True):
        self.home = Path(home)
        self.simulator = simulator
        self.button = None
        self.started = time.monotonic()
        self.online = False
        self.wifi, self.ip = "", ""
        self.camera, self.audio = False, False
        self.last_control = ""
        self.offline = False

    def watch(self, touch):
        if self.simulator or self.button:
            return
        try:
            import gpiod
            from gpiod.line import Direction, Edge, Bias
        except ImportError:
            return
        # No fixed gpiochip number. Pi 5 moved RP1 between chip4 and chip0.
        for device in sorted(Path("/dev").glob("gpiochip[0-9]*")):
            try:
                with gpiod.Chip(str(device)) as chip:
                    if "rp1" not in chip.get_info().label.lower():
                        continue
                    line = chip.get_line_info(17)
                    if line.used or line.name not in (None,"","GPIO17"):
                        continue
                    cfg = gpiod.LineSettings(direction=Direction.INPUT,
                                              edge_detection=Edge.RISING, bias=Bias.PULL_DOWN)
                    req = chip.request_lines(consumer="deskpet-touch",config={17:cfg})
                self.button = req
                self._stop_gpio = threading.Event()
                self._gpio = threading.Thread(target=self._events,args=(req,touch),
                                              daemon=True,name="deskpet-BCM17")
                self._gpio.start()
                return
            except (OSError, ValueError, IndexError):
                continue

    def _events(self, request, touch):
        last = -1
        try:
            while not self._stop_gpio.is_set():
                if request.wait_edge_events(timeout=.5):
                    for edge in request.read_edge_events():
                        when = edge.timestamp_ns/1e9
                        if when-last >= .16:
                            last = when
                            touch()
        except (OSError, ValueError):
            pass
        finally:
            request.release()
            if self.button is request:
                self.button = None

    def close(self):
        if self.button:
            self._stop_gpio.set()
            self._gpio.join(1)

    def refresh(self, probe_camera=False):
        # A UDP connect only checks for a route. Do not send idle traffic or user data.
        addr = ""
        try:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
                s.connect(("192.0.2.1", 9))
                addr = s.getsockname()[0]
        except OSError:
            pass
        self.ip = "" if self.offline else addr
        self.online = bool(self.ip)
        if not self.simulator:
            wifi = command(["nmcli","-t","-e","no","-g","IN-USE,SSID","dev","wifi","list",
                            "--rescan","no"], timeout=3).decode("utf8","replace")
            self.wifi = next((r[2:] for r in wifi.splitlines() if r.startswith("*:")), "")
            cards = Path("/proc/asound/cards")
            try:
                self.audio = bool(re.search("respeaker|re[s ]?peaker|seeed|xmos",
                                            cards.read_text(), re.I))
            except OSError:
                self.audio = False
            if probe_camera:
                # Enumeration does not open a preview or capture a frame.
                try:
                    result = subprocess.run(["rpicam-hello", "--list-cameras"],
                                            capture_output=True, timeout=7, check=False)
                    self.camera = b"imx708" in (result.stdout+result.stderr).lower()
                except (OSError, subprocess.TimeoutExpired):
                    self.camera = False

    def health(self):
        usage = shutil.disk_usage(self.home)
        temp, fan = None, None
        if not self.simulator:
            temp = number("/sys/class/thermal/thermal_zone0/temp", 1000)
            for entry in sorted(Path("/sys/class/hwmon").glob("hwmon*/fan1_input")):
                fan = number(entry)
                if fan is not None:
                    break
        return dict(temp=temp, fan=fan, memory=memory_percent(),
                    clockSynced=None if self.simulator else Path("/run/systemd/timesync/synchronized").exists(),
                    storage=round(usage.used * 100 / usage.total),
                    camera=self.camera, audio=self.audio, gpio=bool(self.button),
                    uptime=int(time.monotonic() - self.started))

    def scan(self):
        if self.simulator:
            return [{"ssid":"DeskPet Demo","signal":88,"secure":False}]
        raw = command(["nmcli", "-t", "-e", "yes", "-g", "SSID,SIGNAL,SECURITY",
                       "device", "wifi", "list", "--rescan", "yes"], 18)
        return parse_networks(raw)

    def connect(self, ssid, password):
        if (not isinstance(ssid, str) or not ssid.isprintable() or not 1 <= len(ssid.encode()) <= 32
                or not isinstance(password, str) or not password.isprintable()
                or (password and not 8 <= len(password.encode()) <= 63)):
            raise Problem("네트워크 이름과 WPA 암호 길이를 확인해 주세요.")
        if self.simulator:
            if ssid != "DeskPet Demo" or password:
                raise Problem("모의 Wi-Fi에서는 DeskPet Demo만 선택해 주세요. PC 설정은 바뀌지 않아요.")
            self.wifi = ssid
            self.offline = False
        else:
            control("wifi", ssid=ssid, password=password)
        self.refresh()

    def photo(self):
        if self.simulator:
            raise Problem("시뮬레이터는 카메라를 촬영하지 않아요.")
        data = command(["rpicam-still","--nopreview","--timeout","1200","--width","800",
                        "--height","480","--encoding","jpg","--output","-"], 10)
        if not data.startswith(b"\xff\xd8") or not data.endswith(b"\xff\xd9") or len(data)>1_500_000:
            raise Problem("카메라의 CAM/DISP0 연결과 렌즈 상태를 확인해 주세요.")
        return base64.b64encode(data).decode("ascii")

    def power(self, mode):
        if mode not in ("poweroff", "reboot"):
            raise Problem("지원하지 않는 전원 요청이에요.")
        self.last_control = mode
        if not self.simulator:
            control(mode)

    def brightness(self, value):
        if not self.simulator:
            control("brightness", value=value)
