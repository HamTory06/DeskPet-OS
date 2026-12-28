"""Serial AB/BA full-frame renderer trials. Startup, IPC, presentation and disk I/O are not timed."""
from pathlib import Path
import argparse
import datetime
import hashlib
import json
import os
import platform
import statistics
import subprocess
import sys


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--rust",type=Path,required=True)
    p.add_argument("--reference",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--rounds",type=int,default=10)
    args=p.parse_args()
    if not 5<=args.rounds<=60 or args.output.exists():
        p.error("Choose 5–60 rounds and a new JSON output file")
    qt=Path(__file__).with_name("qt_face_bench.py")
    cmd={"Qt":[sys.executable,"-B",str(qt),"--reference",str(args.reference)],
         "Rust":[str(args.rust.resolve())]}
    samples={"Qt":[],"Rust":[]}
    started=datetime.datetime.now(datetime.timezone.utc)
    order=[]
    for i in range(args.rounds):
        for name in (("Qt","Rust") if i%2==0 else ("Rust","Qt")):
            result=subprocess.run(cmd[name],stdout=subprocess.PIPE,stderr=subprocess.PIPE,stdin=subprocess.DEVNULL,
                                  env={**os.environ,"QT_QPA_PLATFORM":"offscreen","RAYON_NUM_THREADS":"1",
                                       "PYTHONDONTWRITEBYTECODE":"1"},timeout=300,check=False)
            if result.returncode:
                raise RuntimeError(f"{name} exited {result.returncode}. Check the dependencies.")
            data=json.loads(result.stdout)
            if (data["renderer"],data["width"],data["height"],data["warmup"],data["frames"],data["clock"])!=(
                name,800,480,30,300,"100000+17*i ms"):
                raise ValueError("Unlike workload")
            order.append(name)
            samples[name].append(data)
            print(i+1,name,round(data["wall_ns"]/1e6,3),round(data["thread_cpu_ns"]/1e6,3),flush=True)
        a,b=(samples[n][-1] for n in ("Qt","Rust"))
        # Count is a check on final illuminated geometry. Antialiasing algorithms differ.
        if any(abs(a[k]/b[k]-1)>.02 for k in ("lit","green_sum")) or any(
            abs(x-y)>1 for x,y in zip(a["bounds"],b["bounds"])):
            raise ValueError("Rendered geometry check failed")
    summary={}
    for name,rows in samples.items():
        summary[name]={}
        for src,dest in (("wall_ns","wall"),("thread_cpu_ns","cpu")):
            values=[row[src]/1e6 for row in rows]
            summary[name][dest]={
             "sum_ms":round(sum(values),5),"median_300_frames_ms":round(statistics.median(values),5),
             "min_300_frames_ms":round(min(values),5),"max_300_frames_ms":round(max(values),5),
             "mean_frame_ms":round(statistics.mean(values)/300,7),
             "stdev_300_frames_ms":round(statistics.stdev(values),5)}
    diffs={}
    for metric in ("wall","cpu"):
        qt_ms=summary["Qt"][metric]["sum_ms"]
        rust_ms=summary["Rust"][metric]["sum_ms"]
        diffs[metric]={"rust_reduction_pct":round(100*(1-rust_ms/qt_ms),2),
                       "qt_time_divided_by_rust":round(qt_ms/rust_ms,3) if rust_ms else None}
    result={"start_utc":started.isoformat(timespec="seconds"),"end_utc":datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "platform":platform.system()+" "+platform.release(),"architecture":platform.machine(),
        "mode":"One render thread. Full 800 x 480 memory repaint, animated vertical idle bob, fixed gaze. No random blinks.",
        "clock":"Frame i = 100000 + 17*i milliseconds. Motion advances with this clock in both implementations.",
        "scope":"No window, presentation, network, audio, input devices or rendering of assistant data. Startup, fonts, file access and output checks excluded.",
        "cpu_note":"CPU timing measures the render thread. Windows GetThreadTimes is quantized. Use totals across repeats, especially for short batches.",
        "order":order,"rounds_per_renderer":args.rounds,
        "rust_sha256":hashlib.sha256(args.rust.read_bytes()).hexdigest(),
        "summary":summary,"difference":diffs,"trials":samples}
    with args.output.open("x",encoding="utf8",newline="\n") as f:
        json.dump(result,f,indent=2)
        f.write("\n")
    print(summary)
    print(diffs)


if __name__=="__main__":
    main()
