"""Additional chat workflows for a blank, disconnected DeskPet ARM64 test snapshot."""
import hashlib
import json
from pathlib import Path
import sqlite3
import subprocess
import time

from guest_client import Client


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def main(scenario):
    require("deskpet.owner_check=1" in Path("/proc/cmdline").read_text().split(), "not an isolated snapshot")
    require([p.name for p in Path("/sys/class/net").iterdir()]==["lo"], "unexpected NIC")
    require(not Path("/dev/snd").exists() and not any(Path("/dev").glob("video*")), "unexpected devices")
    client=Client()
    for _ in range(150):
        if Path("/run/deskpet-session/momo.sock").is_socket() and client.request("health").get("display"):
            break
        time.sleep(.65)
    else:
        raise RuntimeError("panel unavailable")
    initial=client.request("state")
    require(not initial["simulator"] and initial["version"]=="1.0.5" and not initial["setup"]
            and not initial["history"] and not initial["items"],"fresh release required")
    instance=client.request("health")["instance"]

    def action(op, **kwargs):
        result=client.request("action",dict(action=op,**kwargs))
        require(result.get("ok"),"rejected input "+op)
        return result

    action("setup")
    action("settings",values={"language":"ko","volume":50})
    prefs=Path("/var/lib/deskpet/settings.json")
    original=prefs.read_bytes()
    cfg=client.request("state")["config"]
    require(cfg["volume"]==50 and not any(cfg[k] for k in ("camera","mic","share","openai")),"profile")
    db=sqlite3.connect("file:/var/lib/deskpet/notebook.sqlite3?mode=ro",uri=True)

    def state():
        result=client.request("state")
        require(result["config"]==cfg and prefs.read_bytes()==original, "changed settings")
        require(not any(result[k] for k in ("online","voice","cameraActive")), "unexpected active devices")
        return result

    commands={row["id"][11:]:row for row in state()["capabilities"] if row["id"].startswith("os_control.")}
    require(not commands["open.housing"]["available"] and not commands["copy_source"]["available"],
            "simulator-only features available on the ARM device")
    receipts=[]
    seen=set()
    shown="화면 표시 확인"
    denied="승인하지 않아 실행하지 않았어요."

    def wait_count(n):
        until=time.monotonic()+25
        while time.monotonic()<until:
            s=state()
            if len(s["alerts"])==n and db.execute("SELECT count(*) FROM alerts").fetchone()[0]==n:
                return s["alerts"]
            time.sleep(.18)
        raise RuntimeError("expected "+str(n)+" open alerts")

    def ask(key, text=None, *, expect=None, vote=None, kind="system", reviewed=(), during=None):
        prompt=text or commands[key]["example"]
        require(bool(prompt) and commands[key]["available"], "unavailable "+key)
        if vote is not None:
            require(commands[key]["permission"]=="confirm", "unexpected review requirement")
        action("chat",text=prompt)
        finish=time.monotonic()+38
        voted=False
        while time.monotonic()<finish:
            s=state()
            proposal=s.get("pending")
            if proposal and not voted:
                require(vote is not None and proposal["kind"]==kind and proposal["id"] not in seen,
                        "unexpected or stale proposal "+key)
                ids=[str(row["id"]) for row in reviewed]
                require(all(("#"+value+" · ") in proposal["detail"] for value in ids), "missing targets")
                require(all(row["title"] in proposal["detail"] for row in reviewed), "missing titles")
                if during is not None:
                    wait_count(during)
                    require(state()["pending"]==proposal,"new proposal silently substituted")
                seen.add(proposal["id"])
                # Simulate the user's independent, one-shot selection in this disposable VM.
                require(not vote or key in ("ack","ack_all"), "never execute a high-impact action")
                action("confirm",id=proposal["id"],allow=vote)
                voted=True
            if not s["busy"]:
                break
            time.sleep(.14)
        else:
            raise RuntimeError("response timeout "+key)
        require(voted==(vote is not None) and not s.get("pending"),"review mismatch "+key)
        user,reply=s["history"][-2:]
        require(user["role"]=="user" and user["text"]==prompt and reply["role"]=="assistant"
                and reply["text"] and not reply["sources"],"unexpected chat result "+key)
        answer=reply["text"]
        if expect is not None:
            require(expect in answer,"missing result "+key+" / "+answer[:120])
        receipts.append(dict(operation=key,approval=kind if voted else None,allow=vote,
                             targets=len(reviewed),pendingAfter=len(s["alerts"]),
                             displayed=shown in answer,replySha256=hashlib.sha256(answer.encode()).hexdigest()))
        return answer

    if scenario in ("calendar","book_search","keyboard","view_entry"):
        if scenario=="view_entry":
            record=action("planner",name="desk_add",arguments={"title":"충전기","kind":"note"})["item"]
            require(record["id"]==1 and record["rev"]==1,"test notebook ID")
        before=db.execute("SELECT * FROM items ORDER BY id").fetchall()
        ask("view_entry" if scenario=="view_entry" else "open."+scenario,expect=shown)
        if scenario!="calendar":
            # A second request must not replace a keyboard or a record being edited.
            require(shown not in ask("open.home"), "overrode an active editor")
        require(before==db.execute("SELECT * FROM items ORDER BY id").fetchall(), "navigation wrote data")
    elif scenario=="privacy":
        ask("photo",expect="카메라를 허용")
        require(shown not in ask("voice_start"), "voice started with consent off")
        ask("check_update",expect="준비된 서명 업데이트가 없어요.")
        for key,kind in (("test_ai","system"),("models","system"),("discover","system"),
                         ("sleep","system"),("clear_chat","delete"),("reboot","power"),("poweroff","power")):
            ask(key,vote=False,kind=kind,expect=denied)
        require(len(seen)==7 and not state()["items"] and len(state()["history"])>=14,"cancellation effects")
    elif scenario=="alerts":
        def timer(label,delay=2):
            return action("planner",name="timer",arguments=dict(title=label,seconds=delay))["item"]
        timer("정리 시간")
        timer("휴식 시간")
        both=wait_count(2)
        ask("open.notifications",expect=shown)
        ask("ack_current",expect="여러 알림이 있어요.")
        ask("ack_all",vote=False,reviewed=both,expect=denied)
        require(wait_count(2)==both, "decline changed pending set")
        timer("새 알림",8)
        ask("ack_all",vote=True,reviewed=both,during=3,expect="알림 목록이 바뀌었어요.")
        now=wait_count(3)
        require(now[:2]==both and not any(row["done"] for row in state()["items"]),"partial acknowledgment")
        ask("ack_all",vote=True,reviewed=now,expect="알림을 확인했어요. · 3")
        wait_count(0)
        for i in range(21):
            timer("정시 알림 %02d"%(i+1))
        large=wait_count(21)
        ask("ack_all",expect="한 번에 20개까지")
        require(wait_count(21)==large,"over-limit alert update")
        target=large[-1]
        ask("ack","알림 %d번 확인 처리해줘"%target["id"],vote=True,reviewed=[target],expect="알림을 확인했어요.")
        left=wait_count(20)
        require(left==large[:-1],"wrong alert acknowledged")
        ask("ack_all",vote=True,reviewed=left,expect="알림을 확인했어요. · 20")
        wait_count(0)
        require(db.execute("SELECT count(*) FROM items WHERE kind='timer' AND done=1 AND rev=2").fetchone()==(24,),
                "database completion count")
    else:
        raise RuntimeError("unknown scenario")

    require(not state().get("pending") and not state()["busy"],"unfinished work")
    require(db.execute("PRAGMA integrity_check").fetchall()==[("ok",)],"database integrity")
    db.close()
    require(instance==client.request("health")["instance"],"service restart")
    for unit in ("deskpet-model","deskpet-openbot"):
        require(subprocess.check_output(["systemctl","show","-p","ActiveState","--value",unit+".service"],
                                        timeout=8).strip()==b"inactive","inference unit active")
    print("RULES_OK "+json.dumps(dict(scenario=scenario,receipts=receipts,preferencesUnchanged=True,
                                      integrity=True,inference=False),separators=(",",":")),flush=True)
