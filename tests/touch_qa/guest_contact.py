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


def request(op,body=None):
    import socket
    payload={"op":op}
    if body is not None:
        payload["body"]=body
    with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as client:
        client.settimeout(15)
        client.connect("/run/deskpet-session/momo.sock")
        client.sendall(json.dumps(payload,separators=(",",":")).encode()+b"\n")
        with client.makefile("rb") as f:
            data=f.readline(262145)
    require(data.endswith(b"\n") and len(data)<=262144,"Invalid local state")
    obj=json.loads(data)
    require(isinstance(obj,dict) and obj.get("ok",True),"Local service error")
    return obj


def initialize(angle):
    """Use the service API before the first session starts. No host settings."""
    import socket
    for _ in range(100):
        try:
            status=request("health")
            break
        except OSError:
            time.sleep(.5)
    else:
        raise RuntimeError("DeskPet service did not become available")
    require(status.get("native")=="rust" and status.get("version")=="1.0.4","Rust OS required")
    require(status["rotation"]==90,"Expected unconfigured stock image")
    state=request("state")
    require(not state["simulator"] and not state["setup"] and not state["items"] and not state["alerts"],
            "Fresh test profile required")
    require(not any(state["config"].get(k) for k in ("openai","mic","camera","share")),"No credentials or consent accepted")
    if angle==270:
        request("action",{"action":"settings","values":{"rotation":270}})
    require(request("health")["rotation"]==angle,"Test rotation did not persist in overlay")
    notify=os.environ["NOTIFY_SOCKET"]
    if notify.startswith("@"):
        notify="\0"+notify[1:]
    with socket.socket(socket.AF_UNIX,socket.SOCK_DGRAM) as s:
        s.sendto(b"READY=1",notify)


def verify_processes(uid):
    import hashlib
    executable=Path("/opt/deskpet/current/momo")
    require(executable.read_bytes()[:6]==b"\x7fELF\x02\x01","Expected AArch64 executable")
    with executable.open("rb") as source:
        digest=hashlib.file_digest(source,"sha256").hexdigest()
    commands={}
    for who,mode in ((pwd.getpwnam("deskpet").pw_uid,"service"),(uid,"present"),(uid,"panel")):
        command=f"{executable} --{mode}"
        pids=subprocess.check_output(["pgrep","-u",str(who),"-f","^"+command+"$"],text=True).split()
        require(len(pids)==1,"One Rust process per role required")
        proc=Path("/proc")/pids[0]
        require((proc/"exe").resolve()==executable.resolve(),"Unexpected application executable")
        maps=(proc/"maps").read_text().lower()
        require(not any(s in maps for s in ("libpython","libqt","libwebkit","chromium","firefox")),
                "Unexpected display dependency")
        commands[mode]=command
    return commands,digest


def traces(uid):
    """Read only the Wayland down coordinates from a newly booted fixture."""
    import re
    messages=subprocess.run(["journalctl","--no-pager","-b","-o","cat","_UID="+str(uid),
                             "--grep=wl_touch.*down"],capture_output=True,text=True,timeout=15).stdout
    if not messages:
        messages=subprocess.run(["journalctl","--no-pager","-b","-u","deskpet-kiosk.service","-o","cat",
                                 "--grep=wl_touch.*down"],capture_output=True,text=True,timeout=15).stdout
    result=[]
    for line in messages.splitlines():
        match=re.search(r"wl_touch[@#]\d+\.down,?\s*\((.*)\)",line)
        if not match:
            continue
        vals=match[1].rsplit(",",2)
        if len(vals)==3:
            x,y=[float(n.split(":")[-1]) for n in vals[1:]]
            result.append([x,y])
    return result


def emit(tag,data):
    print("TOUCHQA_"+tag+"_BEGIN")
    print(base64.encodebytes(data).decode().strip())
    print("TOUCHQA_"+tag+"_END",flush=True)


class RGB:
    def __init__(self,data):
        header,dim,max_sample,raw=data.split(b"\n",3)
        require(header==b"P6" and dim.split()==[b"800",b"480"] and max_sample==b"255"
                and len(raw)==800*480*3,"Unexpected guest display size")
        self.data=raw

    def pixel(self,x,y):
        i=(y*800+x)*3
        return self.data[i:i+3]

    def blue(self,x,y):
        r,g,b=self.pixel(x,y)
        return r<55 and 65<g<165 and b>170

    def active(self,coord):
        x,y=coord
        return sum(self.blue(u,v) for u in range(x-29,x+30,2) for v in range(y-29,y+30,2))>35

    def ready_dock(self):
        # Verify contrast across the settings icon rather than relying on the
        # exact shade of one pixel in the gear's transparent centre.
        if max(self.pixel(326,206))>=18 or not 20<self.pixel(235,431)[0]<82:
            return False
        samples=[self.pixel(x,y) for y in range(377,421,2) for x in range(583,627,2)]
        bright=sum(min(rgb)>=190 for rgb in samples)
        steel=sum(b>r and 65<b<175 for r,_,b in samples)
        return bright>50 and steel>70

    def dots(self):
        # Position of the rendered orange markers, independent of debug events.
        raw=self.data
        dots=set()
        for n in range(0,len(raw),3):
            if raw[n]>185 and 90<raw[n+1]<172 and raw[n+2]<58:
                dots.add((n//3%800,n//2400))
        centers=[]
        while dots:
            todo=[dots.pop()]
            points=[]
            while todo:
                x,y=todo.pop()
                points.append((x+.5,y+.5))
                for neighbour in ((x-1,y),(x+1,y),(x,y-1),(x,y+1)):
                    if neighbour in dots:
                        dots.remove(neighbour)
                        todo.append(neighbour)
            if 35<=len(points)<=115:
                centers.append([round(sum(p[k] for p in points)/len(points),4) for k in (0,1)])
        return centers


def exercise(tap,uid,runtime,angle,identity):
    import math
    initialize(angle)
    for _ in range(225):
        try:
            if request("health").get("display"):
                break
        except OSError:
            pass
        time.sleep(.6)
    else:
        raise RuntimeError("Rust panel did not acknowledge a frame")
    commands,digest=verify_processes(uid)
    actual=request("state").get("displayInfo",{})
    require(actual.get("kind")=="dsi" and actual.get("output")=="DSI-1" and actual.get("rotation")==angle
            and (actual.get("width"),actual.get("height"))==(800,480) and "800x480" in actual.get("modes",[]),
            "Missing live DSI metadata")
    require(actual.get("aspectRatio")=="5:3" and actual.get("supportedRatios")==["5:3"],
            "DSI aspect must use the oriented 800x480 size")
    config_path=runtime/"deskpet-labwc/rc.xml"
    cfg=ET.parse(config_path).getroot()
    matrix=cfg.findtext("./libinput/device[@category='touch']/calibrationMatrix")
    expected="0 -1 1 1 0 0" if angle==90 else "0 1 0 -1 0 1"
    require(matrix==expected and cfg.find("./touch").get("mouseEmulation")=="no","Production touch configuration")
    print("TOUCHQA_NATIVE",commands["panel"],matrix,flush=True)
    show=["runuser","-u","deskpet-display","--","env",f"XDG_RUNTIME_DIR={runtime}","WAYLAND_DISPLAY=wayland-0"]
    mode=subprocess.check_output(show+["/usr/bin/wlr-randr.touch-test"],text=True)
    require("480x800" in mode and f"Transform: {angle}" in mode,"Display did not rotate")
    labwc,=subprocess.check_output(["pgrep","-u",str(uid),"-x","labwc"],text=True).split()
    versions=subprocess.check_output(["dpkg-query","-W","-f="+chr(36)+"{Package}="+chr(36)+"{Version} ",
                                      "labwc","libinput10","libevdev2","grim"],text=True).strip()
    stages={}
    def shot(fmt="ppm"):
        data=subprocess.check_output(show+["grim","-t",fmt,"-"],timeout=20)
        if fmt=="png":
            require(data.startswith(b"\x89PNG\r\n\x1a\n") and len(data)<500000,"Expected PNG")
            return data
        return RGB(data)

    def expect(name,test,keep=False):
        for _ in range(12):
            time.sleep(.5)
            sample=shot()
            if test(sample):
                if keep:
                    stages[name]=shot("png")
                print("TOUCHQA_NATIVE_STATE",name,flush=True)
                return
        emit("LAST",shot("png"))
        raise RuntimeError("Missing application page "+name)

    def portrait(x,y):
        return (y,800-x) if angle==90 else (480-y,x)
    def pick(index,x,y):
        tap(index,*portrait(x,y))

    expect("welcome",lambda img:all(img.blue(x,272) for x in (507,565,620)))
    pick(1,528,331)
    expect("dock",RGB.ready_dock,True)
    require(request("state")["setup"],"Offline setup did not persist")
    pick(2,605,405)
    expect("settings",lambda img:img.blue(168,104))
    pick(3,78,268)
    # The resolution controls now occupy the top group. Match the selected
    # rail entry, the brightness slider and the text inside the test button.
    expect("display",lambda img:img.blue(168,267)
           and any(img.blue(565,y) for y in range(299,323))
           and any(max(img.pixel(x,y))<95 for x in range(687,724) for y in range(420,443)),True)
    pick(4,694,427)
    expect("diagnostics",lambda img:img.active(PANEL[0]))
    if identity:
        # Apply a negative control only after opening the checker normally.
        content=config_path.read_text()
        require(content.count(expected)==1,"Cannot isolate the calibration setting")
        matrix="1 0 0 0 1 0"
        config_path.write_text(content.replace(expected,matrix))
        subprocess.run(show+["LABWC_PID="+labwc,"labwc","--reconfigure"],check=True,timeout=10)
        time.sleep(1.5)
        require(request("health")["display"],"Reconfiguration interrupted the application")
    for index,(x,y) in enumerate(PANEL,1):
        expect("mark-"+str(index),lambda img:img.active((x,y)))
        print("TOUCHQA_SCAN",index,*portrait(x,y),flush=True)
        time.sleep(2.5)
        pick(index+4,x,y)
    time.sleep(.9)
    picture=shot("png")
    sample=shot()
    feedback=sample.dots()
    if len(feedback)!=5:
        emit("LAST",picture)
        print("TOUCHQA_MARKERS",feedback)
        raise RuntimeError("Five separate screen markers required")
    final=request("state")
    require(final["setup"] and not final["items"] and not final["pending"],"Unexpected user records")
    require(not final["history"] and not final["voice"] and not final["cameraActive"],"Unexpected activity")
    points=traces(uid)
    if len(points)!=9:
        print("TOUCHQA_TRACE_COUNT",len(points))
        emit("LAST",picture)
        raise RuntimeError("Require nine guest Wayland touch events")
    ordered=[]
    for x,y in points[-5:]:
        dot=min(feedback,key=lambda point:math.dist(point,(x,y)))
        require(math.dist(dot,(x,y))<=1.5,"Rendered feedback did not match the Wayland contact")
        ordered.append(dot)
        feedback.remove(dot)
    report={"rotation":angle,"backend":"rust-wayland","window":[800,480],"panel":[800,480],
            "commands":commands,"native_sha256":digest,"controls":list(PANEL),
            "matrix":matrix,"production_matrix":expected,"setup_by_touch":True,"touches":points,
            "readings":ordered,"distances":[math.dist(a,b) for a,b in zip(PANEL,points[-5:])],
            "output":[s.strip() for s in mode.splitlines() if "current" in s or "Transform:" in s],
            "display_info":actual,"packages":versions}
    print("TOUCHQA_RESULT",json.dumps(report),flush=True)
    for key,image in stages.items():
        emit("STAGE_"+key,image)
    emit("PNG",picture)
    print("TOUCHQA_COMPLETE",flush=True)


if __name__=="__main__":
    angle=guard()
    control="deskpet.identitycontrol=1" in Path("/proc/cmdline").read_text().split()
    uid=pwd.getpwnam("deskpet-display").pw_uid
    try:
        with portrait_device() as tap:
            exercise(tap,uid,Path(f"/run/user/{uid}"),angle,control)
    except Exception:
        for ids in (["_UID="+str(uid)],["-u","deskpet-kiosk.service","-u","deskpet.service"]):
            subprocess.run(["journalctl","-b",*ids,"-o","cat","--no-pager","-n","24"],check=False)
        raise
