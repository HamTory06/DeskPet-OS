"""DeskPet OS entry point. Default is the standalone native PC simulator."""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import signal
import sys

from . import Problem
from .app import DeskPet
from .ipc import NativeService, Direct, Client
from .settings import private_dir


def lock_device(home):
    path=home/"process.lock"
    if path.is_symlink():
        raise Problem("수첩 잠금 파일을 확인해 주세요.")
    file=path.open("a+b")
    try:
        if os.name=="nt":
            import msvcrt
            file.seek(0)
            msvcrt.locking(file.fileno(),msvcrt.LK_NBLCK,1)
        else:
            import fcntl
            fcntl.flock(file,fcntl.LOCK_EX|fcntl.LOCK_NB)
    except OSError:
        file.close()
        raise Problem("이미 이 수첩으로 실행 중인 모모가 있어요.") from None
    return file


def main():
    parser=argparse.ArgumentParser(description="DeskPet OS 1.0 · Momo")
    mode=parser.add_mutually_exclusive_group()
    mode.add_argument("--service",action="store_true",help="Pi assistant service")
    mode.add_argument("--panel",action="store_true",help="Pi native Wayland panel")
    parser.add_argument("--home",type=Path,help="Separate profile for the PC simulator")
    parser.add_argument("--mock-audio",action="store_true",help="Use silent test devices on the PC")
    a=parser.parse_args()
    if (a.panel or a.service) and (not sys.platform.startswith("linux") or os.geteuid()==0 or a.home or a.mock_audio):
        raise Problem("장치 서비스는 전용 계정으로만 시작할 수 있어요.")
    if os.name!="nt":
        os.umask(0o077)
    if a.panel:
        from .native_main import run
        return run(Client(),simulator=False)
    home=(Path("/var/lib/deskpet") if a.service else
          a.home or Path(os.environ.get("LOCALAPPDATA",Path.home()/".local"/"share"))/"DeskPet-Simulator")
    private_dir(home)
    with lock_device(home):
        app=DeskPet(home,simulator=not a.service)
        try:
            app.start()
            if not a.service:
                from .native_main import run
                return run(Direct(app),simulator=True,mock_audio=a.mock_audio)
            service=NativeService(app)
            signal.signal(signal.SIGTERM,lambda *_:service.close())
            signal.signal(signal.SIGINT,lambda *_:service.close())
            service.serve()
            return 0
        finally:
            app.close()


if __name__=="__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:
        msg=(str(exc) if isinstance(exc,Problem)
             else "모모를 시작하지 못했어요. 설치 파일과 사용자 폴더를 확인해 주세요. · "+type(exc).__name__)
        if os.name=="nt" and not sys.stderr:
            import ctypes
            ctypes.windll.user32.MessageBoxW(None,msg,"DeskPet OS 1.0",0x10)
        else:
            print(msg,file=sys.stderr,flush=True)
        raise SystemExit(1)
