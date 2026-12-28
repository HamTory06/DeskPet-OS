#!/usr/bin/python3
"""Use the image's native panel and supervisor with a virtio display instead of a Pi DSI."""
from pathlib import Path
from importlib.util import spec_from_file_location, module_from_spec
import os
import re
import subprocess
import time


def configure_virtual_display():
    for _ in range(18):
        try:
            names = session.displays()
            panel = next((n for n in names if re.fullmatch(r"(?:Virtual|Unknown|VGA)-\d+", n, re.I)), None)
            if panel:
                base = ["wlr-randr", "--output", panel, "--on", "--scale", "1", "--transform", "normal"]
                for option in ("--mode", "--custom-mode"):
                    result = subprocess.run([*base, option, "800x480"], timeout=8)
                    if result.returncode == 0:
                        print(f"Virtual display ready {panel} 800x480", flush=True)
                        return True
            print("Waiting for virtual output", names, flush=True)
        except (OSError, subprocess.SubprocessError):
            pass
        time.sleep(.45)
    return False


if __name__ == "__main__":
    if "deskpet.viewer=1" not in Path("/proc/cmdline").read_text().split() or os.geteuid() == 0:
        raise SystemExit("Dedicated virtual session required")
    spec = spec_from_file_location("momo_panel", Path(__file__).with_name("kiosk-physical.py"))
    session = module_from_spec(spec)
    spec.loader.exec_module(session)
    session.configure_screen = configure_virtual_display
    session.MATRICES = {90: "1 0 0 0 1 0", 270: "1 0 0 0 1 0"}
    session.main()
