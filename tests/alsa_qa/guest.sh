#!/bin/sh
set -eu
[ "$$" = 1 ] || exit 1
export PATH=/bin
/bin/busybox --install -s /bin
exec </dev/console >/dev/console 2>&1
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
test "$(uname -m)" = aarch64
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
grep -qw 'deskpet.alsa_qa=1' /proc/cmdline
abort() {
    echo ALSA_INIT_EXIT
    sync
    poweroff -f
}
trap abort EXIT
test "$(ls /sys/class/net)" = lo
test ! -d /dev/snd
card=Loopback
if grep -qw 'deskpet.alsa_rust=1' /proc/cmdline; then
    card=ReSpeakerLite
fi
for module in /modules/*.ko; do
    case "$module" in
        *snd-aloop.ko) insmod "$module" index=0 id="$card" pcm_substreams=1 ;;
        *) insmod "$module" ;;
    esac
done
test -e /sys/module/snd_aloop
test "$(readlink -f /sys/class/sound/card0/device/driver/module)" = /sys/module/snd_aloop
test "$(cat /proc/asound/card0/id)" = "$card"
grep -q 'Loopback' /proc/asound/cards
test ! -e /sys/class/sound/card1
i=0
while [ ! -b /dev/vda2 ]; do
    i=$((i+1))
    test "$i" -lt 100 || exit 1
    sleep .1
done
test ! -e /dev/vdb
mount -t ext4 -o ro,noload /dev/vda2 /root
mount -t tmpfs -o mode=1777 tmpfs /root/tmp
mount -t tmpfs -o mode=0755 tmpfs /root/run
if [ "$card" = ReSpeakerLite ]; then
    base64 -d /viewer-qa >/root/tmp/alsa-qa
    chmod 755 /root/tmp/alsa-qa
    set -- /tmp/alsa-qa
else
    cp /viewer-qa /root/tmp/qa.py
    chmod 755 /root/tmp/qa.py
    set -- /usr/bin/python3 -IBu /tmp/qa.py
fi
for tree in dev sys proc;do mount -o bind "/$tree" "/root/$tree";done
mkdir -p /root/dev/pts /root/dev/shm
mount -t devpts devpts /root/dev/pts
mount -t tmpfs -o mode=1777 tmpfs /root/dev/shm
chroot /root /usr/bin/chgrp audio /dev/snd/*
chroot /root /usr/bin/chmod 660 /dev/snd/*
export LC_ALL=C.UTF-8 HOME=/tmp
chroot /root /usr/bin/env PATH="/usr/bin:/usr/sbin:/bin:/sbin" /usr/sbin/runuser -u deskpet-display -- "$@"
echo ALSA_OK
