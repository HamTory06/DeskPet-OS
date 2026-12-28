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
test -f /opt/deskpet/current/deskpet/native_ui.py
test ! -e /opt/deskpet/current/deskpet/server.py
test ! -e /opt/deskpet/current/deskpet/web
test -z "$(dpkg-query -W -f='${binary:Package}\n' | grep -Ei '^(chromium|firefox|libwebkit|libqt[56]webengine|lightdm|xserver-xorg-core)' || :)"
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
cd /opt/deskpet/current
python3 -B -s - <<'PY'
from deskpet import VERSION
from deskpet.app import DeskPet
from deskpet.realtime import session
import platform,websockets
from PySide6 import QtCore,QtWidgets,QtSvg
from deskpet.native_ui import MomoWindow
from deskpet.native_setup import WelcomePage
from deskpet.native_dock import Dock
from deskpet.native_material import Transition
from deskpet.native_options import SettingsPage
from deskpet.native_book import BookPage
from deskpet.native_chat import ChatPage
print("QT_WIDGETS",QtCore.qVersion(),MomoWindow.__name__)
assert platform.machine()=="aarch64"
assert session(True,True)["audio"]["input"]["format"]["rate"]==24000
print("ARM runtime",VERSION,platform.python_version(),"websockets",websockets.__version__)
PY
echo 'ARM_STATIC_OK'
