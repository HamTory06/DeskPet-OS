# This fragment follows probe.sh through its ARM_RUST_READY and DOCTOR_OK checks.
# It runs only on an unexported snapshot in an ARM virtual machine with no NIC.
test "$mode" = smoke
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
cd /opt/deskpet/current
python3 -B -u - "$duration" "$interval" "$panel" <<'PY'
from guest_client import Client
import datetime,json,os,sqlite3,sys,subprocess,time
from pathlib import Path
client=Client()
seconds,interval,panel=map(int,sys.argv[1:])
def emit(label,**result):
    print(label,json.dumps(result,separators=(',',':')),flush=True)
def units(names,*opts):
    return subprocess.check_output(["systemctl","show",*opts,*names],text=True).split()
units_to_check=["deskpet.service","deskpet-kiosk.service"]
def require(condition,stage):
    if not condition:raise RuntimeError("self-test failure: "+stage)
def action(op,**kw):
    r=client.request("action",dict(action=op,**kw))
    require(r.get("ok"),op)
    return r
def ready():
    h=client.request("health")
    require(h.get("ok") and h.get("display"),"native panel readiness")
    return h["instance"]
def resources(pid):
    path=Path("/proc")/str(pid)
    fields=(path/"stat").read_text().rsplit(')',1)[1].split()
    cpu=(int(fields[11])+int(fields[12]))/os.sysconf("SC_CLK_TCK")
    kb=int(next(s for s in (path/"smaps_rollup").read_text().splitlines()
                if s.startswith("Pss:")).split()[1])
    return (round(cpu,3),round(kb/1024,2),len(list((path/"fd").iterdir())),int(fields[19]))
def integrity():
    for name in ("notebook",):
        with sqlite3.connect("file:/var/lib/deskpet/"+name+".sqlite3?mode=ro",uri=True) as db:
            require(db.execute("PRAGMA quick_check").fetchall()==[("ok",)],"database")
def command(text):
    action("chat",text=text)
    deadline=time.monotonic()+16
    while time.monotonic()<deadline:
        state=client.request("state")
        require(not state.get("pending"),"unexpected approval")
        if not state["busy"]:
            last=state["history"][-1]
            require(last["role"]=="assistant","assistant receipt")
            return last["text"]
        time.sleep(.15)
    raise RuntimeError("Agent response timeout")
def acknowledge(rec, grant):
    action("chat",text="지금 알림 확인 처리해줘")
    deadline=time.monotonic()+24
    voted=False
    while time.monotonic()<deadline:
        state=client.request("state")
        if not voted and state.get("pending"):
            proposal=state["pending"]
            require(proposal["kind"]=="system" and rec["title"] in proposal["detail"],"wrong confirmation")
            require(len(state["alerts"])==1 and state["alerts"][0]["item_id"]==rec["id"],"changed alert")
            action("confirm",id=proposal["id"],allow=grant)
            voted=True
        if not state["busy"]:
            require(voted and not state.get("pending"),"confirmation bypass")
            expected="알림을 확인했어요." if grant else "승인하지 않아 실행하지 않았어요."
            require(state["history"][-1]["text"]==expected and len(state["alerts"])==int(not grant),"alert readback")
            return
        time.sleep(.18)
    raise RuntimeError("Reminder confirmation timed out")
def cycle(seq):
    require("CPU" in command("기기 상태 알려줘"),"offline status")
    mutation=("설정 열어줘","음량 77%로 설정해줘","카메라 켜줘","화면 비율을 16:9로 바꿔줘","설정 복원해줘")[(seq-1)%5]
    require(command(mutation)=="설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요.","manual-only response")
    require(client.request("state")["config"]==prior and preferences.read_bytes()==stored,"configuration changed")
    t="모모 타이머 "+str(seq)
    rec=action("planner",name="timer",arguments=dict(title=t,seconds=2))["item"]
    due=time.monotonic()+16
    while time.monotonic()<due:
        alerts=client.request("state")["alerts"]
        if alerts:break
        time.sleep(.5)
    require(len(alerts)==1 and alerts[0]["item_id"]==rec["id"],"timer")
    acknowledge(rec,False)
    acknowledge(rec,True)
    proposal=action("planner",name="desk_action",arguments=dict(id=rec["id"],action="delete"))["pending"]
    require(proposal["kind"]=="delete" and t in proposal["detail"],"review before delete")
    action("confirm",id=proposal["id"],allow=True)
    got=client.request("state")
    require(not got["alerts"] and got["items"]==[memo] and got["pending"] is None,"timer cleanup")
    require(not got["config"]["mic"] and not got["config"]["camera"] and not got["voice"],"privacy")
    require(got["native"]=="rust" and not got["config"]["openai"] and not got["online"] and "budget" not in got,"offline")
    integrity()
instance=ready()
pids=units(units_to_check,"--value","-p","MainPID")
service=int(pids[0])
require("--service" in (Path("/proc")/str(service)/"cmdline").read_text(),"service process")
require(not client.request("state")["setup"],"empty profile")
action("setup")
preferences=Path("/var/lib/deskpet/settings.json")
stored=preferences.read_bytes()
prior=client.request("state")["config"]
memo=action("planner",name="desk_add",arguments=dict(kind="memory",title="모모 장시간 시험"))["item"]
time.sleep(3)
initial=[resources(p) for p in (service,panel)]
def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
emit("SOAK_BEGIN",at=utc(),seconds=seconds,interval=interval,two_processes=["service","panel"],
     pssMiB=[x[1] for x in initial],fds=[x[2] for x in initial])
start=time.monotonic()
values=[]
t=0
while True:
    require(instance==ready(),"service identity")
    require(units(units_to_check,"--value","-p","MainPID")==pids,"unit process")
    require(units(units_to_check,"--value","-p","NRestarts")==["0","0"],"unplanned restart")
    cycle(len(values)+1)
    now=[resources(p) for p in (service,panel)]
    require(all(a[3]==b[3] for a,b in zip(initial,now)),"pid reuse")
    elapsed=time.monotonic()-start
    sample=dict(seconds=round(elapsed,2),cycles=len(values)+1,
                pssMiB=[x[1] for x in now],fds=[x[2] for x in now],
                cpuOneVcpu=[round(100*(x[0]-y[0])/elapsed,3) for x,y in zip(now,initial)])
    values.append(sample)
    emit("SOAK_SAMPLE",**sample)
    if elapsed>=seconds:break
    t=min(t+interval,seconds)
    time.sleep(max(0,start+t-time.monotonic()))
require(instance==ready(),"final status")
emit("SOAK_SUMMARY",at=utc(),**values[-1],peakPssMiB=[max(x["pssMiB"][k] for x in values) for k in (0,1)],
     maxFds=[max(x["fds"][k] for x in values) for k in (0,1)],restarts=0,
     notificationsAcknowledged=len(values),integrityTests=len(values),statusQueries=len(values),modelRequests=0,
    rejectedSettingsRequests=len(values),declinedAlertsRetained=len(values),approvedAlertsCleared=len(values),
    preferencesUnchanged=preferences.read_bytes()==stored)
PY
display grim "$rt/end.png"
python3 -B - "$rt/end.png" <<'PY'
import sys
import struct
raw=open(sys.argv[1],"rb").read()
size=struct.unpack(">2I",raw[16:24])
assert raw.startswith(b"\x89PNG") and size==(800,480) and len(raw)>3000
print("ARM_RUST_END_FRAME_OK",size)
PY
echo 'ARM_SOAK_SCREEN_BEGIN'
base64 "$rt/end.png"
echo 'ARM_SOAK_SCREEN_END'
test -z "$(systemctl --failed --no-legend --plain --no-pager)"
echo "DESKPET_TEST_OK smoke"
