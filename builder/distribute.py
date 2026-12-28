#!/usr/bin/env python3
"""Bundle only source, evidence and release files. No automatic publication."""
from __future__ import annotations
import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import tarfile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

SRC=Path(__file__).resolve().parents[1]
NAME="DeskPet-OS-1.0"
APP=("deskpet","vendor","install")
BUILDER=(*APP,"builder")
SOURCE=(*BUILDER,"tests","hardware","simulator","experiments","docs","evidence","vm-viewer")
MANUALS=("NATIVE.md","README.md","ARCHITECTURE.md","TEST_REPORT.md","NOTICE.md","CONTRACT.md","PLAN.md","PROGRESS.md")
OK_SUFFIX={".py",".sh",".md",".cpp",".rc",".ico",".cs",".target",".csv",".json",".jsonl",".txt",
           ".png",".svg",".cmd",".ps1",".service",".socket",".script",".plymouth",".log",
           ".conf",".example",".dockerignore"}
SENSITIVE=re.compile(rb"(?i)(?:sk-proj-|sk-svcacct-|tvly-(?:dev|prod)-)[a-z0-9_-]{16,}|"
                     rb"-----BEGIN (?:RSA |OPENSSH |EC |ENCRYPTED )?PRIVATE KEY-----\r?\n[A-Za-z0-9+/]{32,}|"
                     rb"AKIA[A-Z0-9]{16}")


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def inventory(groups):
    selected={}
    for g in groups:
        for f in (SRC/g).rglob("*"):
            if f.is_symlink():
                raise ValueError("Source link outside release policy")
            rel=f.relative_to(SRC)
            if not f.is_file() or any(x.startswith(".") or x=="__pycache__" for x in rel.parts):
                continue
            if (f.suffix not in OK_SUFFIX and f.name not in ("Dockerfile","init","guest-init","viewer-qa")
                    and rel.as_posix()!="vendor/websockets-17.1.zip"):
                raise ValueError("Review unclassified input "+str(rel))
            if f.stat().st_size>4_000_000 or SENSITIVE.search(f.read_bytes()):
                raise ValueError("Review sensitive or oversized input "+str(rel))
            selected[rel.as_posix()]=f
    return selected


def regular(out):
    if out.is_symlink() or out.exists() and not out.is_file():
        raise ValueError("Unexpected output type")
    out.parent.mkdir(parents=True,exist_ok=True)


def put(path,data):
    regular(path)
    if path.exists() and path.read_bytes()==data:
        return
    tmp=path.with_name(path.name+".new")
    with tmp.open("xb") as f:
        f.write(data)
    tmp.replace(path)


def source_zip(label,files):
    memory=io.BytesIO()
    with ZipFile(memory,"w") as z:
        for n,src in sorted(files.items()):
            i=ZipInfo(label+"/"+n,(2026,12,28,0,0,0))
            i.create_system=3
            i.external_attr=(0o100755 if n.endswith(".sh") or n=="builder/init" else 0o100644)<<16
            z.writestr(i,src.read_bytes(),compress_type=ZIP_DEFLATED,compresslevel=7)
    with ZipFile(memory) as z:
        if z.testzip() is not None:
            raise ValueError("Bad ZIP")
        for n,src in files.items():
            if z.read(label+"/"+n)!=src.read_bytes():
                raise ValueError(n)
    return memory.getvalue()


def package_tar(label,files):
    mem=io.BytesIO()
    with gzip.GzipFile(fileobj=mem,mode="wb",mtime=0,compresslevel=7) as gz:
        with tarfile.open(fileobj=gz,mode="w",format=tarfile.GNU_FORMAT) as t:
            for n,src in sorted(files.items()):
                h=tarfile.TarInfo(label+"/"+n)
                h.mode=0o755 if n.endswith(".sh") else 0o644
                h.size=src.stat().st_size
                h.mtime=1798416000
                with src.open("rb") as f:
                    t.addfile(h,f)
    mem.seek(0)
    with tarfile.open(mode="r:gz",fileobj=mem) as t:
        for n,src in files.items():
            if t.extractfile(label+"/"+n).read()!=src.read_bytes():
                raise ValueError(n)
    return mem.getvalue()


def bundle(dest):
    if dest.resolve().is_relative_to(SRC):
        raise ValueError("Choose a separate release directory")
    install={**inventory(APP),"README.md":SRC/"install/README.md",
             "docs/OTA.md":SRC/"docs/OTA.md","NOTICE.md":SRC/"NOTICE.md"}
    builder={**inventory(BUILDER),"README.md":SRC/"builder/README.md","NOTICE.md":SRC/"NOTICE.md"}
    # Keep arm_tests.py executable from the standalone builder as well as the source tree.
    builder.update({name:p for name,p in inventory(("tests",)).items()
                    if name.startswith("tests/test_") or name in ("tests/alsa_loop.py","tests/qt_portable.py")})
    for suffix,files in (("-install",install),("-builder",builder)):
        for rel,path in files.items():
            put(dest/(NAME+suffix)/rel,path.read_bytes())
    put(dest/(NAME+"-install.tar.gz"),package_tar(NAME+"-install",install))
    put(dest/(NAME+"-builder.zip"),source_zip(NAME+"-builder",builder))
    for helper in ("Verify-Release.ps1","New-LocalManifest.ps1"):
        put(dest/helper,(SRC/"builder"/helper).read_bytes())
    print("Installer",len(install),"builder",len(builder),"files before cache")


def docs_and_source(dest):
    files=inventory(SOURCE)
    files.update({name:SRC/name for name in MANUALS})
    for name,p in files.items():
        if name in MANUALS or name.startswith(("docs/","hardware/","evidence/","experiments/","vm-viewer/")):
            if SENSITIVE.search(p.read_bytes()):
                raise ValueError(name)
            data=p.read_bytes()
            if name.startswith("docs/"):
                data=data.replace(b"](../deskpet/",b"](../DeskPet-Simulator/deskpet/")
            if name in MANUALS:
                for sub in ("builder","install"):
                    data=data.replace((sub+"/README.md").encode(),(NAME+"-"+sub+"/README.md").encode())
            put(dest/name,data)
    put(dest/(NAME+"-source.zip"),source_zip(NAME+"-source",files))
    print("Source ZIP checked against",len(files),"source inputs")


def release_hashes(dest):
    for name in (NAME+"-source.zip",NAME+"-install.tar.gz",NAME+"-builder.zip",
                 NAME+"-arm64.img.xz",NAME+".rpi-imager-manifest","DeskPet-Simulator.zip",*MANUALS):
        if not (dest/name).is_file() or not (dest/name).stat().st_size:
            raise ValueError("Missing "+name)
    # Hash the uncompressed folders as well as the standalone packages.
    paths=[]
    for p in dest.rglob("*"):
        rel=p.relative_to(dest).as_posix()
        if p.is_symlink():
            raise ValueError("Unexpected link "+rel)
        if not p.is_file() or rel=="SHA256SUMS":
            continue
        if rel.endswith(".new") or rel.endswith(".part") or p.name in {
               "device.keys","settings.json","credentials","entry.html"} or rel.lower().endswith(
               (".html",".htm",".js",".css",".cjs",".mjs")) or any(
               k in rel.lower() for k in (".sqlite",".pem","__pycache__",".env","private.key")):
            raise ValueError("Unexpected runtime artefact "+rel)
        if "\n" in rel or "\r" in rel or "\\" in rel:
            raise ValueError(rel)
        paths.append((rel,p))
    payload="".join(digest(p)+"  "+rel+"\n" for rel,p in sorted(paths))
    put(dest/"SHA256SUMS",payload.encode())
    print("SHA256SUMS",len(paths),"files")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage",choices=["bundle","source","hash"])
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    out=args.output.resolve()
    if out.is_relative_to(SRC) or SRC.is_relative_to(out):
        parser.error("Use a dedicated release directory outside source")
    {"bundle":bundle,"source":docs_and_source,"hash":release_hashes}[args.stage](out)
