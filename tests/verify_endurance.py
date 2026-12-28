#!/usr/bin/env python3
"""Recompute ARM64 endurance counters and memory drift from a report or a live, private serial capture."""
import argparse
import json
from pathlib import Path
import re
from statistics import median


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def extract(file, active=False):
    if file.suffix==".json":
        report=json.loads(file.read_text(encoding="utf-8"))
        require(report["imageSha256"] and report["logSha256"],"Missing run provenance")
        return report["started"],report["samples"],report["finished"]
    raw=file.read_bytes().decode("utf-8","replace")
    require(not re.search(r"(?m)^(?:QA_FAIL|TEST FAILURE|DESKPET_VM_FAILED|Traceback )",raw),"Guest reported failure")
    first=[]
    rows=[]
    last=[]
    for prefix,line in re.findall(r"(?m)^SOAK_(BEGIN|SAMPLE|SUMMARY) (\{[^\r\n]*\})[ \t\r]*$",raw):
        {"BEGIN":first,"SAMPLE":rows,"SUMMARY":last}[prefix].append(json.loads(line))
    require(len(first)==1 and len(last)<=1,"Invalid or incomplete serial header")
    done=bool(last) and all(tag in raw for tag in ["ARM_RUST_END_FRAME_OK","DESKPET_TEST_OK smoke","reboot: Power down"])
    if not active:
        require(done,"No verified shutdown and final frame")
    return first[0],rows,last[0] if done else None


def calculate(path,active=False,warmup=1800):
    start,rows,last=extract(path,active)
    require(bool(rows),"No completed cycles")
    require(start["two_processes"]==["service","panel"],"Unknown process order")
    seconds=start["seconds"]
    interval=start["interval"]
    previous=-1
    for i,record in enumerate(rows):
        at=record["seconds"]
        require(at>previous and record["cycles"]==i+1,"Missing, duplicate or out-of-order sample")
        require(at>=min(seconds,i*interval)-.1,"Cycle before planned sample")
        for k in ("pssMiB","fds","cpuOneVcpu"):
            require(len(record[k])==2 and all(0<=v<1e6 for v in record[k]),"Invalid metric "+k)
        previous=at
    final=rows[-1]
    if last:
        require(last["seconds"]>=seconds and last["restarts"]==0,"Unexpected restart or short measurement")
        require(last["modelRequests"]==0,"Unexpected model invocation")
        for key in ("cycles","statusQueries","notificationsAcknowledged","integrityTests"):
            require(last[key]==len(rows),key+" differs from the sample count")
        for key,v in final.items():
            require(last[key]==v,"Last sample mismatch for "+key)
    settled=[row for row in rows if row["seconds"]>=warmup]
    count=min(len(settled)//4,12)
    metrics={}
    for n,process in enumerate(start["two_processes"]):
        values=[r["pssMiB"][n] for r in rows]
        fds=[r["fds"][n] for r in rows]
        metrics[process]={"pssMiB":[values[0],values[-1]],"peakPssMiB":max(values),
                          "fdsMinMax":[min(fds),max(fds)],"cpuPercentOfOneVcpu":final["cpuOneVcpu"][n]}
        if last:
            require(max(values)==last["peakPssMiB"][n] and max(fds)==last["maxFds"][n],"Incorrect reported maximum")
        if count:
            early=median(r["pssMiB"][n] for r in settled[:count])
            late=median(r["pssMiB"][n] for r in settled[-count:])
            metrics[process].update(firstMedianMiB=round(early,3),lastMedianMiB=round(late,3),
                                    changeMiB=round(late-early,3))
    return {"state":"complete" if last else "active","startUtc":start["at"],
            "targetSeconds":seconds,"elapsedSeconds":final["seconds"],"cycles":len(rows),
            "warmupSeconds":warmup,"medianWindowSamples":count,"metrics":metrics,
            "restarts":last["restarts"] if last else None}


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("record",type=Path)
    parser.add_argument("--allow-active",action="store_true")
    parser.add_argument("--warmup",type=int,default=1800)
    parser.add_argument("--save",type=Path)
    args=parser.parse_args()
    result=calculate(args.record,args.allow_active,args.warmup)
    body=json.dumps(result,indent=2)
    if args.save:
        with args.save.open("x",encoding="utf-8",newline="\n") as f:f.write(body+"\n")
    print(body)
