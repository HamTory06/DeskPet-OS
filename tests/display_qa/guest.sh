#!/bin/sh
# Initramfs-only fixture for the generic QEMU ARM64 machine. No host devices.
[ "$$" = 1 ] || exit 1
set -eu
export PATH=/bin
/bin/busybox --install -s /bin
exec </dev/console >/dev/console 2>&1
fail() {
    echo 'DISPLAY_INIT_ABORT'
    sync
    poweroff -f
}
trap fail EXIT
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
test "$(uname -m)" = aarch64
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'deskpet.display_qa=1' /proc/cmdline
test "$(ls /sys/class/net)" = lo
test ! -d /dev/snd
for module in /modules/*.ko; do insmod "$module"; done
i=0
while [ ! -b /dev/vda2 ] || [ ! -b /dev/vdb ]; do
    i=$((i+1))
    test "$i" -lt 100 || exit 1
    sleep .1
done
test "$(cat /sys/block/vdb/ro)" = 1
test ! -b /dev/vdc
if grep -qw 'deskpet.check=unit' /proc/cmdline; then
    mount -t ext4 -o ro,noload /dev/vda2 /root
    mount -t tmpfs -o mode=1777 tmpfs /root/tmp
    tar xf /dev/vdb -C /root/tmp session-unit
    for tree in dev sys proc; do mount -o bind "/$tree" "/root/$tree"; done
    export LC_ALL=C.UTF-8 HOME=/tmp
    chroot /root /usr/bin/env PATH=/usr/bin:/usr/sbin:/bin:/sbin \
        /usr/sbin/runuser -u deskpet-display -- /tmp/session-unit session:: --test-threads=1 --color never
    echo DISPLAY_UNIT_OK
    trap - EXIT
    sync
    poweroff -f
    exit
fi
mount -t ext4 /dev/vda2 /root
cd /root
test -s etc/systemd/system/deskpet.target
test -x opt/deskpet/current/momo
case "$(readlink opt/deskpet/current)" in
    releases/1.0.1|releases/1.0.2|releases/1.0.3|releases/1.0.4|releases/1.0.5) ;;
    *) exit 1 ;;
esac
if grep -qw 'deskpet.preview=1' /proc/cmdline; then
    tar xf /dev/vdb -C opt/deskpet/current momo
fi
mkdir -p etc/systemd/system/deskpet-kiosk.service.d
conf=etc/systemd/system/deskpet-kiosk.service.d/95-display-qa.conf
printf '[Service]\nEnvironment=WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1\n' >"$conf"
if grep -Eq '(^| )deskpet\.check=(kms|routes|tap|aspect|aspect-agent)( |$)' /proc/cmdline; then
    test -e /dev/dri/card0
    cat >>"$conf" <<'KMS'
Environment=WLR_BACKENDS=drm,libinput WLR_NO_HARDWARE_CURSORS=1 LIBSEAT_BACKEND=logind
SupplementaryGroups=input video
KMS
    if grep -qw 'deskpet.check=routes' /proc/cmdline; then
        test -x usr/bin/wlr-randr
        test ! -e usr/bin/wlr-randr.qa
        mv usr/bin/wlr-randr usr/bin/wlr-randr.qa
        tar xf /dev/vdb -C usr/bin wlr-randr
        echo 'Environment=DESKPET_VIRTUAL_OUTPUT=0' >>"$conf"
    else
        echo 'Environment=DESKPET_VIRTUAL_OUTPUT=1' >>"$conf"
    fi
else
    grep -qw 'deskpet.check=headless' /proc/cmdline
    echo 'Environment=WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1' >>"$conf"
fi
mode=$(tr ' ' '\n' </proc/cmdline | sed -n 's/^deskpet\.viewport=//p')
if [ -n "$mode" ]; then
    echo "$mode" | grep -Eq '^[1-9][0-9]{2,3}x[1-9][0-9]{2,3}$'
    printf 'Environment=DESKPET_VIRTUAL_MODE=%s\n' "$mode" >>"$conf"
fi
for unit in rpi-eeprom-update.service systemd-zram-setup@zram0.service rpi-zram-writeback.service \
        rpi-resize-swap-file.service rpi-resize.service fstrim.service fstrim.timer rpi-zram-writeback.timer \
        serial-getty@ttyAMA0.service NetworkManager-wait-online.service ssh.service ssh.socket; do
    ln -sf /dev/null "etc/systemd/system/$unit"
done
mkdir -p usr/local/lib/deskpet
tar xf /dev/vdb -C usr/local/lib/deskpet ratios-qa.py
if grep -Eq '(^| )deskpet\.check=(tap|aspect|aspect-agent)( |$)' /proc/cmdline; then
    test -e /dev/uinput
    test ! -e /dev/video0
    test -z "$(ls /dev/input/event* 2>/dev/null || true)"
    tar xf /dev/vdb -C usr/local/lib/deskpet tap-qa.py
fi
cp /viewer-qa usr/local/lib/deskpet/display-qa.py
cat >etc/systemd/system/deskpet-display-check.service <<'UNIT'
[Unit]
Description=Offline display and session validation
After=deskpet.service deskpet-kiosk.service
[Service]
Type=exec
ExecStart=/usr/bin/python3 -IBu /usr/local/lib/deskpet/display-qa.py
ExecStopPost=/bin/systemctl --no-block poweroff
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyAMA0
UNIT
mkdir -p etc/systemd/system/multi-user.target.wants
ln -sf ../deskpet-display-check.service etc/systemd/system/multi-user.target.wants/deskpet-display-check.service
cd /
for tree in dev sys proc; do mount -o move "/$tree" "/root/$tree"; done
echo DISPLAY_HANDOFF
trap - EXIT
exec switch_root /root /sbin/init
