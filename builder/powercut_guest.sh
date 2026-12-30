# Header and OS checks come from probe.sh. Only run on the virtual board.
test "$mode" = smoke
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
cd /run
ota=/usr/local/lib/deskpet/deskpet-update
if [ "$phase" = cut ]; then
    python3 -B -u - <<'PY'
from guest_client import Client
import time
c=Client()
def do(operation,**fields):
    r=c.request("action",dict(action=operation,**fields))
    assert r.get("ok"),operation
    return r
assert c.request("state")["setup"] is False
do("setup")
do("settings",values=dict(volume=43,reduceTransparency=True))
do("planner",name="desk_add",arguments=dict(kind="memory",title="committed-memory"))
do("planner",name="timer",arguments=dict(title="committed-alarm",seconds=1))
for _ in range(90):
    s=c.request("state")
    if s["alerts"]:break
    time.sleep(.25)
assert len(s["items"])==2 and len(s["alerts"])==1
assert s["alerts"][0]["title"]=="committed-alarm"
print("ARM_COMMITTED_BEFORE_CUT",len(s["items"]),len(s["alerts"]))
PY
    install -d -m 0700 /run/transition
    cd /run/transition
    openssl genpkey -algorithm ED25519 -out temporary.key
    openssl pkey -in temporary.key -pubout -out /etc/deskpet/update-public.pem
    cp -a /opt/deskpet/releases/1.0.5 next
    install -m 0755 /usr/local/share/deskpet-probe/next-momo next/momo
    printf '1.0.6\n' > next/VERSION
    "$ota" build next 1.0.6 verified.zip --key temporary.key
    "$ota" verify verified.zip
    # Delay only the new guest instance using volatile /run. No subsequent
    # boot can retain this override. The actual updater remains unmodified.
    mkdir /run/systemd/system/deskpet.service.d
    printf '[Service]\nExecStartPre=/usr/bin/sleep 75\n' >/run/systemd/system/deskpet.service.d/qa.conf
    systemctl daemon-reload
    sync
    "$ota" apply verified.zip > /run/transition.log 2>&1 &
    update_pid=$!
    switched=0
    for _ in $(seq 1 240); do
        if [ "$(readlink /opt/deskpet/current)" = releases/1.0.6 ]; then switched=1;break;fi
        kill -0 "$update_pid" || exit 13
        sleep .15
    done
    test "$switched" = 1
    python3 -B -u - <<'PY'
import json
from pathlib import Path
j=json.loads(Path("/opt/deskpet/.ota/state.json").read_text())
assert j["active"]["version"]=="1.0.5" and j["pending"]["version"]=="1.0.6"
print("ARM_PENDING_UPDATE_AND_LINK_OK")
PY
    runuser -u deskpet -- python3 -B -u - <<'PY'
import os,sqlite3,time
from pathlib import Path
p=Path("/var/lib/deskpet/notebook.sqlite3")
c=sqlite3.connect(p)
assert c.execute("PRAGMA journal_mode").fetchone()[0].lower()=="wal"
c.execute("PRAGMA cache_size=3")
c.execute("PRAGMA synchronous=FULL")
c.execute("BEGIN IMMEDIATE")
c.execute("UPDATE items SET title='lost-write' WHERE kind='memory'")
c.execute("DELETE FROM alerts")
c.execute("CREATE TABLE transient_probe(x blob)")
for i in range(128):c.execute("INSERT INTO transient_probe VALUES(zeroblob(8192))")
assert c.in_transaction and c.execute("SELECT COUNT(*) FROM alerts").fetchone()==(0,)
wal=Path(str(p)+"-wal")
assert wal.stat().st_size>500000
os.sync()
print("ARM_UNCOMMITTED_WAL",wal.stat().st_size)
print("RUST_CUT_SQLITE_UPDATE",flush=True)
time.sleep(35)
raise SystemExit("Expected test host to end the virtual machine")
PY
    exit 14
fi
test "$phase" = restore
test ! -e /run/systemd/system/deskpet.service.d/qa.conf
test "$(readlink /opt/deskpet/current)" = releases/1.0.5
systemctl is-active --quiet deskpet-recover.service
python3 -B -u - <<'PY'
import json,subprocess,sqlite3
from pathlib import Path
from guest_client import Client
state=json.loads(subprocess.check_output(["/usr/local/lib/deskpet/deskpet-update","status"]))
assert state["active"]=="1.0.5" and state["link"]=="1.0.5" and state["pending"] is None
c=Client()
h=c.request("health")
assert h["ok"] and h["native"]=="rust" and h["display"] and h["version"]=="1.0.5"
s=c.request("state")
assert s["setup"] and s["config"]["volume"]==43 and s["config"]["reduceTransparency"]
assert {r["title"] for r in s["items"]}=={"committed-memory","committed-alarm"}
assert len(s["alerts"])==1 and s["alerts"][0]["title"]=="committed-alarm"
db=sqlite3.connect("file:/var/lib/deskpet/notebook.sqlite3?mode=ro",uri=True)
assert db.execute("PRAGMA integrity_check").fetchall()==[("ok",)]
assert db.execute("PRAGMA foreign_key_check").fetchall()==[]
assert not db.execute("SELECT name FROM sqlite_schema WHERE name='transient_probe'").fetchall()
assert db.execute("SELECT COUNT(*) FROM items").fetchone()==(2,)
db.close()
assert c.request("action",dict(action="ack",id=s["alerts"][0]["id"]))["ok"]
assert not c.request("state")["alerts"]
print("ARM_POWER_LOSS_RECOVERY_OK",json.dumps(dict(active=state["active"],pending=state["pending"],
      items=len(s["items"]),alerts=len(s["alerts"]),integrity=True,rollback=True,
      lostUncommitted=True,permissionsRestored=s["config"]["share"]==False),separators=(',',':')))
PY
echo "DESKPET_TEST_OK smoke"
