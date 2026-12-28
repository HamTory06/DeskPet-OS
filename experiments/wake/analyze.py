"""Cross-check file-level results and compare two template thresholds by phrase."""
import csv
import json
import math
import statistics
from collections import Counter
from pathlib import Path

from evaluate import MODES, NOISE, TARGET
from prepare import RATES, UTTERANCES, scratch


def read(path):
    with Path(path).open(encoding="utf-8-sig", newline="") as source:
        return list(csv.DictReader(source))


def unique(rows):
    result = {(r["name"], r["noise"]): r for r in rows}
    if len(result) != len(rows):
        raise ValueError("Duplicate trial")
    return result


def groups(records, flag):
    def measure(rows):
        return {
            kind: [sum(bool(r[flag]) for r in rows if r["category"] == kind),
                   sum(r["category"] == kind for r in rows)]
            for kind in (*UTTERANCES, "control")
        }
    return {
        "all": measure(records),
        "by_noise": {k: measure([r for r in records if r["noise"] == k]) for k in NOISE},
        "by_rate": {k: measure([r for r in records if r["rate"] == str(k)]) for k in RATES},
        "false_triggers": dict(Counter(r["text"] for r in records
                                      if r["category"] in ("similar", "general") and r[flag])),
    }


def partition(record):
    # All speeds and noise variants of a phrase stay in the same fold.
    return int(record["name"].split("-")[1]) % 2


def fit(training):
    good = [r["score"] for r in training if r["category"] == "wake"]
    bad = [r["score"] for r in training if r["category"] != "wake"]
    # Pick the lowest threshold in case of a tie in sensitivity + specificity.
    def utility(cut):
        return sum(s <= cut for s in good)*len(bad) - sum(s <= cut for s in bad)*len(good)
    candidates = sorted({0, *(s for s in good if math.isfinite(s))})
    return {"balanced": max(candidates, key=utility),
            "strict": math.nextafter(min(bad), -math.inf)}


def templates(rows, predictions=None):
    for item in rows:
        item["score"] = float(item["score"])
        item["fixed"] = item["detected"] == "True"
    speech = [r for r in rows if r["category"] != "control"]
    if any(r["text"] == TARGET for r in rows) or len(speech) != 620:
        raise RuntimeError("Enrollment leakage or missing clips")
    result = {"fixed": groups(rows, "fixed"), "train_cutoffs": {}}
    for fold in range(2):
        training = [r for r in speech if partition(r) != fold]
        test = [r for r in speech if partition(r) == fold]
        if set(r["text"] for r in training) & set(r["text"] for r in test):
            raise RuntimeError("Phrase split failed")
        cutoffs = fit(training)
        result["train_cutoffs"][fold] = cutoffs
        for row in test:
            for key, threshold in cutoffs.items():
                row[key] = row["score"] <= threshold
                if predictions:
                    matched = predictions[(row["name"], row["noise"])]
                    if matched["sha256"] != row["sha256"]:
                        raise RuntimeError("Inconsistent input fingerprint")
                    row[key + "_grammar"] = row[key] and matched["stream"]
    for name in ("balanced", "strict"):
        result[name] = groups(speech, name)
        if predictions:
            result[name + "_grammar"] = groups(speech, name + "_grammar")
    return result


def main():
    scratch()
    rows = read("predictions.csv")
    if len(rows) != 1300:
        raise RuntimeError("Incomplete Vosk evaluation")
    by_mode = {}
    report = {}
    for mode in MODES:
        selected = [r for r in rows if r["mode"] == mode]
        by_mode[mode] = unique(selected)
        if len(selected) != 650:
            raise RuntimeError("Wrong trial count")
        for row in selected:
            for flag in ("stream", "final"):
                if row[flag] not in {"True", "False"}:
                    raise RuntimeError("Unexpected boolean")
                row[flag] = row[flag] == "True"
        report[mode] = {}
        for flag in ("stream", "final"):
            report[mode][flag] = groups(selected, flag)
            subset = [r for r in selected if r["text"] != TARGET]
            report[mode][flag]["without_enrollment"] = groups(subset, flag)["all"]
            report[mode][flag]["standalone"] = groups([r for r in selected if r["text"] == TARGET], flag)["all"]
        report[mode]["revised_to_negative"] = sum(r["stream"] and not r["final"] for r in selected)
        report[mode]["late_final"] = sum(not r["stream"] and r["final"] for r in selected)
    for key, rec in by_mode["free"].items():
        peer = by_mode["grammar"][key]
        if any(peer[f] != rec[f] for f in ("category", "text", "sha256", "rate", "measured_snr")):
            raise RuntimeError("Mismatched trial pair")
    speech = [r for r in by_mode["free"].values() if r["category"] != "control"]
    if len({r["sha256"] for r in speech}) != 160:
        raise RuntimeError("Missing utterances")
    report["measured_snr"] = {}
    for key in NOISE[1:]:
        values = [float(r["measured_snr"]) for r in speech if r["noise"] == key]
        report["measured_snr"][key] = {"minimum": min(values), "maximum": max(values)}
    report["seconds_by_rate"] = {k: statistics.mean(float(r["seconds"]) - 0.7 for r in speech
                                                    if r["rate"] == str(k)) for k in RATES}
    report["template"] = templates(read("template-trials.csv"), by_mode["grammar"])
    with Path("checked-summary.json").open("x", encoding="utf-8") as out:
        json.dump(report, out, ensure_ascii=False, allow_nan=False, indent=2)
    print("Checked 650 paired Vosk trials. Enrollment templates exclude all standalone wake clips.")
    for name in ("fixed", "balanced", "strict", "balanced_grammar", "strict_grammar"):
        print(name, report["template"][name]["all"])


if __name__ == "__main__":
    main()
