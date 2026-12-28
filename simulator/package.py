#!/usr/bin/env python3
"""Package only Qt Widgets, its platform plugins and the local Python runtime."""
from __future__ import annotations
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import urllib.request
from zipfile import ZipFile,ZIP_DEFLATED,ZipInfo

HERE=Path(__file__).resolve().parent
ROOT=HERE.parent
FILENAME="python-3.14.11-embed-amd64.zip"
PYTHON={"name":FILENAME,"url":"https://www.python.org/ftp/python/3.14.11/"+FILENAME,
        "sha256":"52b9775fe08eb7344068fb2ea161482cd78fdccbbe921603271cd60aaaec5964"}
QT_FILES={"QtCore.pyd","QtGui.pyd","QtWidgets.pyd","QtSvg.pyd","Qt6Core.dll","Qt6Gui.dll",
          "Qt6Widgets.dll","Qt6Svg.dll","pyside6.abi3.dll","Shiboken.pyd","shiboken6.abi3.dll",
          "__init__.py","_config.py","_git_pyside_version.py","_git_shiboken_module_version.py",
          "msvcp140.dll","msvcp140_1.dll","msvcp140_2.dll","msvcp140_codecvt_ids.dll",
          "vcruntime140.dll","vcruntime140_1.dll","concrt140.dll"}
PLUGINS={"platforms/qwindows.dll","platforms/qoffscreen.dll","imageformats/qjpeg.dll",
         "imageformats/qsvg.dll","iconengines/qsvgicon.dll","styles/qmodernwindowsstyle.dll"}


def source(entry,cache):
    path=cache/entry["name"]
    if not path.exists():
        with urllib.request.urlopen(entry["url"],timeout=90) as r:
            blob=r.read(110<<20)
    else:
        blob=path.read_bytes()
    if hashlib.sha256(blob).hexdigest()!=entry["sha256"]:
        raise ValueError("Input hash failed "+path.name)
    return ZipFile(io.BytesIO(blob))


def compile_launcher():
    if os.name!="nt":
        raise RuntimeError("Use Windows with Visual Studio 2022 C++ Build Tools")
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run(["cmd.exe","/d","/c","compile.cmd",temp],cwd=HERE,check=True)
        return (Path(temp)/"DeskPet-Simulator.exe").read_bytes()


def build(dest,cache,launcher=None):
    files={}
    with source(PYTHON,cache) as z:
        for name in z.namelist():
            if name!=Path(name).name:raise ValueError(name)
            files["runtime/"+name]=z.read(name)
    files["runtime/python314._pth"]=b"python314.zip\r\n.\r\n..\r\n"
    for entry in json.loads((HERE/"qt-windows-lock.json").read_text(encoding="utf8")):
        with source(entry,cache) as z:
            for name in z.namelist():
                module,_,rel=name.partition("/")
                use=(module in ("PySide6","shiboken6") and rel in QT_FILES
                     or module=="PySide6" and rel.startswith("plugins/") and rel[8:] in PLUGINS)
                if use:
                    files[name]=z.read(name)
                elif module.endswith(".dist-info") and (rel=="METADATA" or rel.startswith("licenses/")):
                    files["licenses/"+module+"/"+rel]=z.read(name)
    for path in ("runtime/LICENSE.txt","PySide6/Qt6Widgets.dll","PySide6/plugins/platforms/qwindows.dll",
                 "shiboken6/Shiboken.pyd","PySide6/QtSvg.pyd"):
        if path not in files:raise ValueError(path)
    for sub in ("deskpet","vendor"):
        for f in (ROOT/sub).rglob("*"):
            if f.is_symlink() or not f.is_file() or "__pycache__" in f.parts:continue
            if not (f.suffix in {".py",".svg",".png",".txt"} or f.name=="websockets-17.1.zip"):
                raise ValueError(f"Unexpected runtime file {f.name}")
            files[f.relative_to(ROOT).as_posix()]=f.read_bytes()
    files["README.md"]=(HERE/"README.md").read_bytes()
    files["NOTICE.md"]=(ROOT/"NOTICE.md").read_bytes()
    files["DeskPet-Simulator.exe"]=launcher.read_bytes() if launcher else compile_launcher()
    dest.mkdir(parents=True,exist_ok=True)
    archive=dest/"DeskPet-Simulator.zip"
    if (dest/"DeskPet-Simulator").exists():
        raise FileExistsError("Use a new build folder")
    with ZipFile(archive,"x") as z:
        for name,content in sorted(files.items()):
            info=ZipInfo("DeskPet-Simulator/"+name,(2026,12,28,0,0,0))
            z.writestr(info,content,compress_type=ZIP_DEFLATED,compresslevel=6)
    with ZipFile(archive) as z:
        if z.testzip():raise ValueError("Archive CRC")
        for n,contents in files.items():
            if contents!=z.read("DeskPet-Simulator/"+n):raise ValueError(n)
        z.extractall(dest)
    print(archive.name,archive.stat().st_size,len(files),hashlib.sha256(archive.read_bytes()).hexdigest())


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--cache",type=Path,default=Path.cwd())
    p.add_argument("--launcher",type=Path)
    a=p.parse_args()
    build(a.output,a.cache,a.launcher)
