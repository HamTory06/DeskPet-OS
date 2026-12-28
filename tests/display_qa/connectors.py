#!/usr/bin/python3 -IB
"""VM-only HDMI/DSI labels on one real VirtIO KMS scanout.

The cable state, preferred ordering and one rejected request are fixtures.
wlr-randr, the available timings and the frame actually displayed are real.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys


def require(ok):
    if not ok:
        raise SystemExit(2)


require(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes().split(b"\0"))
flags = Path("/proc/cmdline").read_text().split()
require("deskpet.display_qa=1" in flags and "deskpet.check=routes" in flags)
require(os.geteuid() != 0)
real = "/usr/bin/wlr-randr.qa"
source = json.loads(subprocess.check_output([real, "--json"], timeout=2))
panel, = source["outputs"] if isinstance(source, dict) else source
name = panel["name"]
require(re.fullmatch(r"(?:Virtual|Unknown|VGA)-[0-9]+", name))
marker = Path("/run/deskpet-connector-fixture")
state = marker.read_text().strip() if marker.is_file() else "detached"
require(state in ("attached", "detached", "reject"))
panel_modes = {"DSI-1": ["480x800"], "HDMI-A-2": ["1024x768", "800x600"]}
active = ["DSI-1"] if state == "detached" else ["DSI-1", "HDMI-A-2"]
rows = []
for alias in active:
    timings = panel_modes[alias]
    modes = []
    for mode in panel["modes"]:
        size = f"{mode['width']}x{mode['height']}"
        if size in timings:
            modes.append(dict(mode, preferred=size == timings[0]))
    require(all(any(f"{m['width']}x{m['height']}" == size for m in modes) for size in timings))
    enabled = panel["enabled"] and any(m["current"] for m in modes)
    rows.append(dict(name=alias, enabled=enabled, modes=modes, position=panel["position"],
                     scale=panel["scale"], transform=panel["transform"]))
args = sys.argv[1:]
if args == ["--json"]:
    print(json.dumps(rows, separators=(",", ":")))
    raise SystemExit(0)
require(len(args) >= 10 and args[0] == "--output" and args[1] in active)
target = args[1]
require(args[2:8] == ["--on", "--pos", "0,0", "--scale", "1", "--transform"])
require(args[8] in ({"90", "270"} if target == "DSI-1" else {"normal"}))
timings = panel_modes[target]
if args[9] == "--preferred":
    chosen = timings[0]
    rest = args[10:]
else:
    require(len(args) >= 11 and args[9] == "--mode" and args[10] in timings)
    chosen = args[10]
    rest = args[11:]
# On the real display the old and new labels share one output. Verify that
# the session still requested shutdown of the old label when switching.
others = [o["name"] for o in rows if o["enabled"] and o["name"] != target]
require(rest == [part for label in others for part in ("--output", label, "--off")])
if state == "reject" and target == "HDMI-A-2" and chosen == "800x600":
    runtime = Path("/run/user") / str(os.geteuid())
    with (runtime / "deskpet-rejected-video-mode").open("a") as log:
        log.write("rejected\n")
    raise SystemExit(3)
os.execv(real, [real, "--output", name, *args[2:9], "--mode", chosen])
