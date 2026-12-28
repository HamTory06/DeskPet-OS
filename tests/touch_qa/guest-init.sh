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
test "$(readlink opt/deskpet/current)" = releases/1.0.1
test "$(cat opt/deskpet/current/VERSION)" = 1.0.1
test -x opt/deskpet/current/momo
test -x usr/bin/wlr-randr
test ! -e usr/bin/wlr-randr.touch-test
# Only in this disposable root: expose the sole virtual connector to the
# installed session as DSI-QA. All transform arguments reach the real utility.
mv usr/bin/wlr-randr usr/bin/wlr-randr.touch-test
cat > usr/bin/wlr-randr <<'FRAME'
#!/bin/sh
set -eu
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'deskpet.touchqa=1' /proc/cmdline
actual=/usr/bin/wlr-randr.touch-test
if [ "$#" -eq 0 ]; then
    "$actual" | sed -E 's/^(Virtual|Unknown|VGA)-[0-9]+ /DSI-QA /'
    exit 0
fi
test "$1" = --output && test "$2" = DSI-QA
shift 2
case "$*" in
    "--on --scale 1 --transform 90"|"--on --scale 1 --transform 270") ;;
    *) exit 2 ;;
esac
panel=$("$actual" | sed -En 's/^((Virtual|Unknown|VGA)-[0-9]+) .*/\1/p')
test -n "$panel"
exec "$actual" --output "$panel" "$@" --mode 480x800
FRAME
chmod 755 usr/bin/wlr-randr
mkdir -p usr/local/lib/deskpet
cp /viewer-qa usr/local/lib/deskpet/fixture.py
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
