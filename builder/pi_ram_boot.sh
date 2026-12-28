#!/bin/sh
# QA rdinit for QEMU virt only. The hardware image never contains this file.
set -eu
[ "$$" = 1 ] || exit 1
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
mkdir -p /sys /dev /proc /root
mount -t devtmpfs devtmpfs /dev
exec </dev/console >/dev/console 2>&1
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo PI_MEMORY_TEST_FAILED; poweroff -f' EXIT
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'momo.ramcard=1' /proc/cmdline
test "$(uname -m)" = aarch64
echo "PI_NATIVE_KERNEL $(uname -r) $(uname -m)"
grep -m1 KernelPageSize /proc/self/smaps
# A stock Pi kernel has no virtio disk driver. Recreate a removable-card-sized
# file on the guest's initial RAM filesystem from a read-only build artefact.
echo "PI_VIRTUAL_CARD_BEGIN"
LD_LIBRARY_PATH=/momo-qa /momo-qa/zstd -d --sparse -q -o /momo-qa/card.img /momo-qa/card.zst
test "$(stat -c %s /momo-qa/card.img)" = 4831838208
rm /momo-qa/card.zst
truncate -s 6442450944 /momo-qa/card.img
loop=$(LD_LIBRARY_PATH=/momo-qa /momo-qa/losetup --find --show --partscan /momo-qa/card.img)
test "$loop" = /dev/loop0
test "$(cat /sys/block/loop0/size)" = 12582912
test "$(cat /sys/block/loop0/loop0p2/size)" = 8372224
echo "PI_CARD_SECTORS_BEFORE $(cat /sys/block/loop0/loop0p2/size)"
test "$(blkid -s PARTUUID -o value /dev/loop0p2)" = 22d631a0-02
# No emulated GPIO, V3D, display hardware, SD swap device or EEPROM exists
# on virt. Apply fixture-only settings to this RAM copy before the normal init.
mount -t ext4 /dev/loop0p2 /root
test -s /root/etc/systemd/system/deskpet.target
units=/root/etc/systemd/system
mkdir -p "$units/deskpet-kiosk.service.d"
cat > "$units/deskpet-kiosk.service.d/99-virtual.conf" <<'EOF'
[Service]
Environment=WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
EOF
for name in rpi-eeprom-update.service rpi-resize-swap-file.service rpi-zram-writeback.service \
            rpi-zram-writeback.timer systemd-zram-setup@zram0.service fstrim.service fstrim.timer \
            serial-getty@ttyAMA0.service; do
    ln -sfn /dev/null "$units/$name"
done
cp /momo-qa/accept.sh /root/usr/local/lib/deskpet/qa-ram.sh
cp /momo-qa/guest_client.py /root/usr/local/lib/deskpet/guest_client.py
cat > "$units/momo-pi-kernel-check.service" <<'EOF'
[Unit]
Description=Native Pi 5 kernel in a virtual RAM test
After=deskpet.service deskpet-kiosk.service rpi-resize.service systemd-growfs-root.service
[Service]
Type=exec
ExecStart=/bin/bash /usr/local/lib/deskpet/qa-ram.sh
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyAMA0
RuntimeMaxSec=640
ExecStopPost=/usr/bin/systemctl --no-block poweroff
EOF
ln -s ../momo-pi-kernel-check.service "$units/multi-user.target.wants/momo-pi-kernel-check.service"
umount /root
echo "PI_STOCK_INIT_START"
umount /sys
umount /proc
umount -l /dev  # this test console remains open; the stock /init remounts devtmpfs
trap - EXIT
exec /init
