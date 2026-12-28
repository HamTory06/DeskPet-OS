#!/bin/bash
# Runs only from the disposable guest's systemd.
set -Eeuo pipefail
export LC_ALL=C.UTF-8 SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'momo.ramcard=1' /proc/cmdline
test "$(findmnt -n -o SOURCE /)" = /dev/loop0p2
trap 'rc=$?; if test "$rc" != 0; then echo "QA_FAIL at line $LINENO"; systemctl --failed --no-pager; journalctl -b -n 8 -u deskpet.service -u deskpet-kiosk.service -u systemd-growfs-root.service; fi' EXIT
echo "PI_KERNEL_GUEST $(uname -r) $(uname -m) $(getconf PAGESIZE)"
test "$(getconf PAGESIZE)" = 16384
test -s /boot/firmware/kernel_2712.img
printf 'PI_KERNEL_FIRMWARE_HASH '
sha256sum /boot/firmware/kernel_2712.img | cut -d' ' -f1
test -e /sys/block/loop0/loop0p2/size
echo "PI_CARD_SECTORS_AFTER $(cat /sys/block/loop0/loop0p2/size)"
printf 'PI_ROOT_BYTES '
df -B1 --output=size / | tail -1 | xargs
test "$(cat /sys/block/loop0/loop0p2/size)" = 11517952
test "$(df -B1 --output=size / | tail -1 | xargs)" -gt 5400000000
systemctl is-active --quiet deskpet.target
cd /opt/deskpet/current
python3 -B -s -u - <<'PY'
import sys
sys.path.insert(0,"/usr/local/lib/deskpet")
from guest_client import Client
import time
c=Client()
for _ in range(110):
    try:
        if c.request("health").get("display"):
            break
    except Exception:
        pass
    time.sleep(1)
else:raise RuntimeError("No panel under Pi kernel")
s=c.request("state")
assert s["version"]=="1.0.1" and s["native"]=="rust" and not s["setup"] and not s["simulator"] and not s["voice"]
assert "budget" not in s and s["notebookAvailable"] and not s["items"]
item=c.request("action",dict(action="planner",name="desk_add",arguments={"title":"커널 시험","kind":"note"}))
assert item["ok"] and c.request("state")["items"]==[item["item"]]
print("PI_KERNEL_NOTE_OK",s["native"],s["version"])
PY
display_id=$(id -u deskpet-display)
runuser -u deskpet-display -- env XDG_RUNTIME_DIR="/run/user/$display_id" WAYLAND_DISPLAY=wayland-0 \
    grim "/run/user/$display_id/kernel.png"
python3 -B - "/run/user/$display_id/kernel.png" <<'PY'
import sys,struct
from pathlib import Path
raw=Path(sys.argv[1]).read_bytes()
size=struct.unpack(">II",raw[16:24])
assert raw[:4]==b"\x89PNG" and size==(800,480) and len(raw)>45000
print("PI_KERNEL_DISPLAY_OK",size)
PY
echo PI_KERNEL_SCREEN_BEGIN
base64 "/run/user/$display_id/kernel.png"
echo PI_KERNEL_SCREEN_END
systemctl --failed --no-pager
test -z "$(systemctl --failed --no-legend --plain --no-pager)"
echo PI_KERNEL_AND_CARD_OK
