"""Check native OpenBot pairing on a private test desktop and an isolated loopback graph."""
import argparse
import ctypes
import json
from pathlib import Path
import secrets
import shutil
import sys
import tempfile
import time

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"windows_qa"))
import resize
import soak
import run


def test(a):
    run.check(a.out.is_absolute() and not a.out.exists(),"use a new output path")
    run.check(soak.checksum(a.simulator)==a.sha256.lower(),"unexpected simulator")
    a.out.mkdir(parents=True)
    profile=a.out/"test-home"
    app=a.out/"DeskPet-Simulator.exe"
    shutil.copyfile(a.simulator,app)
    run.check(soak.checksum(app)==a.sha256.lower(),"simulator copy")
    # Keep all private data in a temporary folder. The real user profile,
    # keyboard, mouse and display are never activated, inspected or changed.
    info={"simulatorSha256":a.sha256.lower(),"workerSha256":run.digest(a.worker),"privateDesktop":True,
          "mockAudio":True,"modelCalls":0,"status":"starting"}
    with tempfile.TemporaryDirectory(dir=a.out,prefix="empty-") as t:
        temp=Path(t)
        profile=temp/"profile"
        profile.mkdir()
        token=secrets.token_urlsafe(32)
        engine_port=run.available(4215)
        env=run.clean(temp)
        with run.model_backend(a,env,temp,token,info) as (port,model),run.engine(a,env,temp,token,port,model,engine_port):
            soak.save(profile/"settings.json",{"setup":False,"config":{"language":"ko","mic":False,"share":False,"camera":False,"audio":False}})
            (profile/"openbot.token").write_text(token,encoding="ascii")
            protected=profile/"connections.bin"
            first, second = ((960,540), (800,600)) if a.compact else ((1280,720), (1024,768))
            with soak.isolated(app,profile,window_size="%dx%d"%first) as (desk,proc):
                hwnd,x,y=resize.stable(desk,proc,first)
                time.sleep(.6)
                def touch(u,v):
                    resize.logical_click(hwnd,proc,(x,y),(u,v))
                touch(547,335)
                touch(605,412)
                touch(704,105)
                touch(246,350)
                touch(697,314)
                touch(342,433)
                time.sleep(.45)
                touch(674,420)
                touch(640,433)
                time.sleep(.35)
                touch(518,390)
                run.check(not protected.exists(),"cancel changed credentials")
                info["denialLeftProfilesUntouched"]=True
                touch(640,433)
                time.sleep(.35)
                touch(650,390)
                for _ in range(60):
                    if protected.is_file():break
                    time.sleep(.05)
                run.check(protected.is_file(),"missing accepted connection")
                run.check(token.encode() not in protected.read_bytes(),"unencrypted pairing material")
                cfg=json.loads((profile/"settings.json").read_bytes())
                run.check(cfg["config"]["share"] is False and cfg["config"]["mic"] is False,"consent reset")
                info.update(applied=True,mic=False,share=False,client=[x,y])
                resize.close_own(hwnd,proc)
            # Restart in the same synthetic home, using an independent window size.
            with soak.isolated(app,profile,window_size="%dx%d"%second) as (desk,proc):
                hwnd,x,y=resize.stable(desk,proc,second)
                time.sleep(.6)
                info.update(reopened=[x,y],sameProfile=True)
                resize.close_own(hwnd,proc)
            run.check(not info["calls"],"configuration requested inference")
        run.check(not info["errors"],"model service error")
    info.update(status="passed",exitCodes=[0,0])
    soak.save(a.out/"openbot-windows.json",info)
    print(json.dumps(info),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser()
    for key in ("node","worker","simulator","out"):
        p.add_argument("--"+key,type=lambda x:Path(x).absolute(),required=True)
    p.add_argument("--sha256",required=True)
    p.add_argument("--compact",action="store_true",help="Use 960x540 and 800x600 on a narrow desktop")
    a=p.parse_args()
    a.llama=None
    previous=soak.checked(resize.dpi_context(-4))
    try:test(a)
    finally:resize.dpi_context(previous)
