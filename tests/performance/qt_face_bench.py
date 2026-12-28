"""Repaint the unmodified DeskPet OS v1.0 idle face. No window, user profile or device."""
from pathlib import Path
import argparse
import hashlib
import json
import os
import platform
import sys
import time


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    default=Path(__file__).resolve().parents[2]/"release"/"checkout-v1.0" if len(Path(__file__).resolve().parents)>2 else Path.cwd()
    parser.add_argument("--reference",type=Path,default=default)
    args=parser.parse_args()
    os.environ["QT_QPA_PLATFORM"]="offscreen"
    os.environ["QT_LOGGING_RULES"]="qt.qpa.*=false"
    sys.path.insert(0,str(args.reference.resolve()))
    from PySide6.QtCore import QThreadPool,qVersion
    from PySide6.QtGui import QImage,QPainter
    from deskpet import native_face
    source=Path(native_face.__file__).resolve()
    assert source==(args.reference/"deskpet/native_face.py").resolve()
    renderer=hashlib.sha256(source.read_bytes()).hexdigest()
    QThreadPool.globalInstance().setMaxThreadCount(1)
    img=QImage(800,480,QImage.Format.Format_ARGB32_Premultiplied)
    motion=native_face.Motion()
    motion.since=0.
    motion.last=99.983
    motion.glance=motion.blink=float("inf")
    motion.x=motion.y=motion.dx=motion.dy=0.
    frame_time=0.
    # The production path computes its own elapsed time, so supply the same
    # deterministic frame clock that the Rust renderer receives.
    native_face.monotonic=lambda:frame_time
    painter=QPainter(img)
    if not painter.isActive():
        raise RuntimeError("Offscreen painter unavailable")
    try:
        for i in range(30):
            frame_time=(100000+i*17)/1000
            motion.draw(painter,0.,still=False)
        cpu=time.thread_time_ns()
        wall=time.perf_counter_ns()
        for i in range(30,330):
            frame_time=(100000+i*17)/1000
            motion.draw(painter,0.,still=False)
        wall=time.perf_counter_ns()-wall
        cpu=time.thread_time_ns()-cpu
    finally:
        painter.end()
    # The visual guard runs outside the timed section.
    rgb=img.convertToFormat(QImage.Format.Format_RGBA8888)
    pix=rgb.constBits().tobytes()
    count=0
    left,top,right,bottom=800,480,0,0
    for i in range(0,len(pix),4):
        if pix[i+1]>180 and pix[i+2]>150 and pix[i]<160:
            x=(i//4)%800
            y=i//3200
            left=min(left,x)
            right=max(right,x)
            top=min(top,y)
            bottom=max(bottom,y)
            count+=1
    assert 24500<count<29500
    print(json.dumps(dict(renderer="Qt",width=800,height=480,warmup=30,frames=300,
        thread_cpu_ns=cpu,wall_ns=wall,lit=count,green_sum=sum(pix[1::4]),
        bounds=[left,top,right,bottom],clock="100000+17*i ms",
        target=platform.machine(),qt=qVersion(),python=platform.python_version(),
        original_sha256=renderer),separators=(",",":")))


if __name__=="__main__":
    main()
