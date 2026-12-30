#!/bin/bash
# Integration test for an isolated QEMU copy. The host supplies no network
# and only the guest's private sockets are used. No model or API credentials.
set -Eeuo pipefail
grep -qw 'deskpet.mode=smoke' /proc/cmdline
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
test -b /dev/vda2
export LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 SYSTEMD_PAGER=cat SYSTEMD_COLORS=0
export PYTHONPATH=/usr/local/share/deskpet-probe
failure() {
    if [ "$?" != 0 ]; then
        echo OPENBOT_QA_FAILED
        systemctl show deskpet.service deskpet-openbot.{socket,service} deskpet-model.service \
            -p ActiveState -p SubState -p Result -p ExecMainStatus -p MemoryPeak -p User -p Group
        journalctl -b -u deskpet-openbot.service -u deskpet-model.service --no-pager -n 24 -o cat
    fi
}
trap failure EXIT
for _ in $(seq 1 120); do
    if test -S /run/deskpet-session/momo.sock;then break;fi
    sleep 1
done
test -S /run/deskpet-openbot.sock
test "$(stat -c %a:%U /run/deskpet-openbot.sock)" = 600:deskpet
test ! -e /var/lib/deskpet/openbot.token
test "$(systemctl show --value -p ActiveState deskpet-openbot.service)" = inactive
test "$(systemctl show --value -p ActiveState deskpet-model.service)" = inactive
python3 -uB - <<'PY'
import os,time,json,pwd,stat,subprocess,socket,sys
from pathlib import Path
from guest_client import Client

client=Client()
def output(tag,**fields):
    print("MOMO_LAB "+json.dumps(dict(step=tag,**fields),ensure_ascii=False,separators=(",",":")),flush=True)
def call(op,**body):
    r=client.request("action",{"action":op,**body})
    if not r.get("ok"):
        error=r.get("error") or r.get("message") or ""
        if isinstance(error,str) and len(error)<180 and "://" not in error and "token" not in error:
            print("OP_FAILED",op,error)
        raise RuntimeError("local operation failed "+op)
    return r
def ctl(unit,field):
    return subprocess.check_output(["systemctl","show","--value","-p",field,unit],text=True).strip()
def state():
    return client.request("state")
def wait_view(limit=120):
    t=time.monotonic()
    while time.monotonic()-t<limit:
        if client.request("health")["display"] and state().get("displayInfo"):
            return
        time.sleep(1)
    raise RuntimeError("no native panel")
def wait_task(t,secs=255):
    while time.monotonic()-t<secs:
        s=state()
        if s.get("pending") or not s["busy"]:
            return s
        time.sleep(.75)
    raise RuntimeError("response timeout")
def elapsed(t):
    return round(time.monotonic()-t,3)
def quiet():
    assert not any(":"+format(port,"04X") in row.split()[1] for table in ("/proc/net/tcp","/proc/net/tcp6")
                   if Path(table).exists() for row in Path(table).read_text().splitlines()[1:]
                   if row.split()[3]=="0A" for port in [1234,4215,8080,9931,11434])
def component(unit,principal):
    p=int(ctl(unit,"MainPID"))
    assert p>1 and ctl(unit,"ActiveState")=="active"
    uid=pwd.getpwnam(principal).pw_uid
    assert uid and Path("/proc",str(p)).stat().st_uid==uid
    assert not any(k in Path("/proc",str(p),"cmdline").read_bytes() for k in (b"api-key",token))
    allowed=ctl(unit,"RestrictAddressFamilies")
    assert "AF_UNIX" in allowed and "AF_INET" not in allowed
    return dict(user=principal,pid=p,memory=int(ctl(unit,"MemoryCurrent")),families=allowed)

wait_view()
s=state()
assert not s["simulator"] and s["native"]=="rust" and s["version"]=="1.0.5"
assert s["config"]["embeddedAssistant"] and len(s["config"]["profiles"])==7 and not s["config"]["share"]
assert not s["setup"] and not s["items"]
quiet()
output("dormant",version=s["version"],privateActivation=True,publicListeners=0)
call("setup")
ai={"provider":"openbot","local_pair":True,"model":"auto","base_url":"http://127.0.0.1:4215"}
pending=call("ai_apply",ai=ai)["pending"]
path=Path("/var/lib/deskpet/openbot.token")
assert path.stat().st_uid==pwd.getpwnam("deskpet").pw_uid and stat.S_IMODE(path.stat().st_mode)==0o600
token=path.read_bytes()
assert 24<=len(token)<=256 and token not in json.dumps(pending).encode()
call("confirm",id=pending["id"],allow=False)
assert state()["config"]["ai"]["provider"]!="openbot"
assert ctl("deskpet-openbot.service","ActiveState")=="inactive"
output("pair-denied",unchanged=True,secretInUI=False)
pending=call("ai_apply",ai=ai)["pending"]
call("confirm",id=pending["id"],allow=True)
s=state()
assert not s["config"]["share"] and not s["config"]["mic"]
assert s["config"]["ai"]["on_device"] and s["config"]["ai"]["provider"]=="openbot"
assert token not in json.dumps(s).encode()
t=time.monotonic()
connection=call("ai_test",ai={"provider":"openbot"})
assert connection["models"]==["auto","qwen3-momo"]
ready=elapsed(t)
for _ in range(120):
    if Path("/run/deskpet-model/model.sock").is_socket(): break
    time.sleep(.4)
assert Path("/run/deskpet-model/model.sock").is_socket()
engine=component("deskpet-openbot.service","deskpet-openbot")
model=component("deskpet-model.service","deskpet-model")
for user in ["deskpet-display","deskpet-model","deskpet-openbot"]:
    assert subprocess.run(["runuser","-u",user,"--","test","-r",str(path)]).returncode!=0
quiet()
output("paired",connectSeconds=ready,engine=engine,model=model,modelNames=connection["models"],consentReset=True)
call("settings",values={"share":True})
t=time.monotonic()
query="모모야, 안녕!"
call("chat",text=query)
s=wait_task(t)
msg=s["history"][-1]
answer=msg["text"]
assert msg["role"]=="assistant" and not s.get("pending") and not s["busy"] and answer and answer!=query
assert token not in answer.encode() and "<think" not in answer and "못했어요" not in answer
if "모델" in answer or "확인해 주세요" in answer or len(answer)>=400:
    raise RuntimeError("Unexpected response from the on-device model")
output("chat",language="ko",reply=answer,seconds=elapsed(t))
call("settings",values={"language":"en"})
query="For this device please acknowledge the current alert now"
prior=state()["config"]
for prompt in ["Open settings","Set volume to 39%"]:
    t=time.monotonic()
    call("chat",text=prompt)
    s=wait_task(t)
    assert s["config"]==prior and not s["pending"] and "on the device" in s["history"][-1]["text"]
output("manual-only",blocked=2,preferencesUnchanged=True)
call("planner",name="timer",arguments={"seconds":1,"title":"DeskPet QA"})
t=time.monotonic()
while not state()["alerts"]:
    assert time.monotonic()-t<20
    time.sleep(.4)
for grant in (False,True):
    assert len(state()["alerts"])==1
    t=time.monotonic()
    call("chat",text=query)
    s=wait_task(t)
    assert s["config"]==prior and s["pending"] and "DeskPet QA" in s["pending"]["detail"]
    call("confirm",id=s["pending"]["id"],allow=grant)
    s=wait_task(t)
    assert not s["pending"] and s["config"]==prior and len(s["alerts"])==int(not grant)
    assert ("Alert acknowledged."==s["history"][-1]["text"])==grant
    output("ack-current",approved=grant,unread=len(s["alerts"]),seconds=elapsed(t),preferencesUnchanged=True)
quiet()
assert client.request("health")["display"]
assert ctl("deskpet.service","NRestarts")=="0"
output("active",enginePeak=int(ctl("deskpet-openbot.service","MemoryPeak")),modelPeak=int(ctl("deskpet-model.service","MemoryPeak")),uiActive=True)
# Do not wake the worker while checking automatic idle shutdown.
t=time.monotonic()
for _ in range(110):
    if ctl("deskpet-openbot.service","ActiveState")=="inactive" and ctl("deskpet-model.service","ActiveState")=="inactive":break
    time.sleep(2)
else:raise RuntimeError("idle engine did not release memory")
assert ctl("deskpet-openbot.socket","ActiveState")=="active" and client.request("health")["display"]
quiet()
output("released",idleWaitSeconds=elapsed(t),activationReady=True)
PY
echo 'DESKPET_TEST_OK smoke'
