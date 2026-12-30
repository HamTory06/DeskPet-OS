#!/bin/bash
# Checks that run against ARM64 userland, not host copies.
set -euo pipefail
test "$(dpkg --print-architecture)" = arm64
test "$(id -u deskpet)" != 0
test "$(id -u deskpet-display)" != 0
test "$(readlink /var/lib/dbus/machine-id)" = /etc/machine-id
grep -Eq '^[a-f0-9]{32}$' /etc/machine-id
! grep -q '^00000000000000000000000000000000$' /etc/machine-id || exit 4
cmp /etc/machine-id /var/lib/dbus/machine-id
echo "MACHINE_ID_CHECK $(sha256sum /etc/machine-id | cut -d' ' -f1)"
test -s /boot/firmware/kernel_2712.img
test -s /boot/firmware/bcm2712-rpi-5-b.dtb
test -s /boot/firmware/initramfs_2712
test -s /boot/firmware/overlays/vc4-kms-dsi-waveshare-panel.dtbo
test -s /boot/firmware/start4.elf
grep -qx 'dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch' /boot/firmware/config.txt
grep -qx 'camera_auto_detect=1' /boot/firmware/config.txt
grep -qx 'arm_64bit=1' /boot/firmware/config.txt
grep -q 'systemd.unit=deskpet.target' /boot/firmware/cmdline.txt
grep -qx 'PRETTY_NAME="DeskPet OS 1.0"' /etc/os-release
test -f /etc/systemd/system/deskpet.target
test -x /opt/deskpet/current/momo
test "$(cat /opt/deskpet/current/VERSION)" = 1.0.4
test "$(runuser -u deskpet -- /opt/deskpet/current/momo --version)" = 1.0.4
test -x /usr/local/lib/deskpet/deskpet-admin
test -x /usr/local/lib/deskpet/deskpet-update
test -x /usr/local/lib/deskpet/deskpet-control
test ! -e /opt/deskpet/current/deskpet
test -z "$(find -L /opt/deskpet/current /usr/local/lib/deskpet -type f \( -name '*.py' -o -name '*.js' -o -name '*.css' -o -name '*.html' \) -print)"
test -z "$(grep -Ein 'python|chromium|firefox|webview' /etc/systemd/system/deskpet*.service || :)"
test ! -e /opt/deskpet/current/deskpet/server.py
test ! -e /opt/deskpet/current/deskpet/web
test -z "$(dpkg-query -W -f='${binary:Package}\n' | grep -Ei '^(chromium|firefox|libwebkit|libqt[56]webengine|libqt6widgets|libqt6gui|python3-pyside|lightdm|xserver-xorg-core)' || :)"
echo NO_BROWSER_PACKAGES_OK
grep -q ' quiet splash ' /boot/firmware/cmdline.txt
grep -q ' resize ' /boot/firmware/cmdline.txt
test "$(wc -l </boot/firmware/cmdline.txt)" = 1
test "$(readlink /etc/localtime)" = /usr/share/zoneinfo/Asia/Seoul
test "$(plymouth-set-default-theme)" = momo
test -s /usr/share/plymouth/themes/momo/portrait.png
locale -a | grep -ixq ko_KR.utf8
test "$(readlink /etc/systemd/system/default.target)" = /usr/lib/systemd/system/multi-user.target
grep -q '^ConditionPathExists=!/opt/deskpet/current$' /etc/systemd/system/getty@tty1.service.d/90-deskpet.conf
for name in lightdm.service userconfig.service ssh.service ssh.socket saned.socket fio.service vncserver-virtuald.service vncserver-x11-serviced.service; do
    test "$(readlink "/etc/systemd/system/$name")" = /dev/null
done
for user in root deskpet deskpet-display; do
    getent shadow "$user" | cut -d: -f2 | grep -q '^[!*]'
done
for f in /opt/deskpet/current/momo /usr/local/lib/deskpet/{deskpet-admin,deskpet-control,deskpet-update}; do
    if ldd "$f" 2>&1 |grep -E 'not found|libpython|libQt|libwebkit'; then exit 8; fi
done
echo NATIVE_RUST_EXECUTABLES_OK
test -x /opt/deskpet-openbot/node && test -s /opt/deskpet-openbot/server.mjs
test -x /opt/deskpet-model/llama-server && test -s /opt/deskpet-model/Qwen3-0.6B-Q8_0.gguf
test "$(id -u deskpet-openbot)" != 0 && test "$(id -u deskpet-model)" != 0
test -S /run/deskpet-openbot.sock
test "$(stat -c %a /run/deskpet-openbot.sock)" = 600
test "$(stat -c %U /run/deskpet-openbot.sock)" = deskpet
test ! -e /var/lib/deskpet/openbot.token
test "$(systemctl show -p ActiveState --value deskpet-model.service)" = inactive
test "$(systemctl show -p ActiveState --value deskpet-openbot.service)" = inactive
echo OPENBOT_PRIVATE_DORMANT_OK
echo ARM_STATIC_OK
