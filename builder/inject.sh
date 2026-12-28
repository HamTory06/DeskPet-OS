#!/bin/sh
# VM verification only. The caller uses a disposable overlay, never the final SD image.
set -eu
grep -qa "linux,dummy-virt" /sys/firmware/devicetree/base/compatible
grep -qw "deskpet.mode=$1" /proc/cmdline
test -b /dev/vda2 && test "$(pwd)" = / || exit 1
cd /root
tar -xf run/build/qemu-modules.tar
mkdir -p etc/systemd/system/deskpet-kiosk.service.d
cat > etc/systemd/system/deskpet-kiosk.service.d/99-virtual-display.conf <<'EOF'
[Service]
Environment=WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
EOF
mkdir -p usr/local/share/deskpet-probe
cp run/build/probe.sh run/build/check.sh run/build/guest_client.py usr/local/share/deskpet-probe/
if [ -f run/build/next-momo ]; then
    cp run/build/next-momo usr/local/share/deskpet-probe/next-momo
fi
cat > etc/systemd/system/deskpet-probe.service <<'EOF'
[Unit]
Description=Disposable virtual appliance acceptance
After=deskpet.service deskpet-kiosk.service
[Service]
Type=exec
ExecStart=/bin/bash /usr/local/share/deskpet-probe/probe.sh
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyAMA0
RuntimeMaxSec=660
ExecStopPost=/usr/bin/systemctl --no-block poweroff
EOF
if [ "$1" = reboot ]; then
    # A confirmed power action is part of this test. Never issue a second
    # request from ExecStopPost and mistake the fallback for the tested path.
    sed -i -e '/^ExecStopPost=/d' -e '/^\[Unit\]/a OnFailure=poweroff.target' etc/systemd/system/deskpet-probe.service
fi
ln -sf ../deskpet-probe.service etc/systemd/system/multi-user.target.wants/deskpet-probe.service
# No Pi EEPROM peripheral, SD swap setup or virtual network in this VM.
for u in rpi-eeprom-update.service systemd-zram-setup@zram0.service rpi-zram-writeback.service \
   rpi-resize-swap-file.service rpi-resize.service fstrim.service fstrim.timer rpi-zram-writeback.timer serial-getty@ttyAMA0.service; do
    ln -sf /dev/null "etc/systemd/system/$u"
done
if [ "$1" = imager ]; then
    # Pi Imager 2.x fixture. A locked test user and open network, no password or real AP.
    printf 'instance-id: rpi-imager-1798426800000\n' > boot/firmware/meta-data
    sed -i 's/$/ ds=nocloud;i=rpi-imager-1798426800000/' boot/firmware/cmdline.txt
    cat > boot/firmware/user-data <<'EOF'
#cloud-config
manage_resolv_conf: false
hostname: momo-qa
user:
  name: "imagerfixture"
  shell: /bin/bash
  lock_passwd: true
  sudo: null
EOF
    cat > boot/firmware/network-config <<'EOF'
network:
  version: 2
  ethernets:
    eth0:
      dhcp4: true
      dhcp6: true
      optional: true
  wifis:
    wlan0:
      dhcp4: true
      regulatory-domain: "KR"
      access-points:
        "Momo-Imager-Fixture":
          auth:
            key-management: none
      optional: true
EOF
fi
