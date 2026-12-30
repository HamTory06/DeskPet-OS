"""Exercise the DeskPet test copy on a new private desktop without changing monitor settings.
Only the window belonging to the newly created simulator process is addressed.
"""
import argparse
import ctypes as c
import ctypes.wintypes as w
import json
from pathlib import Path
import shutil
import time

import soak


get_rect=soak.api(soak.user,"GetWindowRect",w.BOOL,w.HWND,c.POINTER(w.RECT))
position=soak.api(soak.user,"SetWindowPos",w.BOOL,w.HWND,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.UINT)
dpi_context=soak.api(soak.user,"SetThreadDpiAwarenessContext",c.c_void_p,c.c_void_p)
get_dpi=soak.api(soak.user,"GetDpiForWindow",w.UINT,w.HWND)
monitor_for=soak.api(soak.user,"MonitorFromWindow",w.HANDLE,w.HWND,w.DWORD)
get_monitor=soak.api(soak.user,"GetMonitorInfoW",w.BOOL,w.HANDLE,c.c_void_p)

class Monitor(c.Structure):
    _fields_=[("size",w.DWORD),("bounds",w.RECT),("work",w.RECT),("flags",w.DWORD)]


def size(r):
    return (r.right-r.left,r.bottom-r.top)


def require(condition,detail):
    if not condition:
        raise RuntimeError(detail)


def stable(desk,proc,wanted=None,deadline=9):
    end=time.monotonic()+deadline
    prior=None
    n=0
    while time.monotonic()<end:
        soak.assert_running(proc)
        found=soak.window(desk,proc)
        if found and (wanted is None or found[1:]==wanted):
            n=n+1 if prior==found else 1
            if n>=4:
                require(soak.ping(found[0],proc) is not None,"no response")
                if soak.window(desk,proc)==found:
                    return found
        prior=found
        time.sleep(.09)
    raise RuntimeError(f"expected {wanted}, measured {prior[1:] if prior else None}")


def key(hwnd,proc,code,scan):
    # Targeted WM_KEYDOWN and WM_KEYUP on the isolated process only.
    for msg,mask in ((0x100,0),(0x101,0xc0000000)):
        soak.ensure_owner(hwnd,proc)
        soak.checked(soak.post(hwnd,msg,code,mask | (scan << 16) | 1))


main_thread_id=soak.api(soak.kernel,"GetThreadId",w.DWORD,w.HANDLE)
main_thread_process=soak.api(soak.kernel,"GetProcessIdOfThread",w.DWORD,w.HANDLE)
pause_test_thread=soak.api(soak.kernel,"SuspendThread",w.DWORD,w.HANDLE)


def click(hwnd,proc,x,y):
    # On an inactive desktop there is no real pointer. Handling WM_MOUSEMOVE
    # before the rest of the gesture is queued can insert WM_MOUSELEAVE
    # between down and up. Use only the original handle from soak.isolated.
    soak.ensure_owner(hwnd,proc)
    require(proc.tid and main_thread_id(proc.thread)==proc.tid
            and main_thread_process(proc.thread)==proc.pid
            and soak.owner(hwnd,None)==proc.tid,"expected the private simulator UI thread")
    point=(y<<16)|x
    gesture=((0x200,0),(0x201,1),(0x202,0))
    previous=pause_test_thread(proc.thread)
    if previous==0xffffffff:
        raise c.WinError(c.get_last_error())
    try:
        require(previous==0,"unexpected test thread state")
        # Asynchronous posts only. Never wait on the window while queuing.
        for msg,mask in gesture:
            soak.checked(soak.post(hwnd,msg,mask,point))
    finally:
        if soak.resume(proc.thread)==0xffffffff:
            raise c.WinError(c.get_last_error())


def logical_click(hwnd,proc,wanted,point):
    # Match the centered layout on a wide monitor. Click default-size
    # settings using client coordinates only, without a screen scrape.
    cr=w.RECT()
    soak.checked(soak.client(hwnd,c.byref(cr)))
    require(size(cr)==wanted,"unexpected size before input")
    width,height=wanted
    zoom=min(width/800,height/480)
    x,y=point
    require(soak.ping(hwnd,proc) is not None,"window not ready before pointer input")
    click(hwnd,proc,round((width-800*zoom)/2+x*zoom),round((height-480*zoom)/2+y*zoom))
    # Allow the compositor and animated UI to settle after navigating.
    time.sleep(.65)
    require(soak.ping(hwnd,proc) is not None,"no response after pointer input")


def close_own(hwnd,proc):
    soak.ensure_owner(hwnd,proc)
    soak.checked(soak.post(hwnd,0x10,0,0))
    require(soak.wait(proc.process,12000)==0,"window did not exit")
    result=w.DWORD()
    soak.checked(soak.get_code(proc.process,c.byref(result)))
    require(result.value==0,"unexpected exit")


def run(exe,dest,sha):
    require(exe.is_file() and not exe.is_symlink() and soak.checksum(exe)==sha,"wrong simulator")
    dest.mkdir(exist_ok=False,parents=True)
    private=dest/"DeskPet-Simulator.exe"
    shutil.copyfile(exe,private)
    require(soak.checksum(private)==sha,"copied hash")
    home=dest/"temporary-profile"
    home.mkdir()
    state={"started":soak.now(),"sha256":sha,"private_desktop":True,"mock_audio":True,
           "host_monitor_changes":0,"sizes":[],"ready":False}
    with soak.isolated(private,home) as (desk,proc):
        hwnd,iw,ih=stable(desk,proc)
        time.sleep(.28)
        hwnd,iw,ih=stable(desk,proc)
        mon=Monitor()
        mon.size=c.sizeof(mon)
        soak.checked(get_monitor(soak.checked(monitor_for(hwnd,2)),c.byref(mon)))
        screen=size(mon.bounds)
        state.update(initial=[iw,ih],screen=screen,dpi=get_dpi(hwnd))
        # A narrow Windows desktop can clamp a window even on a separate desktop.
        # Check advertised client sizes here. The ARM64 KMS tests and the
        # renderer independently verify the two 5120-pixel outputs.
        compact=screen[0]<1620 or screen[1]<965
        state["test_profile"]="compact" if compact else "wide"
        if compact:
            require(screen[0]>=976 and screen[1]>=665 and state["dpi"]==96,
                    "compact test requires a 96 dpi desktop of at least 976x665")
            choices=[(800,480),(960,540),(800,600),(960,640),(640,480),
                     (480,800),(600,800),(800,1280),(720,1280),(800,480)]
            sizes=[(x,y) for x,y in choices if x+16<=screen[0] and y+65<=screen[1]]
            selected=(960,540)
            preset=(540,235)
        else:
            sizes=[(800,480),(1024,600),(1280,720),(1024,768),(1366,768),(1600,900),
                   (1920,1080),(5120,1440),(1440,5120),(5120,1728),
                   (480,800),(640,480),(1127,677),(1280,720)]
            selected=(1024,600)
            preset=(248,296)
        for x,y in sizes:
            soak.ensure_owner(hwnd,proc)
            rect=w.RECT()
            cr=w.RECT()
            soak.checked(get_rect(hwnd,c.byref(rect)))
            soak.checked(soak.client(hwnd,c.byref(cr)))
            cw,ch=size(cr)
            ow,oh=size(rect)
            # SWP_NOMOVE, NOZORDER, NOACTIVATE, NOOWNERZORDER.
            soak.checked(position(hwnd,None,0,0,x+ow-cw,y+oh-ch,0x0216))
            stable(desk,proc,(x,y))
            state["sizes"].append([x,y])
            print("CLIENT",x,y,flush=True)
        key(hwnd,proc,0x7a,0x57)
        stable(desk,proc,screen)
        state["borderless"]=True
        print("F11",screen,flush=True)
        key(hwnd,proc,0x1b,0x01)
        stable(desk,proc,sizes[-1])
        state["restored"]=True
        # Inactive desktop events target only the known window. A margin
        # must not reach the button. Then actually submit offline setup.
        settings=home/"settings.json"
        click(hwnd,proc,0,335 if compact else 503)
        time.sleep(.35)
        require(not settings.exists() or not json.loads(settings.read_bytes())["setup"],"invalid click")
        click(hwnd,proc,547 if compact else 860,335 if compact else 503)
        end=time.monotonic()+6
        while time.monotonic()<end:
            if settings.exists() and json.loads(settings.read_bytes())["setup"]:break
            time.sleep(.05)
        require(settings.exists() and json.loads(settings.read_bytes())["setup"],"setup was not submitted")
        state["offline_hit"]=True
        time.sleep(1)
        # Settings in Dock, Display & Sound, size list, chosen supported mode.
        for point in [(605,412),(102,267),(678,169),preset]:
            logical_click(hwnd,proc,sizes[-1],point)
        stable(desk,proc,selected)
        require(json.loads(settings.read_bytes())["display"]["displayMode"]=="%dx%d"%selected,
                "window size picker did not persist")
        state["picker_changed"]=True
        # Reapply the already-selected mode after leaving a temporary
        # full-screen session and resizing the window by hand.
        rect=w.RECT()
        soak.checked(get_rect(hwnd,c.byref(rect)))
        ow,oh=size(rect)
        dx,dy=(-90,-18) if compact else (103,77)
        other=(selected[0]+dx,selected[1]+dy)
        soak.checked(position(hwnd,None,0,0,ow+dx,oh+dy,0x0216))
        stable(desk,proc,other)
        for point in [(678,169),preset]:
            logical_click(hwnd,proc,other,point)
        stable(desk,proc,selected)
        state["preset_reapplied"]=True
        # Grade aspect switches by the resulting Win32 client pixels and
        # durable resolution, independently of the menu's selected label.
        state["aspect_switches"]=[]
        prev=selected
        for ratio,selection,expected in [
            ("16:9",(540,174),(960,540)),
            ("4:3",(248,174),(800,600)),
            ("16:10",(540,235),(1280,800)),
            ("auto",(248,113),(round(800*state["dpi"]/96),round(480*state["dpi"]/96))),
        ]:
            if compact and ratio=="16:10":
                continue
            if ratio=="auto" and state["dpi"]!=96:
                break
            s=min(prev[0]/800,prev[1]/480)
            px=min(int((prev[0]/s-800)/2+.0001),180)
            py=min(int((prev[1]/s-480)/2+.0001),476)
            logical_click(hwnd,proc,prev,(680+px,110-py))
            logical_click(hwnd,proc,prev,selection)
            stable(desk,proc,expected)
            pref=json.loads(settings.read_bytes())["display"]["displayMode"]
            require(pref==("auto" if ratio=="auto" else "%dx%d"%expected),"ratio mismatch")
            state["aspect_switches"].append({"ratio":ratio,"mode":pref,"client":list(expected)})
            print("ASPECT",ratio,expected,flush=True)
            prev=expected
        logical_click(hwnd,proc,prev,(680,169))
        logical_click(hwnd,proc,prev,preset)
        stable(desk,proc,selected)
        mem=soak.measure(proc.process)
        state["working_bytes"]=mem["working_bytes"]
        state["handles"]=mem["handles"]
        close_own(hwnd,proc)
    # Test a cold start with a mode in the isolated preferences file.
    config=json.loads(settings.read_bytes())
    require(state.get("picker_changed"),"screen selection was not exercised")
    with soak.isolated(private,home) as (desk,proc):
        hwnd,x,y=stable(desk,proc,selected)
        state["restored_preferences"]=[x,y]
        close_own(hwnd,proc)
    state["launch_sizes"]=[]
    for expected in [(1127,677),(480,800),screen]:
        if expected!=screen and (expected[0]+16>screen[0] or expected[1]+65>screen[1]):
            continue
        if expected[0]>5120 or expected[1]>5120 or expected[0]*expected[1]>4096*2160:
            continue
        with soak.isolated(private,home,window_size="%dx%d"%expected) as (desk,proc):
            hwnd,x,y=stable(desk,proc,expected)
            soak.checked(get_monitor(soak.checked(monitor_for(hwnd,2)),c.byref(mon)))
            require(size(mon.bounds)==screen,"monitor bounds changed")
            state["launch_sizes"].append([x,y])
            close_own(hwnd,proc)
    require(json.loads(settings.read_bytes())["display"]==config["display"],
            "launch override leaked into preferences")
    state.update(finished=soak.now(),ready=True,exit_codes=[0]*(2+len(state["launch_sizes"])))
    soak.save(dest/"report.json",state)
    print(json.dumps(state),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--exe",required=True,type=Path)
    parser.add_argument("--sha256",required=True)
    parser.add_argument("--out",required=True,type=Path)
    a=parser.parse_args()
    old=soak.checked(dpi_context(-4))
    try:run(a.exe.absolute(),a.out.absolute(),a.sha256.lower())
    finally:dpi_context(old)
