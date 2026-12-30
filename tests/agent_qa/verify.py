"""Recheck a completed run without booting QEMU or executing anything from the evidence folder."""
import argparse
import json
from pathlib import Path
import re
import struct
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from observer import VERSION, require, sha
from trial import CASES, ACK, ACKED, DECLINED, RESOLUTION, TIMER, compare_preferences, response


def expect(row, **fields):
    for name, value in fields.items():
        require(name in row and type(row[name]) is type(value) and row[name] == value,
                f"{row.get('name', 'sample')}: different {name}")


def policy(steps, report):
    expect(report, noteRestored=True,
           requests=[dict(name=n, text=q, expected=a, scene=s) for n, q, a, s in CASES])
    for i, (name, phrase, answer, scene) in enumerate(CASES, 1):
        tag = f"{i + 3:02d}-{name}"
        expect(steps[tag + "-keys"], scene="keyboard", turns=2 * (i - 1), noteId=None)
        expect(steps[tag], scene=scene, noteId=None, **response(phrase, answer, i))
    expect(steps["11-note-draft"], scene="editor", noteId=None)
    item = steps["12-note-saved"]["noteId"]
    require(type(item) is int and item > 0, "missing note")
    for key in ("12-note-saved", "15-note-restored"):
        expect(steps[key], scene="notes", noteId=item, noteRevision=1)
    expect(steps["14-restored"], turns=0, noteId=item, noteRevision=1)


def alerts(steps, report):
    expect(report, canceledStillUnread=True, acknowledgedAfterRestart=True, requests=[TIMER, ACK, ACK])
    item, alert = report["timerId"], report["alertId"]
    require(all(type(x) is int and x > 0 for x in (item, alert)), "missing timer or alert")
    expect(steps["04-timer"], timerId=item, timerRevision=1, completed=False, alertId=None,
           userSha256=sha(TIMER.encode()), turns=2, busy=False, timerReply=True)
    unread = dict(timerId=item, timerRevision=1, alertId=alert, completed=False)
    expect(steps["05-unread"], scene="alert", **unread)
    expect(steps["06-ask"], scene="chat", **unread)
    prompts = []
    for i, name in enumerate(("07-decline", "09-authorize")):
        expect(steps[name], scene="ack-review", pending="system", turns=3 + 2 * i, busy=True,
               userSha256=sha(ACK.encode()), **unread)
        prompts.append(steps[name]["promptSha256"])
    require(prompts[0] != prompts[1] and prompts == report["prompts"], "stale approval")
    expect(steps["08-preserved"], **response(ACK, DECLINED, 2), **unread)
    done = dict(timerId=item, timerRevision=2, alertId=None, completed=True)
    expect(steps["10-read"], **response(ACK, ACKED, 3), **done)
    expect(steps["12-restored"], turns=0, **done)


def verify(folder, report, inputs):
    expect(report, version=VERSION, resolution=RESOLUTION, physicalDevices=False, externalInterfaces=0,
           originalUnchanged=True, overlayConsistent=True, guestShutdown=True, reboots=1,
           escapeKeys=0, ownerVolumeBefore=28, ownerVolumeAfter=50, preferencesUnchanged=True,
           observerSha256=sha((HERE / "observer.py").read_bytes()), **inputs)
    require(all(re.fullmatch("[a-f0-9]{64}", digest) for digest in inputs.values()), "invalid input hashes")
    is_alert = report["scenario"] == "offline-alert"
    require(is_alert or report["scenario"] == "offline-agent", "unexpected scenario")
    steps = {step["name"]: step for step in report["steps"]}
    require(len(steps) == len(report["steps"]) == (17 if is_alert else 24), "unexpected steps")
    require(set(report["screens"]) == set(steps) | ({"00-splash"} if report["splash"] else set()), "frame list")
    for name, expected in report["screens"].items():
        require(re.fullmatch("[a-z0-9-]+", name), "invalid screen name")
        path = folder / (name + ".png")
        require(path.is_file() and not path.is_symlink(), "missing capture")
        data = path.read_bytes()
        require(sha(data) == expected and data.startswith(b"\x89PNG\r\n\x1a\n") and
                struct.unpack_from(">II", data, 16) == (800, 480), f"bad screen {name}")
    expect(steps["00-start"], setup=False, scene="welcome", turns=0)
    expect(steps["01-offline"], setup=True, scene="dock", volume=28)
    baseline = steps["02-owner-volume"]
    expect(baseline, setup=True, volume=50, scene="control-50")
    require(steps["01-offline"]["storedSha256"] != baseline["storedSha256"], "owner write missing")
    controls = []
    last_touches = -1
    samples = report["statusReadings"]
    for index, step in enumerate(steps.values()):
        if step["name"] == "05-unread":
            require(step["touches"] == last_touches, "alarm should surface without input")
        else:
            require(step["touches"] > last_touches, "unordered inputs")
        last_touches = step["touches"]
        if index >= 2:
            compare_preferences(baseline, step)
        receipt = {k: v for k, v in step.items() if k not in {"name", "scene", "utc", "touches"}}
        require(receipt in samples, "unknown observation")
        if step["pending"]:
            controls.append(step["promptSha256"])
    require(last_touches + 1 == report["tabletTouches"], "missing shutdown tap")
    require(len(set(controls)) == len(controls) == (4 if is_alert else 2), "wrong approval count")
    first_manual = next(i for i, sample in enumerate(samples) if sample["volume"] == 50)
    for sample in samples[first_manual:]:
        compare_preferences(baseline, sample)
        if sample["pending"]:
            require(sample["promptSha256"] in controls, "unobserved approval")
    chooser = alerts if is_alert else policy
    chooser(steps, report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--raw-sha256", required=True)
    parser.add_argument("--momo-sha256", required=True)
    a = parser.parse_args()
    report = json.loads((a.out / "receipt.json").read_bytes())
    verify(a.out, report, dict(inputSha256=a.sha256, rawSha256=a.raw_sha256, momoSha256=a.momo_sha256))
    print("AGENT_EVIDENCE_OK", report["scenario"], report["tabletTouches"], len(report["screens"]))


if __name__ == "__main__":
    main()
