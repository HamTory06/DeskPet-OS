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
test -s usr/local/lib/deskpet/kiosk.py
test ! -e usr/local/lib/deskpet/kiosk-physical.py
# These two files are in the embedded newc archive. All changes are ephemeral.
mv usr/local/lib/deskpet/kiosk.py usr/local/lib/deskpet/kiosk-physical.py
cp /viewer-kiosk.py usr/local/lib/deskpet/kiosk.py
cp /viewer-qa usr/local/lib/deskpet/fixture.py
chmod 755 usr/local/lib/deskpet/kiosk.py
mkdir -p etc/systemd/system/deskpet-kiosk.service.d
cat > etc/systemd/system/deskpet-kiosk.service.d/95-touch.conf <<'EOF'
[Unit]
Wants=deskpet-touch-test.service
After=deskpet-touch-test.service
[Service]
Environment=WLR_BACKENDS=drm,libinput WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBSEAT_BACKEND=logind
SupplementaryGroups=input video
EOF
cat > etc/systemd/system/deskpet-touch-test.service <<'EOF'
[Unit]
Description=One-shot isolated portrait panel verification in QEMU
After=systemd-udevd.service systemd-user-sessions.service
ConditionKernelCommandLine=deskpet.touchqa=1
[Service]
Type=exec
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
