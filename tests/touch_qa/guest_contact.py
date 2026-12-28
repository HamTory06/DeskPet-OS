"""A fixed five-point direct touch fixture for the private QEMU guest only.
No host device, keyboard, pointer, network service or external input is accepted.
"""
import base64
from contextlib import contextmanager
import ctypes as C
import json
import os
import platform
from pathlib import Path
import pwd
import subprocess
import time
import xml.etree.ElementTree as ET

PANEL=((58,58),(742,58),(400,240),(58,422),(742,422))
NAME=b"DeskPet isolated portrait display"


def require(ok,why):
    if not ok:
        raise RuntimeError(why)


def guard():
    require(platform.machine()=="aarch64" and os.geteuid()==0,"Guest architecture")
    require(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes(),
            "Guest device tree")
    words=Path("/proc/cmdline").read_text().split()
    require("deskpet.touchqa=1" in words and "root=/dev/vda2" in words,"VM command line")
    require(subprocess.check_output(["findmnt","-n","-o","SOURCE","/"],text=True).strip()=="/dev/vda2",
            "QEMU root device")
    require(Path("/sys/devices/virtual/misc/uinput").is_dir() and not Path("/dev/vdb").exists(),
            "Unexpected VM devices")
    require(not list(Path("/dev/input").glob("event*")) and not Path("/dev/snd").exists()
            and not list(Path("/dev").glob("video*")),"Unexpected input, camera or audio")
    require([p.name for p in Path("/sys/class/net").iterdir()]==["lo"],"Unexpected NIC")
    angle,=[int(f.split("=")[1]) for f in words if f.startswith("deskpet.rotation=")]
    require(angle in (90,270),"Invalid angle")
    return angle


def check(rc):
    if rc<0:
        raise OSError(-rc,os.strerror(-rc))


@contextmanager
def portrait_device():
    guard()
    units=10 if "deskpet.subpixel=1" in Path("/proc/cmdline").read_text().split() else 1
    lib=C.CDLL("libevdev.so.2")
    context=C.c_void_p
    uint=C.c_uint
    integer=C.c_int
    def function(name,result,*args):
        entry=getattr(lib,"libevdev_"+name)
        entry.argtypes=list(args)
        entry.restype=result
        return entry
    event_type=function("enable_event_type",integer,context,uint)
    code=function("enable_event_code",integer,context,uint,uint,context)
    prop=function("enable_property",integer,context,uint)
    create=function("uinput_create_from_device",integer,context,integer,C.POINTER(context))
    send=function("uinput_write_event",integer,context,uint,uint,integer)
    node=function("uinput_get_devnode",C.c_char_p,context)
    new=function("new",context)
    device=new()
    require(device,"Allocate device descriptor")
    handle=context()
    try:
        function("set_name",None,context,C.c_char_p)(device,NAME)
        function("set_id_bustype",None,context,integer)(device,0x06)  # BUS_VIRTUAL
        check(prop(device,1))                              # INPUT_PROP_DIRECT
        check(event_type(device,1))                        # EV_KEY
        check(code(device,1,330,None))                     # BTN_TOUCH only
        check(event_type(device,3))                        # EV_ABS
        for which,maximum,resolution in ((0,479,9),(1,799,9),(47,1,0),
                                          (53,479,9),(54,799,9),(57,65535,0)):
            if which in (0,1,53,54):
                maximum=(maximum+1)*units-1
                resolution*=units
            data=(integer*6)(0,0,maximum,0,0,resolution)    # struct input_absinfo
            check(code(device,3,which,C.byref(data)))
        with open("/dev/uinput","wb",buffering=0) as uinput:
            check(create(device,uinput.fileno(),C.byref(handle)))
            try:
                devnode=Path(node(handle).decode())
                require(devnode.parent==Path("/dev/input") and devnode.name.startswith("event"),
                        "Unknown virtual event device")
                for _ in range(100):
                    properties=subprocess.run(["udevadm","info","--query=property","--name",str(devnode)],
                                               capture_output=True,text=True).stdout.splitlines()
                    if "ID_INPUT_TOUCHSCREEN=1" in properties:
                        break
                    time.sleep(.1)
                require("ID_INPUT_TOUCHSCREEN=1" in properties,"Guest input was not classified as a touchscreen")
                serial=Path("/sys/class/input")/devnode.name/"device/name"
                require(serial.read_bytes().strip()==NAME,"Unexpected virtual input name")
                require(len(list(Path("/dev/input").glob("event*")))==1,"Unexpected second device")
                print("TOUCHQA_DEVICE",devnode.name,"ID_INPUT_TOUCHSCREEN=1 BUS_VIRTUAL no-NIC")
                Path("/run/touch-device.ready").write_text("fixture\n")
                def tap(contact,x,y):
                    # Linux MT-B, one tracked finger on the sole virtual touchscreen.
                    require(0<=x<480 and 0<=y<800,"Raw sample off panel")
                    x,y=x*units,y*units
                    for args in ((1,330,1),(3,47,0),(3,57,contact),(3,53,x),(3,54,y),
                                 (3,0,x),(3,1,y),(0,0,0)):
                        check(send(handle,*args))
                    time.sleep(.17)
                    for args in ((1,330,0),(3,47,0),(3,57,-1),(0,0,0)):
                        check(send(handle,*args))
                yield tap
            finally:
                function("uinput_destroy",None,context)(handle)
    finally:
        function("free",None,context)(device)


def in_appliance(tap,uid,runtime):
    """A fixed offline journey through the deployed --panel process, not a Qt test harness."""
    import io
    import sys
    from PIL import Image
    sys.path.insert(0,"/opt/deskpet/current")
    from deskpet.ipc import Client
    client=Client()
    require("deskpet.rotation=90" in Path("/proc/cmdline").read_text().split(),"Factory orientation expected")
    for _ in range(235):
        try:
            if client.request("health").get("display"):
                break
        except Exception:
            pass
        time.sleep(.6)
    else:
        raise RuntimeError("Native panel did not acknowledge a frame")
    state=client.request("state")
    require(not state["setup"] and not state["simulator"] and not state["items"],"Require fresh appliance")
    require(not any(state["config"].get(k) for k in ("mic","openai","camera","share")),
            "No real credentials or permission accepted")
    processes=subprocess.check_output(["pgrep","-u",str(uid),"-f",
                        "^/usr/bin/python3 -B -s -m deskpet --panel$"],text=True).split()
    require(len(processes)==1,"Native application not running")
    proc=Path("/proc")/processes[0]
    command=proc.joinpath("cmdline").read_bytes().strip(b"\0").decode().replace("\0"," ")
    libraries=proc.joinpath("maps").read_text()
    require("libQt6Widgets.so" in libraries and "libQt6WaylandClient.so" in libraries,
            "Wayland Qt panel expected")
    cfg=ET.parse(runtime/"deskpet-labwc/rc.xml").getroot()
    matrix=cfg.findtext("./libinput/device[@category='touch']/calibrationMatrix")
    require(matrix=="0 -1 1 1 0 0","Default matrix not in use")
    print("TOUCHQA_NATIVE",command,matrix,flush=True)
    show=["runuser","-u","deskpet-display","--","env",f"XDG_RUNTIME_DIR={runtime}","WAYLAND_DISPLAY=wayland-0"]
    mode=subprocess.check_output(show+["wlr-randr"],text=True)
    require("480x800" in mode and "Transform: 90" in mode,"Display did not rotate")
    target=runtime/"app-observer.png"
    stages={}

    def shot():
        subprocess.run(show+["grim",str(target)],check=True,timeout=18)
        data=target.read_bytes()
        require(0<len(data)<250000,"Invalid capture")
        img=Image.open(io.BytesIO(data)).convert("RGB")
        require(img.size==(800,480),"Native panel size")
        return data,img

    def emit(tag,data):
        print("TOUCHQA_"+tag+"_BEGIN")
        print(base64.encodebytes(data).decode().strip())
        print("TOUCHQA_"+tag+"_END",flush=True)

    def expect(name,visible,keep=False):
        for _ in range(10):
            time.sleep(.55)
            data,img=shot()
            if visible(img):
                if keep:
                    stages[name]=data
                print("TOUCHQA_NATIVE_STATE",name,flush=True)
                return img
        emit("LAST",data)
        raise RuntimeError("Missing native page "+name)

    def blue(img,x,y):
        r,g,b=img.getpixel((x,y))
        return r<55 and 65<g<165 and b>170

    def active(img,coord):
        x,y=coord
        return sum(blue(img,u,v) for u in range(x-29,x+30,2) for v in range(y-29,y+30,2))>35

    def amber(img,x,y):
        r,g,b=img.getpixel((x,y))
        return r>185 and 90<g<172 and b<58

    def pick(number,x,y):
        tap(number,y,800-x)  # 90-degree conversion to portrait scanout coordinates

    expect("welcome",lambda img:blue(img,405,272))
    pick(1,528,331)
    expect("dock",lambda img:max(img.getpixel((326,206)))<18 and
           20<img.getpixel((235,431))[0]<82 and img.getpixel((604,400))[0]>68,True)
    require(client.request("state")["setup"],"Offline setup did not persist")
    pick(2,605,405)
    expect("settings",lambda img:blue(img,152,104))
    pick(3,78,268)
    expect("display",lambda img:blue(img,152,267) and any(blue(img,565,y) for y in range(102,126)),True)
    pick(4,694,427)
    for idx,(x,y) in enumerate(PANEL,1):
        expect("mark-"+str(idx),lambda img:active(img,(x,y)))
        print("TOUCHQA_SCAN",idx,y,800-x,flush=True)
        time.sleep(2.5)
        pick(idx+4,x,y)
    time.sleep(.8)
    data,img=shot()
    feedback=[]
    for x,y in PANEL:
        dots=[(u+.5,v+.5) for u in range(x-10,x+10) for v in range(y-10,y+10) if amber(img,u,v)]
        if len(dots)<40:
            emit("LAST",data)
            raise RuntimeError("Missing native touch feedback")
        feedback.append([round(sum(c[k] for c in dots)/len(dots),3) for k in (0,1)])
    final=client.request("state")
    require(final["setup"] and not final["items"] and not final["pending"],"Unexpected user records")
    require(final["budget"]["tokens"]==final["budget"]["requests"]==0,"No model calls expected")
    report={"rotation":90,"qpa":"wayland","window":list(img.size),"panel":list(img.size),
            "controls":list(PANEL),"feedback_px":feedback,"matrix":matrix,"setup_by_touch":True,
            "panel_command":command,"model_requests":0,"touches":9,
            "output":[s.strip() for s in mode.splitlines() if "current" in s or "Transform:" in s]}
    print("TOUCHQA_RESULT",json.dumps(report),flush=True)
    for key,image in stages.items():
        emit("STAGE_"+key,image)
    emit("PNG",data)
    print("TOUCHQA_COMPLETE",flush=True)


def main():
    angle=guard()
    uid=pwd.getpwnam("deskpet-display").pw_uid
    runtime=Path(f"/run/user/{uid}")
    report=runtime/"touch-report.json"

    def state():
        if report.exists() and not report.is_symlink() and report.stat().st_size<16000:
            return json.loads(report.read_text())
        return {}

    def capture():
        name=runtime/"touch-final.png"
        subprocess.run(["runuser","-u","deskpet-display","--","env",f"XDG_RUNTIME_DIR={runtime}",
                        "WAYLAND_DISPLAY=wayland-0","grim",str(name)],check=True,timeout=20)
        data=name.read_bytes()
        require(data[:8]==b"\x89PNG\r\n\x1a\n" and len(data)<250000,"Unexpected PNG")
        print("TOUCHQA_PNG_BEGIN")
        for line in base64.encodebytes(data).decode().splitlines():
            print(line)
        print("TOUCHQA_PNG_END")

    with portrait_device() as tap:
        if "deskpet.osflow=1" in Path("/proc/cmdline").read_text().split():
            return in_appliance(tap,uid,runtime)
        for _ in range(400):
            current=state()
            if current.get("window")==[800,480] and current.get("panel")==[800,480]:
                break
            time.sleep(.5)
        require(current.get("window")==[800,480] and current.get("panel")==[800,480],
                "No 800x480 Qt surface")
        cfg=ET.parse(runtime/"deskpet-labwc/rc.xml").getroot()
        matrix=cfg.findtext("./libinput/device[@category='touch']/calibrationMatrix")
        require(matrix and cfg.find("./touch").get("mouseEmulation")=="no","Touch configuration")
        print("TOUCHQA_MATRIX",matrix)
        versions=subprocess.check_output(["dpkg-query","-W","-f="+chr(36)+"{Package}="+chr(36)+"{Version} ",
                                          "labwc","libinput10","libevdev2","qt6-wayland"],text=True)
        print("TOUCHQA_PACKAGES",versions)
        print("TOUCHQA_LABWC",subprocess.check_output(["pgrep","-u",str(uid),"-x","labwc"],text=True).strip())
        require(tuple(tuple(p) for p in current["controls"])==PANEL,"Unexpected diagnostic geometry")
        for ordinal,(x,y) in enumerate(PANEL,1):
            # Physical scan-out coordinates are confirmed independently by the host.
            u,v=(y,800-x) if angle==90 else (480-y,x)
            time.sleep(.7)
            print("TOUCHQA_SCAN",ordinal,u,v,flush=True)
            time.sleep(2.5)
            tap(ordinal,u,v)
            for _ in range(55):
                current=state()
                if len(current.get("readings",()))==ordinal:
                    break
                time.sleep(.1)
            print("TOUCHQA_OBS",ordinal,current.get("readings"),flush=True)
            if len(current.get("readings",()))!=ordinal:
                print("TOUCHQA_FAILED_SAMPLE",json.dumps(current))
                capture()
                raise RuntimeError("Touch did not reach the production checker")
        current["matrix"]=matrix
        current["packages"]=versions.strip()
        print("TOUCHQA_RESULT",json.dumps(current),flush=True)
        time.sleep(1)
        capture()
        print("TOUCHQA_COMPLETE",flush=True)


if __name__=="__main__":
    guard()
    try:
        main()
    except Exception:
        uid=pwd.getpwnam("deskpet-display").pw_uid
        for ids in (["_UID="+str(uid)],["-u","deskpet-kiosk.service","-u","deskpet.service"]):
            subprocess.run(["journalctl","-b",*ids,"-o","cat","--no-pager","-n","30"],check=False)
        raise
