#!/bin/bash
# Install into a dedicated Raspberry Pi OS Trixie machine or the offline builder VM.
# This command does not flash media, reboot, stop a desktop or accept a password.
set -Eeuo pipefail
umask 022
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
export LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1
cd "$(dirname "$(readlink -f "$0")")/.."
image=0
case "${1:-}" in
  --image)
    test -f /run/build/guest.sh && test "$(findmnt -n -o SOURCE /)" = /dev/vda2 &&
      grep -qw 'deskpet.mode=install' /proc/cmdline || exit 2
    image=1
    ;;
  --skip-apt) ;;
  "") ;;
  *) echo "usage: sudo bash install/install.sh [--skip-apt]"; exit 2 ;;
esac
test "$(id -u)" = 0 || { echo 'Run the installer with sudo.'; exit 2; }
test "$(dpkg --print-architecture)" = arm64
grep -q '^VERSION_CODENAME=trixie$' /etc/os-release
test -f /boot/firmware/bcm2712-rpi-5-b.dtb
test -f deskpet/__main__.py
test -f deskpet/native_ui.py
test -f deskpet/native_dock.py
test -f deskpet/native_material.py
test -f deskpet/native_bridge.py
test -f deskpet/native_audio.py
test -f vendor/websockets-17.1.zip
test ! -e /opt/deskpet/current && test ! -L /opt/deskpet/current || {
    echo "An installation already exists. Use a signed application update."; exit 2; }
for account in deskpet deskpet-display; do
    if getent passwd "$account" >/dev/null; then
        echo "Existing system account $account requires review."; exit 2
    fi
done
if getent group deskpet-view >/dev/null; then echo "Existing deskpet-view group."; exit 2; fi
if [ "$#" -eq 0 ]; then
    apt-get update
    apt-get install -y --no-install-recommends python3-pyside6.qtwidgets python3-pyside6.qtsvg labwc wlr-randr libseat1 \
      qt6-wayland qt6-qpa-plugins qt6-svg-plugins libegl1 libgl1-mesa-dri \
      python3 python3-dbus python3-libgpiod python3-pil fonts-noto-cjk fonts-dejavu-core \
      dbus-user-session libpam-systemd rpicam-apps-lite network-manager \
      locales plymouth plymouth-themes initramfs-tools openssl alsa-utils rfkill
fi
for cmd in labwc wlr-randr python3 nmcli rpicam-still arecord aplay update-initramfs openssl; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd"; exit 2; }
done
python3 -IB -c 'import PIL, gpiod, dbus, ssl, sqlite3; from shiboken6 import isValid; from PySide6 import QtCore,QtWidgets,QtSvg'
python3 -IB - <<'PY'
from pathlib import Path
import sys
sys.path.insert(0,"install")
from boot import render
f=Path("/boot/firmware")
render((f/"config.txt").read_text(),(f/"cmdline.txt").read_text())
PY
install -d -m 0755 /usr/local/lib/deskpet /etc/deskpet /opt/deskpet/releases
target=/opt/deskpet/releases/1.0
test ! -e "$target"
if [ "$image" = 0 ]; then
    test ! -e /etc/pam.d/deskpet && test ! -e /etc/systemd/system/deskpet.service || {
        echo "DeskPet integration files already present. No system files replaced."; exit 2; }
    python3 -IB install/restore.py save
    trap 'echo "Installation stopped. Boot configuration backup: /var/backups/deskpet-pre-install. Run sudo python3 -IB install/restore.py restore-boot before reboot." >&2' ERR
fi
groupadd --system deskpet-view
useradd --system --user-group -M -d /var/lib/deskpet -s /usr/sbin/nologin -G video,render,gpio,deskpet-view deskpet
useradd --system --user-group -M -d /var/lib/deskpet-display -s /usr/sbin/nologin -G audio,render,deskpet-view deskpet-display
install -d -o deskpet -g deskpet-view -m 0700 /var/lib/deskpet
install -d -o deskpet-display -g deskpet-display -m 0700 /var/lib/deskpet-display
install -d -m 0755 "$target"/{deskpet,vendor}
install -m 0644 deskpet/*.py "$target/deskpet/"
install -m 0644 vendor/websockets-17.1.zip vendor/websockets-LICENSE.txt "$target/vendor/"
install -d -m 0755 "$target/vendor/licenses"
install -m 0644 vendor/licenses/*.txt "$target/vendor/licenses/"
ln -s releases/1.0 /opt/deskpet/current
install -m 0755 install/{control.py,kiosk.py,ota.py,radio.sh,restore.py,doctor.py} /usr/local/lib/deskpet/
install -m 0644 install/deskpet-pam.conf /etc/pam.d/deskpet
install -m 0644 install/*.service install/*.socket install/*.target /etc/systemd/system/
python3 -IB install/boot.py
sed -i 's/^# *ko_KR.UTF-8 UTF-8/ko_KR.UTF-8 UTF-8/' /etc/locale.gen
if ! locale -a | grep -ixq 'ko_KR.utf8'; then
    localedef -i ko_KR -f UTF-8 ko_KR.UTF-8
fi
printf 'LANG=ko_KR.UTF-8\n' > /etc/locale.conf
ln -snf /usr/share/zoneinfo/Asia/Seoul /etc/localtime
printf 'Asia/Seoul\n' > /etc/timezone
theme=/usr/share/plymouth/themes/momo
install -d -m 0755 "$theme"
install -m 0644 install/momo.{script,plymouth} "$theme/"
python3 -IB install/logo.py "$theme"
plymouth-set-default-theme momo
install -d /etc/initramfs-tools/conf.d
# The build kernel is virtual. Never infer Pi drivers with MODULES=dep on it.
printf 'MODULES=most\n' > /etc/initramfs-tools/conf.d/deskpet
cat >> /etc/initramfs-tools/modules <<'EOF'

# DeskPet 21687 early DRM
vc4
drm-rp1-dsi
waveshare-panel-regulator
panel-waveshare-dsi
EOF
if [ "$image" = 1 ]; then
    # Keep Pi Imager's NoCloud support and the factory placeholder UID 1000.
    # Users who skip Imager customisation have no interactive default account.
    printf '#cloud-config\nusers: []\ndisable_root: true\nssh_pwauth: false\n' > /boot/firmware/user-data
    # Drop a stale upstream reference only when the companion module is absent.
    if ! python3 -IB -c 'import importlib.util,sys; sys.exit(importlib.util.find_spec("cloudinit.config.cc_netplan_nm_patch") is None)'; then
        sed -i '/^  - netplan_nm_patch$/d' /etc/cloud/cloud.cfg
    fi
    printf 'momo\n' > /etc/hostname
    sed -i 's/^127\.0\.1\.1.*/127.0.1.1\tmomo/' /etc/hosts
    printf 'DeskPet OS 1.0\n' > /etc/issue
    rm -f /etc/sudoers.d/010_wiz-nopasswd /var/lib/userconf-pi/autologin \
        /etc/systemd/system/getty@tty1.service.d/autologin.conf
    usermod -L -s /usr/sbin/nologin pi
    passwd --lock root
    # Preserve Debian compatibility identifiers for package tools. Brand the appliance.
    python3 -IB - <<'PY'
from pathlib import Path
f=Path("/etc/os-release")
contents=f.read_text().splitlines()
fields={"PRETTY_NAME":'"DeskPet OS 1.0"', "NAME":'"DeskPet OS"',
        "VARIANT":'"Momo for Raspberry Pi 5"',"VARIANT_ID":"deskpet","IMAGE_ID":"deskpet","IMAGE_VERSION":'"1.0"'}
body=[x for x in contents if x.partition("=")[0] not in fields]
dest=f.with_name(".deskpet-os-release")
dest.write_text("\n".join([*(k+"="+v for k,v in fields.items()),*body])+"\n")
dest.replace(f)
PY
    install -d /etc/systemd/system-generators
    ln -sfn /dev/null /etc/systemd/system-generators/systemd-ssh-generator
    for name in ssh.service ssh.socket sshswitch.service avahi-daemon.service avahi-daemon.socket \
         cups.service cups.path cups.socket cups-browsed.service bluetooth.service rpcbind.socket \
         rpcbind.service nfs-client.target wayvnc.service NetworkManager-wait-online.service \
         glamor-test.service rp1-test.service saned.socket fio.service vncserver-virtuald.service \
         vncserver-x11-serviced.service rpi-usb-gadget-ics.service systemd-networkd-wait-online.service; do
        ln -sfn /dev/null "/etc/systemd/system/$name"
    done
fi
# Imager's /usr/bin/cancel-rename enables tty1. A mask would break cloud-init.
# Let the operation succeed and skip the actual login prompt in kiosk mode.
install -d /etc/systemd/system/getty@tty1.service.d
printf '[Unit]\nConditionPathExists=!/opt/deskpet/current\n' > /etc/systemd/system/getty@tty1.service.d/90-deskpet.conf
for name in userconfig.service lightdm.service; do
    ln -sfn /dev/null "/etc/systemd/system/$name"
done
ln -sfn /usr/lib/systemd/system/multi-user.target /etc/systemd/system/default.target
install -d /etc/systemd/system/{deskpet.target.wants,sockets.target.wants}
for name in deskpet.service deskpet-kiosk.service deskpet-radio.service; do
    ln -sfn "../$name" "/etc/systemd/system/deskpet.target.wants/$name"
done
ln -sfn ../deskpet-control.socket /etc/systemd/system/sockets.target.wants/deskpet-control.socket
# Rebuild the Pi 5 initrd, including the logo, original resize_early hook and SD drivers.
kernel="$(find /usr/lib/modules -mindepth 1 -maxdepth 1 -name '*-rpi-2712' -printf '%f\n' | sort -V | tail -1)"
test -n "$kernel"
update-initramfs -u -k "$kernel"
cmp "/boot/initrd.img-$kernel" /boot/firmware/initramfs_2712
lsinitramfs /boot/firmware/initramfs_2712 > /run/deskpet-initrd-list
for file in momo.script portrait.png resize_early panel-waveshare-dsi.ko; do
    grep -Fq "$file" /run/deskpet-initrd-list || { echo "Missing initrd $file"; exit 1; }
done
rm -f /run/deskpet-initrd-list
cd /opt/deskpet/current
python3 -B -s -c 'from deskpet.app import DeskPet; from deskpet.native_ui import MomoWindow; from deskpet.native_setup import WelcomePage; from deskpet.native_dock import Dock; from PySide6 import QtCore; print("DeskPet OS 1.0 · Qt",QtCore.qVersion())'
if [ "$image" = 1 ]; then
    # Package postinst scripts can generate a second machine ID in /var/lib/dbus.
    # A generic disk must not seed the identity of every device flashed from it.
    install -d -m 0755 /var/lib/dbus
    ln -sfn /etc/machine-id /var/lib/dbus/machine-id
    printf 'uninitialized\n' >/etc/machine-id
    chmod 0444 /etc/machine-id
    test "$(readlink /var/lib/dbus/machine-id)" = /etc/machine-id
    test ! -e /var/lib/systemd/random-seed
    test ! -e /var/lib/NetworkManager/secret_key
else
    systemctl daemon-reload
    trap - ERR
    echo "Reboot when ready. Current desktop and SSH settings were not stopped."
fi
sync
echo "DESKPET_INSTALLED"
