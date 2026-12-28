"""Run the native panel and its real local bridge in a disposable desktop profile."""
import argparse
import ctypes
import datetime
import gc
import json
import os
from pathlib import Path
import sys
import tempfile
import time

os.environ.setdefault("QT_QPA_PLATFORM","offscreen")
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from PySide6.QtCore import QObject,QEvent,QTimer,Qt,qVersion
from PySide6.QtWidgets import QApplication
from deskpet.app import DeskPet
from deskpet.ipc import Direct
from deskpet.native_bridge import NativeBridge
from deskpet.native_ui import MomoWindow


def memory_mib():
    if os.name=="nt":
        class Memory(ctypes.Structure):
            _fields_=[("size",ctypes.c_uint32),("faults",ctypes.c_uint32),("peak",ctypes.c_size_t),
                      ("resident",ctypes.c_size_t),("rest",ctypes.c_size_t*6)]
        info=Memory()
        info.size=ctypes.sizeof(info)
        if not ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(-1),ctypes.byref(info),info.size):
            raise OSError("Cannot measure test process")
        return round(info.resident/1048576,2)
    if Path("/proc/self/status").exists():
        kbytes=next(x for x in Path("/proc/self/status").read_text().splitlines() if x.startswith("VmRSS:"))
        return round(int(kbytes.split()[1])/1024,2)
    return None


class FrameCounter(QObject):
    frames=0

    def eventFilter(self,obj,event):
        if event.type()==QEvent.Type.Paint:
            self.frames+=1
        return False


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--seconds",type=int,default=1800)
    args=parser.parse_args()
    if not 5<=args.seconds<=86400:
        raise ValueError("Use 5 to 86400 seconds")
    qt=QApplication([])
    errors=[]
    sys.excepthook=lambda kind,error,tb:(errors.append(kind.__name__),qt.exit(1))
    with tempfile.TemporaryDirectory(prefix="momo-native-") as profile:
        service=DeskPet(Path(profile),simulator=True)
        service.settings.change({},setup=True)
        service.start()
        transport=Direct(service)
        bridge=NativeBridge(transport)
        w=MomoWindow(bridge,simulator=False,audio_device="mock")
        counter=FrameCounter()
        w.home_view.face.installEventFilter(counter)
        w.show()
        bridge.start()
        totals={"peak":0,"samples":0}
        start=time.monotonic()
        timer=QTimer(w)
        timer.setTimerType(Qt.TimerType.PreciseTimer)
        def record(**payload):
            print(json.dumps(payload,separators=(",",":")),flush=True)
        def sample():
            now=time.monotonic()
            if not (w.state and transport.display and w.home_view.face.isVisible() and counter.frames>4):
                if now-start>=15:
                    raise RuntimeError("Startup failed")
                return
            if "time" not in totals:
                gc.collect()
                totals.update(time=now,cpu=time.process_time(),rss=memory_mib(),frames=counter.frames,
                              widgets=len(qt.allWidgets()))
                record(at=datetime.datetime.now(datetime.timezone.utc).isoformat(),qt=qVersion(),
                       mode=qt.platformName(),width=w.width(),height=w.height(),
                       initialMiB=totals["rss"],widgets=totals["widgets"],duration=args.seconds)
                timer.setInterval(min(30000,args.seconds*1000))
                return
            elapsed=now-totals["time"]
            current=memory_mib()
            totals["peak"]=max(totals["peak"],current or 0)
            totals["samples"]+=1
            cpu=100*(time.process_time()-totals["cpu"])/elapsed
            speed=(counter.frames-totals["frames"])/elapsed
            present=(w.isVisible() and w.page is w.home_view and not w.home_view.menu and not w.overlays)
            assert bridge.connected and present and transport.display
            assert not service.busy and not service.settings.credentials()
            assert w.state["budget"]["tokens"]==0 and w.state["budget"]["requests"]==0
            assert not w.speech.active and not w.speech.playing
            assert speed>5 and not errors
            if elapsed+.001<args.seconds:
                record(seconds=round(elapsed,2),fps=round(speed,2),cpuOneCore=round(cpu,2),
                       residentMiB=current,widgets=len(qt.allWidgets()))
                timer.setInterval(max(1,min(30000,round((args.seconds-elapsed)*1000))))
                return
            gc.collect()
            count=len(qt.allWidgets())
            record(end=datetime.datetime.now(datetime.timezone.utc).isoformat(),seconds=round(elapsed,2),
                   samples=totals["samples"],fps=round(speed,2),cpuOneCore=round(cpu,2),
                   finalMiB=memory_mib(),peakSampleMiB=totals["peak"],widgets=count,errors=len(errors))
            assert count<=totals["widgets"]+2
            qt.quit()
        timer.timeout.connect(sample)
        timer.start(250)
        try:
            code=qt.exec()
            if code or errors:
                raise RuntimeError(str(errors))
            print("PASS native panel stable, local bridge ready, no physical audio, no model requests",flush=True)
        finally:
            w.close()
            bridge.close()
            service.close()
    return 0


if __name__=="__main__":
    sys.exit(main())
