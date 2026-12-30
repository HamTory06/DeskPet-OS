#!/bin/bash
# Disposable QEMU systemd guest only. No physical power device is operated.
set -Eeuo pipefail
export LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 SYSTEMD_PAGER=cat SYSTEMD_COLORS=0
export PYTHONPATH=/usr/local/share/deskpet-probe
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
           -u deskpet-recover.service -u deskpet-control.socket -u 'deskpet-apply@*' -u 'deskpet-rollback@*'  --no-pager -n 42 -o cat || :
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
   deskpet-recover.service deskpet-radio.service deskpet-kiosk.service \
   deskpet-apply@sample.service deskpet-rollback@1.0.5.service \
   deskpet-model.service deskpet-openbot.service deskpet-openbot.socket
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
from guest_client import Client
import time
c=Client()
for i in range(90):
    try:
        if c.request("health").get("display"):
            print("ARM_RUST_READY")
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
panel=$(pgrep -u "$display_id" -f '^/opt/deskpet/current/momo --panel$' | head -1)
test -n "$panel"
test "$(readlink "/proc/$panel/exe")" = /opt/deskpet/releases/1.0.5/momo
server=$(systemctl show --value -p MainPID deskpet.service)
test "$(readlink "/proc/$server/exe")" = /opt/deskpet/releases/1.0.5/momo
for process in "$panel" "$server"; do
    if grep -iE 'libpython|libQt|libwebkit|chromium|firefox' "/proc/$process/maps"; then exit 3; fi
done
if pgrep -x 'chromium|firefox|WebKitWebProcess' >/dev/null; then exit 3; fi
test -z "$(ss -Hlnpt |grep -E 'momo|:9174\b'||:)"
echo 'NATIVE_RUST_WAYLAND_UNIX_SOCKET_OK'
display wlr-randr
if [ "$mode" = reboot ]; then display wlr-randr | grep -q "Transform: 270"; else display wlr-randr | grep -q "Transform: 90"; fi
display grim "$rt/deskpet.png"
echo "ARM_SCREENSHOT_BEGIN"
base64 "$rt/deskpet.png"
echo "ARM_SCREENSHOT_END"
display grim -t ppm "$rt/proof.ppm"
python3 - "$rt/proof.ppm" "$mode" <<'PY'
import sys
with open(sys.argv[1],"rb") as f:
    assert f.readline().strip()==b"P6"
    assert list(map(int,f.readline().split()))==[800,480] and f.readline().strip()==b"255"
    pixels=f.read()
assert len(pixels)==800*480*3
def count(box,rule):
    x0,y0,x1,y1=box
    n=0
    for y in range(y0,y1):
        off=(y*800+x0)*3
        row=pixels[off:off+(x1-x0)*3]
        n+=sum(1 for pix in zip(row[::3],row[1::3],row[2::3]) if rule(*pix))
    return n
alert=sys.argv[2]=="reboot"
blue=count((300,215,745,423) if alert else (338,222,735,320),lambda r,g,b:b>175 and b-g>55 and r<80)
ink=count((100,95,595,264) if alert else (336,119,734,238),lambda r,g,b:max(r,g,b)<128)
paper=count((105,103,690,331) if alert else (338,91,726,240),lambda r,g,b:min(r,g,b)>207)
print("ARM_VIEW_800x480", "restored-alert" if alert else "first-setup", blue, ink, paper)
assert blue>1900 and ink>450 and paper>24000
if alert:
    assert count((0,0,800,50),lambda r,g,b:max(r,g,b)<90)>36000
else:
    assert count((100,120,328,300),lambda r,g,b:g>178 and b>148 and r<141)>130
PY
echo KIOSK_OK
/usr/local/lib/deskpet/deskpet-admin diagnose > /run/qa-hardware.json
python3 - <<'PY'
import json
from pathlib import Path
h=json.loads(Path("/run/qa-hardware.json").read_text())
assert h["server"] and h["panel_ready"] and h["native"]=="rust" and h["version"]=="1.0.5"
assert h["services"]["ssh"]!="active" and h["services"]["ssh.socket"]!="active"
print("DOCTOR_OK",h["version"],h["configured_degrees"])
PY
# Native service acceptance.
python3 - "$mode" <<'PY'
from pathlib import Path
from guest_client import Client
Problem=OSError
import time,sys,subprocess
mode=sys.argv[1]
client=Client()
def action(op,**args):
    result=client.request("action",{"action":op,**args})
    assert result.get("ok"),op
    return result
s=client.request("state")
assert not s["simulator"] and not s["config"]["openai"] and not s["config"]["mic"] and not s["config"]["camera"]
assert "budget" not in s and "usage" not in s and s["notebookAvailable"]
assert s["native"]=="rust" and s["version"]=="1.0.5"
assert s["config"]["language"]=="ko"
# Do not infer the pixel dimensions from the saved preference.
for _ in range(80):
    if s.get("displayInfo"):
        break
    time.sleep(.25)
    s=client.request("state")
disp=s["displayInfo"]
assert disp and disp["kind"]=="virtual" and (disp["width"],disp["height"])==(800,480)
assert disp["rotation"]==(270 if mode=="reboot" else 90) and "800x480" in disp["modes"]
assert s["config"]["displayOutput"]==s["config"]["displayMode"]=="auto"
print("ARM_LIVE_DISPLAY_OK",disp["width"],disp["height"],disp["rotation"],flush=True)
assert {p["provider"] for p in s["config"]["profiles"]}=={"openai","claude","gemini","gateway","lmstudio","ollama","openbot"}
assert not Path("/var/lib/deskpet/usage.sqlite3").exists()
print("RUST_CONNECTIONS_AND_NATIVE_STATE_OK",flush=True)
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
    assert len({r["id"] for r in s["capabilities"]})==116
    assert sum(row["permission"]=="local_only" for row in s["capabilities"])==36
    assert all(not r["available"] and not r["example"] for r in s["capabilities"] if r["permission"]=="local_only")
    def task(query,accept=None):
        action("chat",text=query)
        limit=time.monotonic()+40
        decided=False
        while time.monotonic()<limit:
            state=client.request("state")
            pending=state.get("pending")
            if pending is not None and not decided:
                assert accept is not None,query
                action("confirm",id=pending["id"],allow=accept)
                decided=True
            if not state["busy"]:
                assert decided==(accept is not None),query
                assert state["history"][-1]["role"]=="assistant",query
                return state["history"][-1]["text"]
            time.sleep(.18)
        raise RuntimeError("device request timeout")
    time.sleep(1.5)
    overview=task("기기 상태 알려줘")
    assert "CPU" in overview and "RAM" in overview,overview
    units=task("시스템 서비스 상태 알려줘")
    assert "assistant · active" in units and "display · active" in units,units
    original=client.request("state")["config"]
    manual="설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요."
    for query in ("설정 열어줘","화면 밝기 60%로 바꿔줘","마이크 켜줘","와이파이 설정 열어줘","설정 복원해줘","AI 제공자를 오픈봇으로 바꿔줘"):
        assert task(query)==manual,query
    assert client.request("state")["config"]==original
    for query in ("오늘 수첩 열어줘","할 일 목록 열어줘","완료한 항목 열어줘","수첩 창 크게 해줘","수첩 창 복원해줘","검색 대화 열어줘"):
        assert "화면 표시 확인" in task(query),query
    print("ARM_SETTINGS_USER_ONLY_AND_DAILY_ACTIONS_OK",flush=True)
    assert "화면 표시 확인" in task("제어 센터 열어줘")
    assert "화면 표시 확인" in task("모모 기능 목록 열어줘")
    assert "화면 표시 확인" in task("홈 열어줘")
    old=client.request("state")["config"]["volume"]
    assert task("음량 36%로 설정해줘")==manual
    assert client.request("state")["config"]["volume"]==old
    action("settings",values={"volume":36})
    assert "36%" in task("현재 음량 알려줘")
    assert client.request("state")["config"]["volume"]==36
    task("재부팅해줘",False)
    assert "800 × 480" in task("현재 해상도 알려줘")
    assert task("화면 해상도를 자동으로 설정해줘")==manual
    assert client.request("state")["displayRevision"]==0
    print("ARM_DISPLAY_READ_AND_DENIAL_OK",flush=True)
    for language, query in [("en","Show device status"),("ja","端末の状態を教えて"),("zh-CN","查看设备状态"),("ko","기기 상태 알려줘")]:
        action("settings",values={"language":language})
        assert "CPU" in task(query)
    assert client.request("health")["display"]
    print("ARM_AGENT_NAVIGATION_PERMISSIONS_4_LANGUAGES_OK",flush=True)
    action("settings",values={"rotation":270})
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
    cp -a /opt/deskpet/releases/1.0.5 candidate
    printf '1.0.6\n' > candidate/VERSION
    ota=/usr/local/lib/deskpet/deskpet-update
    next=/usr/local/share/deskpet-probe/next-momo
    if [ -e "$next" ]; then
        install -m 0755 "$next" candidate/momo
    fi
    "$ota" build candidate 1.0.6 sample.zip --key fixture.key
    "$ota" verify sample.zip
    cp sample.zip changed.zip
    printf 'test' >> changed.zip
    if "$ota" verify changed.zip --signature sample.zip.sig; then exit 9; fi
    test "$(readlink /opt/deskpet/current)" = releases/1.0.5
    echo ARM_REJECT_TAMPERED_OK
    if [ -e "$next" ]; then
        # No key or staging area survives outside this disposable overlay.
        install -m 0600 sample.zip /var/lib/deskpet-updates/next.zip
        install -m 0600 sample.zip.sig /var/lib/deskpet-updates/next.zip.sig
        python3 -B -u - <<'PY'
from guest_client import Client
from pathlib import Path
import json, time, subprocess
c=Client()
ota="/usr/local/lib/deskpet/deskpet-update"
def run(*args):
    return subprocess.check_output(args,text=True).strip()
def request(text, target, accept, label):
    before=c.request("health")
    assert c.request("action",dict(action="chat",text=text))["ok"]
    deadline=time.monotonic()+45
    while time.monotonic()<deadline:
        s=c.request("state")
        if s.get("pending"):break
        if not s["busy"]:raise RuntimeError("Update proposal missing: "+s["history"][-1]["text"][:180])
        time.sleep(.25)
    p=s["pending"]
    assert p["kind"]=="update" and target in p["detail"],p
    assert c.request("action",dict(action="confirm",id=p["id"],allow=accept))["ok"]
    if not accept:
        for _ in range(90):
            if not c.request("state")["busy"]:break
            time.sleep(.25)
        assert c.request("health")["instance"]==before["instance"]
        assert Path("/opt/deskpet/current").resolve().name==before["version"]
        print("ARM_UPDATE_REFUSED_OK",flush=True)
        return
    deadline=time.monotonic()+205
    while time.monotonic()<deadline:
        try:
            h=c.request("health")
            if h["version"]==target and h["instance"]!=before["instance"] and h["display"]:
                state=json.loads(run(ota,"status"))
                assert state["ok"]
                if state["active"]==target and state["pending"] is None:
                    assert Path("/opt/deskpet/current").resolve().name==target
                    pids=run("pgrep","-u","deskpet-display","-f","^/opt/deskpet/current/momo --panel$").split()
                    assert len(pids)==1 and Path("/proc",pids[0],"exe").resolve()==Path("/opt/deskpet/releases",target,"momo")
                    assert c.request("state")["config"]["volume"]==36
                    print(label,target,"service+panel",flush=True)
                    return
        except (OSError,subprocess.CalledProcessError,KeyError):pass
        time.sleep(.55)
    raise RuntimeError("Version not healthy")
request("서명된 업데이트 적용해줘","1.0.6",False,"refuse")
request("서명된 업데이트 적용해줘","1.0.6",True,"ARM_STAGED_UPDATE_OK")
request("이전 버전으로 돌려줘","1.0.5",True,"ARM_STAGED_ROLLBACK_OK")
PY
        echo ARM_SIGNED_UPDATE_ROLLBACK_OK
    else
        # A test-signed package with intentionally inconsistent VERSION.
        # A manifest alone cannot turn the 1.0.5 binary into version 1.0.6.
        if "$ota" apply sample.zip; then exit 10; fi
        test "$(readlink /opt/deskpet/current)" = releases/1.0.5
        ready
        echo ARM_BAD_VERSION_RECOVERY_OK
    fi
    rm -f /etc/deskpet/update-public.pem fixture.key
fi
systemctl --failed --no-pager | head -22
test -z "$(systemctl --failed --no-legend --plain --no-pager)"
if [ "$mode" = reboot ]; then
    cd /opt/deskpet/current
    python3 -B - <<'PY'
from guest_client import Client
client=Client()
p=client.request("action",dict(action="power",mode="poweroff"))["pending"]
assert client.request("action",dict(action="confirm",id=p["id"],allow=True))["ok"]
print("POWER_REQUEST_OK\nDESKPET_TEST_OK reboot",flush=True)
PY
else
    echo "DESKPET_TEST_OK $mode"
fi
