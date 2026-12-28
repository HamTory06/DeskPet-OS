#!/bin/sh
# Ephemeral QEMU initramfs, PID 1 in the guest only.
set -eu
[ "$$" = 1 ] || exit 1
export PATH=/bin
/bin/busybox --install -s /bin
exec </dev/console >/dev/console 2>&1
abort() {
    echo RADIO_INIT_FAILURE
    sync
    poweroff -f
}
trap abort EXIT
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
test "$(uname -m)" = aarch64
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'deskpet.radio_qa=1' /proc/cmdline
test "$(ls /sys/class/net)" = lo
for module in /modules/*.ko; do
    case "$module" in
        *mac80211_hwsim.ko) insmod "$module" radios=2 ;;
        *) insmod "$module" ;;
    esac
done
test -e /sys/class/ieee80211/phy0
test -e /sys/class/ieee80211/phy1
test ! -e /sys/class/ieee80211/phy2
echo RADIO_SIMULATED_PAIR
i=0
while [ ! -b /dev/vda2 ]; do
    i=$((i+1))
    test "$i" -lt 100 || exit 1
    sleep .1
done
test ! -e /dev/vdb
mount -t ext4 /dev/vda2 /root
cd /root
test -s etc/systemd/system/deskpet.target
test -x usr/local/lib/deskpet/deskpet-control
test -x opt/deskpet/current/momo
# Only the qcow2 overlay sees these QA additions. The target program stays intact.
mkdir -p etc/systemd/system/deskpet-kiosk.service.d
cat > etc/systemd/system/deskpet-kiosk.service.d/qa-virtual-output.conf <<'END'
[Service]
Environment=WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
END
for unit in rpi-eeprom-update.service systemd-zram-setup@zram0.service rpi-zram-writeback.service \
    rpi-resize-swap-file.service rpi-resize.service fstrim.service fstrim.timer \
    rpi-zram-writeback.timer serial-getty@ttyAMA0.service; do
    ln -sf /dev/null "etc/systemd/system/$unit"
done
mkdir -p usr/local/lib/momo-radio-qa etc/systemd/system/multi-user.target.wants
cp /viewer-qa usr/local/lib/momo-radio-qa/inside.py
chmod 755 usr/local/lib/momo-radio-qa/inside.py
cat > etc/systemd/system/momo-radio-qa.service <<'END'
[Unit]
Description=Transient two-radio appliance check
After=deskpet.service deskpet-kiosk.service deskpet-radio.service NetworkManager.service
[Service]
Type=exec
UMask=0077
LimitCORE=0
ExecStart=/usr/bin/python3 -IB /usr/local/lib/momo-radio-qa/inside.py
StandardOutput=tty
StandardError=null
TTYPath=/dev/ttyAMA0
RuntimeMaxSec=560
ExecStopPost=/usr/bin/systemctl --no-block poweroff
END
ln -sf ../momo-radio-qa.service etc/systemd/system/multi-user.target.wants/momo-radio-qa.service
cd /
for tree in dev sys proc; do mount -o move "/$tree" "/root/$tree"; done
echo RADIO_SYSTEMD_HANDOFF
trap - EXIT
exec switch_root /root /sbin/init
