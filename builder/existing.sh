#!/bin/bash
# Run only in a QEMU snapshot of a stock Pi OS image with dependencies preloaded.
set -euo pipefail
test -f /run/build/guest.sh && grep -qw 'deskpet.mode=check' /proc/cmdline
cd /run/build
sha256sum /boot/firmware/{config.txt,cmdline.txt,user-data,network-config,initramfs_2712} \
    /etc/{locale.conf,initramfs-tools/modules} /etc/plymouth/plymouthd.conf > /run/before.sum
oldtarget="$(readlink /etc/systemd/system/default.target || true)"
test ! -e /etc/systemd/system/ssh.service
/bin/bash install/install.sh --skip-apt
test -x /opt/deskpet/current/momo
test ! -e /opt/deskpet-openbot && test ! -e /opt/deskpet-model
test -x /usr/local/lib/deskpet/deskpet-admin
test -L /etc/systemd/system/deskpet.target.wants/deskpet.service
test -f /var/backups/deskpet-pre-install/index.json
test ! -e /etc/systemd/system/ssh.service
test ! -L /etc/systemd/system/ssh.service
grep -q '^dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch' /boot/firmware/config.txt
grep -E '/user-data|/network-config' /run/before.sum | sha256sum -c -
echo EXISTING_INSTALL_OK
/usr/local/lib/deskpet/deskpet-admin restore-boot
test "$oldtarget" = "$(readlink /etc/systemd/system/default.target || true)"
test ! -e /etc/systemd/system/deskpet.service
test ! -e /etc/systemd/system/deskpet-openbot.service
test ! -e /etc/systemd/system/deskpet-model.service
test ! -L /etc/systemd/system/sockets.target.wants/deskpet-openbot.socket
test ! -e /etc/systemd/system/deskpet-apply@.service
test ! -e /etc/systemd/system/deskpet-rollback@.service
test ! -L /etc/systemd/system/deskpet.target.wants/deskpet.service
sha256sum -c /run/before.sum
echo EXISTING_RESTORE_OK
