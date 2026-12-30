"""Verify archived 1.0.5 daily-command reports without a VM, device or account."""
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
from verify import VERSION, expect, require, sha, verify


def load(path):
    return json.loads(path.read_bytes())


def digest(path):
    return sha(path.read_bytes())


def check_fixture(path, raw, fixture):
    report = load(path)
    expect(report, imageSha256=raw, originalUnchanged=True, physicalDevices=False,
           externalNICs=0, fixtureSha256=digest(HERE / fixture))
    return report["checks"]


def check_notebook(base, raw, momo):
    summary = load(base / "summary.json")
    fixture = "operations_guest.py"
    expect(summary, imageSha256=raw, installedMomoSha256=momo,
           fixtureSha256=digest(HERE / fixture), standardRequests=60)
    steps = ["add-event", "set-lead", "move", "add-task", "rename", "finish", "reopen",
             "decline-delete", "approve-delete", "add-note", "add-memory", "add-alarm",
             "add-briefing", "add-timer", "read-note-id"]
    expect(summary, standardOperations=steps)
    for lang in ("ko", "en", "ja", "zh-CN"):
        path = base / (lang + ".json")
        expect(summary["locales"][lang], sha256=digest(path), turns=15, finalItems=6,
               settingsUnchanged=True, integrity=True)
        row, = check_fixture(path, raw, fixture)
        expect(row, language=lang, preferencesUnchanged=True, integrity=True, inference=False,
               finalKinds=["alarm", "briefing", "event", "memory", "note", "timer"])
        turns = row["turns"]
        require([r["action"] for r in turns] == steps, "missing notebook command")
        require([r["items"] for r in turns] == [1,1,1,2,2,2,2,2,1,2,3,4,5,6,6], "item count")
        for i, turn in enumerate(turns):
            expect(turn, vote={7: False, 8: True}.get(i))
        if lang == "ja":
            expect(summary["additionalObservation"], matched=True, changedRecords=0)
            expect(row["alternate"], matched=True,
                   allItemsUnchanged=True, vote=None)


def check_interactions(base, raw, momo, screens):
    summary = load(base / "summary.json")
    fixture = "interaction_guest.py"
    expect(summary, rawSha256=raw, installedMomoSha256=momo,
           baseReportSha256=digest(base.parent / "permissions.json"),
           fixtureSha256=digest(HERE / fixture), simulatorOnlyView="os_control.open.housing")
    total = 0
    for name in ("privacy", "alerts", "keyboard", "book_search", "view_entry", "calendar"):
        path = base / (name + ".json")
        row, = check_fixture(path, raw, fixture)
        expect(row, scenario=name, preferencesUnchanged=True, integrity=True, inference=False)
        receipts = row["receipts"]
        total += len(receipts)
        expect(summary["runs"][name], sha256=digest(path), chatRequests=len(receipts))
        for item in receipts:
            if item["operation"].startswith("open.") and item["displayed"]:
                screens.add("os_control." + item["operation"])
        if name == "alerts":
            require([r["pendingAfter"] for r in receipts] == [2,2,2,3,0,21,20,0], "alert counts")
            require([r["targets"] for r in receipts] == [0,0,2,2,3,0,1,20], "approval scope")
            for item, vote in zip(receipts, [None,None,False,True,True,None,True,True], strict=True):
                expect(item, allow=vote, approval=None if vote is None else "system")
        elif name == "privacy":
            actions = ["photo", "voice_start", "check_update", "test_ai", "models", "discover",
                       "sleep", "clear_chat", "reboot", "poweroff"]
            for i, (item, action) in enumerate(zip(receipts, actions, strict=True)):
                expect(item, operation=action, allow=None if i < 3 else False, displayed=False)
        else:
            expect(receipts[0], operation=name if name == "view_entry" else "open." + name,
                   displayed=True, allow=None)
            if name != "calendar":
                expect(receipts[1], operation="open.home", displayed=False, allow=None)
    expect(summary, additionalChatRequests=total, agentViewsConfirmedTogether=sorted(screens))
    require(total == 25, "missing panel requests")


def check_adapters(base, raw, momo):
    fixture = "adapter_guest.py"
    summary = load(base / "summary.json")
    expect(summary, imageSha256=raw, momoSha256=momo, externalRequests=0, actualModelInference=False,
           fixtureSha256=digest(HERE / fixture), liveCloudAccounts=0)
    actions = ["manual-volume", "manual-settings", "manual-model", "read", "decline-list", "list",
               "test", "different-preference", "different-view", "different-scope", "cancel", "approve"]
    for name in ("lmstudio", "ollama", "gateway"):
        path = base / (name + ".json")
        expect(summary["profiles"][name], sha256=digest(path), chatTurns=12, connections=7)
        row, = check_fixture(path, raw, fixture)
        expect(row, profile=name, noCredentials=True, preferencesUnchanged=True,
               peer="loopback fixture", requests=["models"] * 2 + ["chat"] * 5)
        require([r["test"] for r in row["turns"]] == actions, "model action order")
        for i, turn in enumerate(row["turns"]):
            expect(turn, approval={4: False, 5: True, 6: True, 10: False, 11: True}.get(i),
                   request=([None]*5 + row["requests"])[i], unread=int(7 <= i <= 10))


def main():
    base = ROOT / "evidence" / VERSION / "agent"
    access = load(base / "access.json")
    raw = load(ROOT / "docs" / "imager.json")["os_list"][0]["extract_sha256"]
    momo = access["momoSha256"]
    expect(access, imageSha256=raw, version=VERSION)
    for filename, expected in access["trackedSources"].items():
        path = (ROOT / filename).resolve(strict=True)
        require(path.is_relative_to(ROOT) and digest(path) == expected, "changed input " + filename)
    for directory in ("work", "alerts"):
        folder = base / directory
        verify(folder, load(folder / "receipt.json"),
               dict(inputSha256=raw, rawSha256=raw, momoSha256=momo))
    first, second = [check_fixture(base / name, raw, "owner_cases.json")
                     for name in ("permissions.json", "permissions-repeat.json")]
    require(first == second and [r["language"] for r in first] == ["ko","en","ja","zh-CN"],
            "different repeated test results")
    for row in first:
        expect(row, settingsAfter=row["settingsBefore"], inference=False, userVotes=0, manualVolume=50)
        require(len(set(row["refused"])) == 31 and len(set(row["protected"])) == 5,
                "incomplete owner controls")
        require(set(row["refused"] + row["protected"]) == set(access["system"]["ownerOnly"]),
                "wrong manual-only inventory")
        require(set(row["reads"]) == {"os_status." + x for x in access["system"]["status"]},
                "incomplete device reads")
    screens = {v for v in first[0]["displayed"] if v.startswith("os_control.open.")}
    check_interactions(base / "interaction", raw, momo, screens)
    expect_views = {"os_control.open." + name for name in access["system"]["views"] if name != "housing"}
    require(screens == expect_views and len(screens) == 21, "incomplete ARM64 panel coverage")
    check_notebook(base / "notebook", raw, momo)
    check_adapters(base / "adapter", raw, momo)
    print("AGENT_REPORTS_OK", VERSION, "21 ARM64 views, 4 locales, 60 notebook requests, 25 panel requests, 36 adapter turns")


if __name__ == "__main__":
    main()
