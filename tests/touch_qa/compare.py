"""Compare only like-for-like 5-point diagnostic runs. Stability and accuracy are separate."""
from __future__ import annotations
import argparse
import hashlib
import json
import math
from pathlib import Path


def check(condition,reason):
    if not condition:
        raise ValueError(reason)


def read(folder):
    path=folder/"result.json"
    check(path.is_file() and not path.is_symlink() and path.stat().st_size<65536,"Require a test result")
    data=json.loads(path.read_text(encoding="utf8"))
    check(data["panel"]==[800,480] and data["physical_px"]==[480,800] and data["backend"]=="rust-wayland",
          "Expected a portrait GPU with a rotated Wayland surface")
    for field in ("controls","readings","scanout"):
        check(len(data[field])==5,"Five samples required")
    check(len(data["touches"])==9,"Touch data required")
    raw=data["touches"][-5:]
    logical=data["readings"]
    check(all(len(s["scanout_candidates"])==1 for s in data["scanout"]),"Marker detection")
    visible=[s["scanout_candidates"][0][:2] for s in data["scanout"]]
    expected=[s["virtual_contact_px"] for s in data["scanout"]]
    check(max(math.dist(a,b) for a,b in zip(expected,visible))<=2,"Missing matching scan-out targets")
    error=[math.dist(p,q) for p,q in zip(data["controls"],logical)]
    event_error=[math.dist(p,q) for p,q in zip(data["controls"],raw)]
    check(max(event_error)==max(data["distances"]),"Diagnostic distances inconsistent")
    passed=(sum(distance>50 for distance in event_error)==4 if data["control"]=="identity"
            else max(event_error)<=2)
    if "accepted" in data:
        check(data["accepted"]==passed,"Mismatch between stated and calculated results")
    observation={
        "at":data["time_utc"],
        "result_sha256":hashlib.sha256(path.read_bytes()).hexdigest(),
        "wayland_touch_px":raw,"diagnostic_px":logical,"scanout_px":visible,
        "diagnostic_max_error_px":round(max(error),4),
        "diagnostic_mean_error_px":round(sum(error)/len(error),4),
        "touch_event_max_error_px":round(max(event_error),4),
        "test_passed":passed,
    }
    common={k:data[k] for k in ("kernel","native_sha256","raw_sha256","rotation","control","matrix",
                                 "controls","packages")}
    common["units_per_pixel"]=data.get("input_units_per_pixel",1)
    common["preview_sha256"]=data.get("preview_sha256")
    common["display_info"]=data.get("display_info")
    common["contact_px"]=expected
    return common,observation


def pair(first,repeat):
    settings,a=read(first)
    other,b=read(repeat)
    check(settings==other,"Raw image, matrix, display geometry, input or package set changed")
    check(first.resolve()!=repeat.resolve() and a["at"]!=b["at"],"Two independent runs are required")
    deviations={k:round(max(math.dist(p,q) for p,q in zip(a[k],b[k])),4)
                for k in ("scanout_px","wayland_touch_px","diagnostic_px")}
    return {"settings":settings,"first":a,"repeat":b,"max_delta_px":deviations,
            "same_verdict":a["test_passed"]==b["test_passed"],
            "exact_coordinate_repeat":all(x==0 for x in deviations.values())}


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("first",type=Path)
    parser.add_argument("repeat",type=Path)
    args=parser.parse_args()
    result=pair(args.first,args.repeat)
    print(json.dumps(result,indent=2))
    check(result["same_verdict"] and result["exact_coordinate_repeat"],
          "Coordinates or verdict differed. Inspect both measurements.")
