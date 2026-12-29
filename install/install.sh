#!/bin/bash
# Install into a dedicated Raspberry Pi OS Trixie machine or the offline builder VM.
# This command does not flash media, reboot, stop a desktop or accept a password.
set -Eeuo pipefail
umask 022
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
export LC_ALL=C.UTF-8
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
for app in momo deskpet-admin deskpet-update deskpet-control; do
    test -f "payload/$app" && test ! -L "payload/$app" || exit 2
done
test "$(cat payload/VERSION)" = 1.0.3
test -s install/portrait.png && test -s install/momo.png
# An existing Pi can use its own remote engine without these two large files.
# The factory image always contains a complete native inference path.
agent=DeskPet-OpenBot-1.0-linux-arm64.tar.xz
model=DeskPet-Model-1.0-linux-arm64.tar.gz
embedded=
for location in payload/engines . ..; do
    if [ -e "$location/$agent" ] || [ -e "$location/$model" ]; then
        test -f "$location/$agent" && test ! -L "$location/$agent"
        test -f "$location/$model" && test ! -L "$location/$model"
        pins=$PWD/install/embedded-ai.txt
        test "$(wc -l < "$pins")" = 2
        grep -Fq "  $agent" "$pins" && grep -Fq "  $model" "$pins" || exit 2
        ( cd "$location"; sha256sum --strict --check "$pins" )
        embedded=$location
        break
    fi
done
if [ "$image" = 1 ] && [ -z "$embedded" ]; then
    echo "Verified OpenBot and local model archives are required for the OS image."
    exit 2
fi
if [ -n "$embedded" ]; then
    for path in /opt/deskpet-openbot /opt/deskpet-model; do
        if [ -e "$path" ] || [ -L "$path" ]; then echo "Existing engine path $path"; exit 2; fi
    done
    for user in deskpet-openbot deskpet-model; do
        if getent passwd "$user" >/dev/null || getent group "$user" >/dev/null; then
            echo "Existing system account $user requires review."; exit 2
        fi
    done
    for utility in tar xz gzip; do command -v "$utility" >/dev/null; done
fi
for unit in deskpet-openbot.socket deskpet-openbot.service deskpet-model.service sockets.target.wants/deskpet-openbot.socket; do
    if [ -e /etc/systemd/system/"$unit" ] || [ -L /etc/systemd/system/"$unit" ]; then
        echo "Existing service definition $unit"; exit 2
    fi
done
# A copy in a private staging directory also supports FAT and exFAT installer media.
stage=$(mktemp -d /run/deskpet.admin.XXXXXXXX)
trap 'rm -f "$stage/deskpet-admin"; rmdir "$stage"' EXIT
install -m 0755 payload/deskpet-admin "$stage/deskpet-admin"
admin=$stage/deskpet-admin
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
    apt-get install -y --no-install-recommends labwc wlr-randr libseat1 libegl1 libgl1-mesa-dri \
      libwayland-client0 libwayland-cursor0 libxkbcommon0 fonts-noto-cjk fonts-dejavu-core \
      dbus-user-session libpam-systemd rpicam-apps-lite network-manager \
      locales plymouth plymouth-themes initramfs-tools openssl alsa-utils rfkill libgomp1 libstdc++6
fi
for cmd in labwc wlr-randr nmcli rpicam-still arecord aplay update-initramfs openssl; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd"; exit 2; }
done
test -s /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc
"$admin" check-boot
install -d -m 0755 /usr/local/lib/deskpet /etc/deskpet /opt/deskpet/releases
install -d -o root -g root -m 0700 /opt/deskpet/.ota /var/lib/deskpet-updates
target=/opt/deskpet/releases/1.0.3
test ! -e "$target"
if [ "$image" = 0 ]; then
    test ! -e /etc/pam.d/deskpet && test ! -e /etc/systemd/system/deskpet.service || {
        echo "DeskPet integration files already present. No system files replaced."; exit 2; }
    "$admin" save
    trap 'echo "Installation stopped. Boot configuration backup: /var/backups/deskpet-pre-install. Run sudo /usr/local/lib/deskpet/deskpet-admin restore-boot before reboot." >&2' ERR
fi
groupadd --system deskpet-view
useradd --system --user-group -M -d /var/lib/deskpet -s /usr/sbin/nologin -G video,render,gpio,deskpet-view deskpet
useradd --system --user-group -M -d /var/lib/deskpet-display -s /usr/sbin/nologin -G audio,render,deskpet-view deskpet-display
install -d -o deskpet -g deskpet-view -m 0700 /var/lib/deskpet
install -d -o deskpet-display -g deskpet-display -m 0700 /var/lib/deskpet-display
if [ -n "$embedded" ]; then
    useradd --system --user-group -M -d /nonexistent -s /usr/sbin/nologin deskpet-openbot
    useradd --system --user-group -M -d /nonexistent -s /usr/sbin/nologin deskpet-model
    install -d -m 0755 /opt/deskpet-openbot /opt/deskpet-model
    tar --no-same-owner --no-same-permissions --strip-components=1 -xJf "$embedded/$agent" -C /opt/deskpet-openbot
    tar --no-same-owner --no-same-permissions --strip-components=1 -xzf "$embedded/$model" -C /opt/deskpet-model
    test -z "$(find /opt/deskpet-openbot /opt/deskpet-model -not -type f -not -type d -print -quit)"
    find /opt/deskpet-openbot /opt/deskpet-model -type d -exec chmod 0755 '{}' +
    find /opt/deskpet-openbot /opt/deskpet-model -type f -exec chmod 0644 '{}' +
    chmod 0755 /opt/deskpet-openbot/node /opt/deskpet-model/llama-server
    test -s /opt/deskpet-openbot/server.mjs
    test -s /opt/deskpet-model/Qwen3-0.6B-Q8_0.gguf
    for app in /opt/deskpet-openbot/node /opt/deskpet-model/llama-server; do
        if LD_LIBRARY_PATH=/opt/deskpet-model ldd "$app" 2>&1 |grep -F 'not found'; then exit 9; fi
    done
    install -m 0644 install/embedded-ai.txt /etc/deskpet/
    echo OPENBOT_PACKS_INSTALLED
fi
install -d -m 0755 "$target/licenses"
install -m 0755 payload/momo "$target/momo"
install -m 0644 payload/VERSION "$target/VERSION"
for f in payload/licenses/*; do
    test -f "$f" && test ! -L "$f"
    case "$f" in *.txt|*.md|*.json) install -m 0644 "$f" "$target/licenses/" ;; *) exit 5 ;; esac
done
ln -s releases/1.0.3 /opt/deskpet/current
install -m 0755 payload/{deskpet-control,deskpet-update,deskpet-admin} install/radio.sh /usr/local/lib/deskpet/
install -m 0644 install/deskpet-pam.conf /etc/pam.d/deskpet
install -m 0644 install/*.service install/*.socket install/*.target /etc/systemd/system/
"$admin" install-boot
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
install -m 0644 install/{momo,portrait}.png "$theme/"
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
    if [ ! -f /usr/lib/python3/dist-packages/cloudinit/config/cc_netplan_nm_patch.py ]; then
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
    "$admin" image-brand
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
if [ -n "$embedded" ]; then
    ln -s ../deskpet-openbot.socket /etc/systemd/system/sockets.target.wants/deskpet-openbot.socket
fi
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
test "$(runuser -u deskpet -- ./momo --version)" = "1.0.3"
echo "NATIVE_RUST_INSTALLED 1.0.3"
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
