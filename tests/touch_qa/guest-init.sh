#!/bin/sh
# AArch64 test initramfs only. Nothing here runs on the build host.
[ "$$" = 1 ] || exit 1
export PATH=/bin
/bin/busybox --install -s /bin
exec </dev/console >/dev/console 2>&1
set -eu
trap 'echo TOUCHQA_INIT_FAILED; sync; poweroff -f' EXIT
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
test "$(uname -m)" = aarch64
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'deskpet.touchqa=1' /proc/cmdline
for mod in /modules/*.ko; do insmod "$mod"; done
n=0
while [ ! -b /dev/vda2 ] || [ ! -e /dev/dri/card0 ] || [ ! -e /dev/uinput ]; do
    n=$((n+1))
    [ "$n" -lt 80 ] || exit 1
    sleep .1
done
test ! -b /dev/vdb
echo "TOUCHQA_INITIAL_NODES $(ls -A /dev/input 2>/dev/null || true)"
# Linux exposes a mousedev multiplexer even with no physical or host input.
test -z "$(ls /dev/input/event* 2>/dev/null || true)"
echo "TOUCHQA_INIT $(uname -m) $(uname -r)"
mount -t ext4 /dev/vda2 /root
cd /root
test -s etc/systemd/system/deskpet.target
preview=$(tr ' ' '\n' </proc/cmdline | sed -n 's/^deskpet\.touchpreview=//p')
test -x opt/deskpet/current/momo
if [ -z "$preview" ]; then
    test "$(readlink opt/deskpet/current)" = releases/1.0.5
    test "$(cat opt/deskpet/current/VERSION)" = 1.0.5
else
    echo "$preview" | grep -Eq '^[a-f0-9]{64}$'
    case "$(readlink opt/deskpet/current)" in
        releases/1.0.1|releases/1.0.2|releases/1.0.3|releases/1.0.4|releases/1.0.5) ;;
        *) exit 1 ;;
    esac
    sed -n 's/^#~//p' /viewer-qa | base64 -d >opt/deskpet/current/momo
    test "$(sha256sum opt/deskpet/current/momo | cut -d ' ' -f 1)" = "$preview"
    chmod 755 opt/deskpet/current/momo
    echo TOUCHQA_OVERLAY_PREVIEW
fi
test -x usr/bin/wlr-randr
test ! -e usr/bin/wlr-randr.touch-test
# The VM has a single virtual KMS connector. Expose only its real portrait
# timings under a DSI connector name, and pass all requested settings to KMS.
mv usr/bin/wlr-randr usr/bin/wlr-randr.touch-test
cat > usr/bin/wlr-randr <<'FRAME'
#!/usr/bin/python3 -IB
import json, os, re, subprocess, sys
from pathlib import Path
if (b"linux,dummy-virt" not in Path("/sys/firmware/devicetree/base/compatible").read_bytes().split(b"\0")
        or "deskpet.touchqa=1" not in Path("/proc/cmdline").read_text().split()):
    sys.exit(2)
real="/usr/bin/wlr-randr.touch-test"
heads=json.loads(subprocess.check_output([real,"--json"],timeout=3))
rows=heads["outputs"] if isinstance(heads,dict) else heads
head,=rows
name=head["name"]
if not re.fullmatch(r"(Virtual|Unknown|VGA)-[0-9]+",name):
    sys.exit(3)
portrait=[m for m in head["modes"] if m["width"]==480 and m["height"]==800]
if not portrait:
    sys.exit(4)
args=sys.argv[1:]
if args==["--json"]:
    head["name"]="DSI-1"
    head["modes"]=portrait
    print(json.dumps(heads,separators=(",",":")))
    sys.exit(0)
if (args[:8]!=["--output","DSI-1","--on","--pos","0,0","--scale","1","--transform"]
        or len(args)<10 or args[8] not in ("90","270")
        or args[9:] not in (["--preferred"],["--mode","480x800"])):
    sys.exit(5)
if args[9:] == ["--preferred"] and not any(m["preferred"] for m in portrait):
    sys.exit(6)
os.execv(real,[real,"--output",name,*args[2:]])
FRAME
chmod 755 usr/bin/wlr-randr
mkdir -p usr/local/lib/deskpet
if [ -n "$preview" ]; then
    sed '/^#~/d' /viewer-qa >usr/local/lib/deskpet/fixture.py
else
    cp /viewer-qa usr/local/lib/deskpet/fixture.py
fi
mkdir -p etc/systemd/system/deskpet-kiosk.service.d
cat > etc/systemd/system/deskpet-kiosk.service.d/95-touch.conf <<'EOF'
[Unit]
Wants=deskpet-touch-test.service
After=deskpet-touch-test.service
[Service]
Environment=WLR_BACKENDS=drm,libinput WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBSEAT_BACKEND=logind
Environment=DESKPET_VIRTUAL_OUTPUT=0 WAYLAND_DEBUG=client
LogRateLimitIntervalSec=0
SupplementaryGroups=input video
EOF
cat > etc/systemd/system/deskpet-touch-test.service <<'EOF'
[Unit]
Description=One-shot isolated portrait panel verification in QEMU
After=systemd-udevd.service systemd-user-sessions.service deskpet.service
ConditionKernelCommandLine=deskpet.touchqa=1
[Service]
Type=notify
TimeoutStartSec=150
ExecStart=/usr/bin/python3 -I -B -u /usr/local/lib/deskpet/fixture.py
RuntimeMaxSec=440
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyAMA0
ExecStopPost=/usr/bin/systemctl --no-block poweroff
EOF
for unit in rpi-eeprom-update.service systemd-zram-setup@zram0.service rpi-zram-writeback.service \
    rpi-resize-swap-file.service rpi-resize.service fstrim.service fstrim.timer rpi-zram-writeback.timer \
    serial-getty@ttyAMA0.service NetworkManager-wait-online.service ssh.service ssh.socket; do
    ln -sf /dev/null "etc/systemd/system/$unit"
done
cd /
for t in dev sys proc; do mount -o move "/$t" "/root/$t"; done
trap - EXIT
exec switch_root /root /sbin/init
