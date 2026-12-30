"""Daily tasks through the installed chat path. Only for a new, isolated snapshot."""
import hashlib
import json
import sqlite3
import subprocess
import time
from pathlib import Path

from guest_client import Client

CASES = {
    "ko": [
        "내일 오후 3시에 거래처 미팅 등록해줘.", "그거 30분 전에 알려줘.", "그 미팅을 오후 4시로 옮겨줘.",
        "우유 사기 할 일로 등록해 줘", "수첩 {id}번 제목을 장보기로 바꿔줘", "장보기",
        "할 일 {id}번 완료해줘", "{id}번 할 일 다시 열어줘", "수첩 {id}번 삭제해줘",
        "메모: 충전기 챙기기", "차가 좋아. 기억해 줘", "내일 오전 8시 알람 설정해줘",
        "매일 아침 8시 브리핑 해 줘", "3분 타이머", "수첩 {id}번 보여줘",
    ],
    "en": [
        "Schedule a client meeting for tomorrow at 3 PM.", "Remind me 30 minutes before.", "Move it to 4 PM.",
        "Add a task to buy milk.", "Rename item #{id} to Groceries", "Groceries",
        "Complete task #{id}", "Reopen item {id}", "Delete #{id}",
        "Take a note: Pack the charger.", "Remember that I like tea.", "Set an alarm for tomorrow at 8 AM",
        "Set a morning briefing every day at 8 AM", "Set a timer for 3 minutes", "Show item #{id}",
    ],
    "ja": [
        "明日の午後3時に取引先との打ち合わせを登録して。", "その30分前に知らせて。", "それを午後4時に変更して。",
        "タスクに牛乳を買うを追加して", "{id}番の項目のタイトルを買い物に変更して", "買い物",
        "タスク{id}番を完了して", "{id}番のタスクを再開して", "項目{id}番を削除して",
        "メモ：充電器を持参", "お茶が好きと覚えておいて", "明日の午前8時にアラームをセットして",
        "毎朝8時にブリーフィングを設定して", "3分のタイマーをかけて", "{id}番の項目を見せて",
    ],
    "zh-CN": [
        "帮我安排明天下午三点的客户会议。", "提前30分钟提醒我。", "把它改到下午四点。",
        "添加待办事项：买牛奶", "把第{id}项的标题改为购物", "购物",
        "完成任务{id}", "重新打开第{id}项", "删除任务{id}",
        "添加笔记：带充电器", "记住我喜欢茶", "设置明天早上8点的闹钟",
        "每天上午8点播报简报", "设置一个3分钟的计时器", "查看第{id}项",
    ],
}


def require(value, detail):
    if not value:
        raise RuntimeError(detail)


def main(lang):
    require("deskpet.owner_check=1" in Path("/proc/cmdline").read_text().split(), "snapshot only")
    require([p.name for p in Path("/sys/class/net").iterdir()] == ["lo"], "no NIC")
    client = Client()
    for _ in range(150):
        if Path("/run/deskpet-session/momo.sock").is_socket() and client.request("health").get("display"):
            break
        time.sleep(.6)
    else:
        raise RuntimeError("native panel missing")

    def action(op, **args):
        result = client.request("action", dict(action=op, **args))
        require(result.get("ok"), op + " failed")
        return result

    def state():
        result = client.request("state")
        require(not result["simulator"] and not result["online"] and result["version"]=="1.0.5", "version")
        return result

    first = state()
    require(not first["setup"] and not first["history"] and not first["items"], "new user required")
    action("setup")
    action("settings", values={"language":lang, "volume":50})
    folder=Path("/var/lib/deskpet")
    prefs=(folder/"settings.json").read_bytes()
    config=state()["config"]
    require(config["language"] == lang and not any(config[k] for k in ("share","mic","camera","openai")), "configuration")
    cases=CASES[lang]
    records=[]
    database=sqlite3.connect("file:/var/lib/deskpet/notebook.sqlite3?mode=ro",uri=True)
    database.row_factory=sqlite3.Row

    def perform(operation, question, target=None, consent=None):
        utterance=question.format(id=target) if target else question
        action("chat",text=utterance)
        deadline=time.monotonic()+24
        voted=False
        while time.monotonic()<deadline:
            s=state()
            require(s["config"] == config and (folder/"settings.json").read_bytes()==prefs,"preference write")
            if s.get("pending") and not voted:
                proposal=s["pending"]
                require(consent is not None and proposal["kind"]=="delete" and cases[5] in proposal["detail"],
                        "unexpected approval: "+operation)
                action("confirm",id=proposal["id"],allow=consent)
                voted=True
            if not s["busy"]:
                break
            time.sleep(.14)
        else:
            raise RuntimeError("no receipt: "+operation)
        require(not s.get("pending") and voted==(consent is not None),"unexpected vote: "+operation)
        user,reply=s["history"][-2:]
        require(user["role"]=="user" and user["text"]==utterance and reply["role"]=="assistant"
                and reply["text"] and not reply["sources"], "wrong reply: "+operation)
        rows={row["id"]:dict(row) for row in database.execute("SELECT id,kind,title,at,lead,repeat,done,rev,next_notice FROM items")}
        require(len(rows)==len(s["items"]),"readback count")
        for visible in s["items"]:
            stored=rows[visible["id"]]
            require(all(stored[k]==visible[k] for k in ("kind","title","lead","repeat","done","rev")),
                    "inconsistent record: "+operation)
        records.append({"action":operation,"items":len(rows),"vote":consent,
                        "replySha256":hashlib.sha256(reply["text"].encode("utf8")).hexdigest()})
        return rows,reply["text"]

    def add(kind,position):
        rows,_=perform("add-"+kind,cases[position])
        found=[item for item in rows.values() if item["kind"]==kind]
        require(len(found)==1 and found[0]["rev"]==1,"new "+kind)
        return found[0]

    event=add("event",0)
    require(event["at"].endswith("T15:00"),"initial time")
    changed,_=perform("set-lead",cases[1])
    require(changed[event["id"]]["next_notice"].endswith("T14:30:00"),"initial notice")
    moved,_=perform("move",cases[2])
    new=moved[event["id"]]
    require(new["at"].endswith("T16:00") and new["lead"]==30 and new["rev"]==3
            and new["next_notice"].endswith("T15:30:00"),"moved notice")
    task=add("task",3)
    key=task["id"]
    for index, name, revision, done in [(4,"rename",2,0),(6,"finish",3,1),(7,"reopen",4,0)]:
        rows,_=perform(name,cases[index],key)
        require((rows[key]["title"],rows[key]["rev"],rows[key]["done"])==(cases[5],revision,done),name)
    before,_=perform("decline-delete",cases[8],key,False)
    require(before==rows,"declined deletion")
    after,_=perform("approve-delete",cases[8],key,True)
    require(key not in after and len(after)==1,"approved deletion")
    note=add("note",9)
    for kind,n in [("memory",10),("alarm",11),("briefing",12),("timer",13)]:
        item=add(kind,n)
        if kind in ("alarm","briefing"):
            require(item["at"].endswith("T08:00"),"alarm time")
        if kind=="briefing":
            require(item["repeat"]=="daily","briefing recurrence")
    alternate = None
    if lang == "ja":
        before = [dict(r) for r in database.execute(
            "SELECT id,kind,title,at,lead,repeat,done,rev,next_notice FROM items ORDER BY id")]
        observed,answer=perform("informal-notebook-number","手帳{id}番を見せて",note["id"])
        require([observed[k] for k in sorted(observed)]==before,"variant must preserve all items")
        alternate = records.pop()
        alternate["matched"] = note["title"] in answer and "#"+str(note["id"]) in answer
        require(alternate["matched"], "Japanese short ID read")
        alternate["allItemsUnchanged"] = True
    final,description=perform("read-note-id",cases[14],note["id"])
    require(note["title"] in description and "#"+str(note["id"]) in description,"ID read")
    require(len(final)==6 and final[event["id"]]==new, "preserve unrelated entry")
    require(database.execute("PRAGMA integrity_check").fetchone()[0]=="ok","integrity")
    database.close()
    require(all(subprocess.check_output(["systemctl","show","--value","-p","ActiveState",name+".service"],
                    timeout=8).strip()==b"inactive" for name in ("deskpet-model","deskpet-openbot")), "unexpected model")
    print("RULES_OK "+json.dumps(dict(language=lang,turns=records,alternate=alternate,preferencesUnchanged=True,integrity=True,
        finalKinds=sorted(item["kind"] for item in final.values()),inference=False),separators=(",",":")), flush=True)
