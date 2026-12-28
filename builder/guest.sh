#!/bin/bash
# This is run by the builder in a VM, with only the target file attached.
set -euo pipefail
grep -qa "linux,dummy-virt" /sys/firmware/devicetree/base/compatible
grep -qw "deskpet.mode=$1" /proc/cmdline
cd /run/build
test "$(uname -m)" = aarch64
test "$(dpkg --print-architecture)" = arm64
test -e /boot/firmware/bcm2712-rpi-5-b.dtb
test -f /run/build/guest.sh
export DEBIAN_FRONTEND=noninteractive PYTHONDONTWRITEBYTECODE=1
case "$1" in
  prepare)
    test "$(findmnt -n -o SOURCE /)" = /dev/vda2
    resize2fs /dev/vda2
    df -h /
    # Coalesce initrd triggers. The final install regenerates the Pi 5 archive with the display driver.
    conf=/etc/initramfs-tools/update-initramfs.conf
    cp -a "$conf" /run/build/orig-init.conf
    printf '\nupdate_initramfs=no\n' >>"$conf"
    trap 'cp -a /run/build/orig-init.conf "$conf"' EXIT
    dpkg -i packages/*.deb
    cp -a /run/build/orig-init.conf "$conf"
    trap - EXIT
    test -z "$(dpkg --audit)"
    command -v labwc && command -v wlr-randr && command -v grim
    test -s /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc
    fc-match -f '%{family}\n' ':lang=ko'
    command -v arecord && command -v aplay
    if dpkg-query -W -f='${binary:Package}\n' | grep -E '^(chromium|firefox|libwebkit|libqt[56]webengine|lightdm|xserver-xorg-core|libqt6widgets|libqt6gui|libqt6quick|python3-pyside|libpyside|libshiboken)'; then exit 6; fi
    echo NATIVE_BASE_OK
    ;;
  install)
    /bin/bash install/install.sh --image
    ;;
  check)
    /bin/bash /run/build/check.sh
    ;;
  *) exit 2 ;;
esac
