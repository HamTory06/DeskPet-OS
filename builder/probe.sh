#!/bin/bash
# Disposable QEMU systemd guest only. No physical power device is operated.
set -Eeuo pipefail
export LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 SYSTEMD_PAGER=cat SYSTEMD_COLORS=0
mode=$(sed -n 's/.*deskpet.mode=\([^ ]*\).*/\1/p' /proc/cmdline)
case "$mode" in probe|imager|reboot|smoke|input) ;; *) exit 2;; esac
test -b /dev/vda2 && test -r /usr/local/share/deskpet-probe/check.sh
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
echo "TEST START $mode $(uname -m) $(uname -r)"
debug() {
    rc=$?
    if [ "$rc" != 0 ]; then
        echo "TEST FAILURE $rc"
        systemctl --failed --no-pager | head -22 || :
        journalctl -b -u 'deskpet-control@*' -u deskpet.service -u deskpet-kiosk.service \
           -u deskpet-recover.service -u deskpet-control.socket --no-pager -n 42 -o cat || :
        journalctl -b _UID="$(id -u deskpet-display)" --no-pager -n 22 -o cat || :
    fi
}
trap debug EXIT
cd /opt/deskpet/current
if [ "$mode" = imager ]; then
    timeout 175 cloud-init status --wait || :
    journalctl --no-pager -b -u cloud-init-local.service -u cloud-init-network.service -n 18 -o cat
fi
for unit in deskpet.service deskpet-recover.service deskpet-kiosk.service deskpet-control.socket; do
    systemctl show "$unit" -p ActiveState -p SubState -p Result -p NRestarts -p MainPID
done
bash /usr/local/share/deskpet-probe/check.sh
systemd-analyze verify --man=no deskpet.target deskpet.service deskpet-control.socket deskpet-control@sample.service \
   deskpet-recover.service deskpet-radio.service deskpet-kiosk.service
echo 'UNITS_OK'
if [ "$mode" = imager ]; then
    cloud-init status --long
    test "$(id -u imagerfixture)" = 1000
    test "$(hostname)" = momo-qa
    echo 'IMAGER_USER_OK'
    test -f /run/NetworkManager/system-connections/netplan-wlan0-Momo-Imager-Fixture.nmconnection
    grep -qsF 'ssid=Momo-Imager-Fixture' /run/NetworkManager/system-connections/netplan-wlan0-Momo-Imager-Fixture.nmconnection
    test "$(cat /var/lib/cloud/data/instance-id)" = rpi-imager-1798426800000
    echo 'IMAGER_NETWORK_OK'
fi
systemctl is-active --quiet deskpet.service
systemctl is-active --quiet deskpet.target
if systemctl is-active --quiet getty@tty1.service; then echo TTY_CONFLICT; exit 2; fi
if ss -Hntl | awk '$4 ~ /:(22|5900|6566|9174)$/ { found=1 } END {exit !found}'; then exit 2; fi
echo 'REMOTE_SERVICE_PORTS_CLOSED'
test "$(ps -o user:32= -p "$(systemctl show --value -p MainPID deskpet.service)" | xargs)" = deskpet
display_id=$(id -u deskpet-display)
rt=/run/user/$display_id
display() {
    runuser -u deskpet-display -- env XDG_RUNTIME_DIR="$rt" WAYLAND_DISPLAY=wayland-0 "$@"
}
ready() {
    python3 -B - <<'PY'
from deskpet.ipc import Client
import time
c=Client()
for i in range(90):
    try:
        if c.request("health").get("display"):
            print("ARM_QT_READY")
            break
    except Exception:
        pass
    time.sleep(1)
else: raise SystemExit("Native panel did not paint")
PY
}
ready
sleep 2
systemctl is-active --quiet deskpet-kiosk.service
test -S /run/deskpet-session/momo.sock
test "$(stat -c %a /run/deskpet-session/momo.sock)" = 660
test "$(stat -c %U /run/deskpet-session/momo.sock)" = deskpet
panel=$(pgrep -u "$display_id" -f '^/usr/bin/python3 -B -s -m deskpet --panel$' | head -1)
test -n "$panel"
grep -q 'libQt6Widgets.so' "/proc/$panel/maps"
grep -q 'libQt6Gui.so' "/proc/$panel/maps"
test "$(grep -icE 'qt.*webengine|webkit|chromium|firefox' "/proc/$panel/maps" || :)" = 0
if pgrep -x 'chromium|firefox|WebKitWebProcess' >/dev/null; then exit 3; fi
test -z "$(ss -Hlnpt |grep -E 'python|:9174\b'||:)"
echo 'NATIVE_QT_WIDGETS_UNIX_SOCKET_OK'
display wlr-randr
if [ "$mode" = reboot ]; then display wlr-randr | grep -q "Transform: 270"; else display wlr-randr | grep -q "Transform: 90"; fi
display grim "$rt/deskpet.png"
echo "ARM_SCREENSHOT_BEGIN"
base64 "$rt/deskpet.png"
echo "ARM_SCREENSHOT_END"
python3 - "$rt/deskpet.png" "$mode" <<'PY'
import sys
from PIL import Image
i=Image.open(sys.argv[1]).convert("RGB")
print("ARM_SCREEN",i.size,i.getextrema())
assert i.size==(800,480)
assert i.getextrema()[1][1]>130
# The startup card and the restored reminder are different screens.
# Verify text, the light surface and the blue action button where it belongs.
alert=sys.argv[2]=="reboot"
def count(box,rule):
    return sum(n for n,(r,g,b) in i.crop(box).getcolors(800*480) if rule(r,g,b))
blue=count((505,324,710,396) if alert else (338,232,735,320),
           lambda r,g,b:b>175 and b-g>55 and r<80)
ink=count((95,95,522,264) if alert else (336,119,724,238),
          lambda r,g,b:max(r,g,b)<128)
paper=count((105,103,690,331) if alert else (338,91,726,240),
            lambda r,g,b:min(r,g,b)>215)
print("ARM_VIEW", "restored-alert" if alert else "first-setup", blue, ink, paper)
assert blue>3500 and ink>600 and paper>29000
if alert:
    assert count((0,0,800,58),lambda r,g,b:max(r,g,b)<70)>42000
else:
    assert count((112,121,314,276),lambda r,g,b:g>180 and b>150 and r<138)>170
PY
echo KIOSK_OK
python3 -IB /usr/local/lib/deskpet/doctor.py > /run/qa-hardware.json
python3 - <<'PY'
import json
from pathlib import Path
h=json.loads(Path("/run/qa-hardware.json").read_text())
assert h["server"] and h["panel_ready"]
assert h["services"]["ssh"]!="active" and h["services"]["ssh.socket"]!="active"
print("DOCTOR_OK",h["version"],h["configured_degrees"])
PY
# Native service acceptance.
python3 - "$mode" <<'PY'
from pathlib import Path
from deskpet.ipc import Client
from deskpet import Problem
import time,sys,subprocess
mode=sys.argv[1]
client=Client()
def action(op,**args):
    result=client.request("action",{"action":op,**args})
    assert result.get("ok"),op
    return result
s=client.request("state")
assert not s["simulator"] and not s["config"]["openai"] and not s["config"]["mic"] and not s["config"]["camera"]
assert s["budget"]["tokens"]==0 and s["notebookAvailable"]
if mode=="reboot":
    assert s["setup"] and any(i["title"]=="부팅 복구" for i in s["items"])
    assert s["alerts"] and s["config"]["rotation"]==270 and s["config"]["volume"]==36
    print("REBOOT_READBACK_OK",flush=True)
    p=action("power",mode="reboot")["pending"]
    action("confirm",id=p["id"],allow=False)
    assert client.request("health")["ok"]
    print("POWER_DENIAL_OK",flush=True)
else:
    assert not s["setup"] and not s["items"]
    action("setup")
    action("settings",values={"rotation":270,"volume":36})
    action("planner",name="desk_add",arguments=dict(kind="memory",title="부팅 복구"))
    action("planner",name="timer",arguments=dict(seconds=1,title="시작 알림"))
    time.sleep(3)
    assert client.request("state")["alerts"]
    print("ARM_STORAGE_OK",flush=True)
    before=client.request("health")["instance"]
    started=time.monotonic()
    subprocess.run(["systemctl","kill","--kill-whom=main","--signal=SIGKILL","deskpet.service"],check=True)
    for i in range(90):
        try:
            if client.request("health")["instance"]!=before:break
        except Problem:pass
        time.sleep(1)
    else:raise RuntimeError("No new process")
    s=client.request("state")
    assert s["setup"] and s["alerts"] and any(i["title"]=="부팅 복구" for i in s["items"])
    print("ARM_RESTART_READBACK_OK",round(time.monotonic()-started,2),"s",flush=True)
PY
systemctl show deskpet.service -p NRestarts -p MemoryCurrent -p CPUUsageNSec
if [ "$mode" != reboot ];then
    test "$(systemctl show --value -p NRestarts deskpet.service)" = 1
    ready
    echo "ARM_KIOSK_REJOIN_OK"
fi
if [ "$mode" = probe ];then
    cd /run
    install -d -m 0700 update-test
    cd update-test
    openssl genpkey -algorithm ED25519 -out fixture.key
    openssl pkey -in fixture.key -pubout -out /etc/deskpet/update-public.pem
    cp -a /opt/deskpet/releases/1.0 candidate
    sed -i 's/^VERSION = "1.0"$/VERSION = "1.0.1"/' candidate/deskpet/__init__.py
    ota=/usr/local/lib/deskpet/ota.py
    python3 -IB "$ota" build candidate 1.0.1 sample.zip --key fixture.key
    python3 -IB "$ota" verify sample.zip
    python3 -IB "$ota" apply sample.zip
    test "$(readlink /opt/deskpet/current)" = releases/1.0.1
    python3 -IB "$ota" rollback
    test "$(readlink /opt/deskpet/current)" = releases/1.0
    cp sample.zip changed.zip
    printf 'test' >> changed.zip
    if python3 -IB "$ota" verify changed.zip --signature sample.zip.sig; then exit 9; fi
    test "$(readlink /opt/deskpet/current)" = releases/1.0
    echo 'ARM_REJECT_TAMPERED_OK'
    rm -f /etc/deskpet/update-public.pem fixture.key
    echo 'ARM_SIGNED_UPDATE_ROLLBACK_OK'
fi
systemctl --failed --no-pager | head -22
test -z "$(systemctl --failed --no-legend --plain --no-pager)"
if [ "$mode" = reboot ]; then
    cd /opt/deskpet/current
    python3 -B - <<'PY'
from deskpet.ipc import Client
client=Client()
p=client.request("action",dict(action="power",mode="poweroff"))["pending"]
assert client.request("action",dict(action="confirm",id=p["id"],allow=True))["ok"]
print("POWER_REQUEST_OK\nDESKPET_TEST_OK reboot",flush=True)
PY
else
    echo "DESKPET_TEST_OK $mode"
fi
