#!/usr/bin/env python3
"""Assemble reviewed deliverables outside the source directory, without publishing."""
import argparse
import gzip
import hashlib
import io
from pathlib import Path
import re
import tarfile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

SRC=Path(__file__).resolve().parents[1]
NAME="DeskPet-OS-1.0"
GROUPS=("builder","install","rust","tests","hardware","experiments","docs","evidence","vm-viewer","openbot")
MANUALS=("NATIVE.md","README.md","ARCHITECTURE.md","TEST_REPORT.md","NOTICE.md","CONTRACT.md","PLAN.md","PROGRESS.md")
ASSETS=(NAME+"-notices.zip",NAME+"-sources-debian.zip",NAME+"-sources-pi-ubuntu.zip",
        NAME+"-source.zip",NAME+"-install.tar.gz",NAME+"-builder.zip",NAME+"-builder-offline.zip",
        NAME+"-arm64.img.xz",NAME+"-arm64.img.xz.sha256",NAME+".rpi-imager-manifest",
        "DeskPet-Simulator.zip","DeskPet-VM-Windows.zip","New-LocalManifest.ps1","Verify-Release.ps1",
        "DeskPet-OpenBot-1.0-win-x64.zip","DeskPet-OpenBot-1.0-linux-arm64.tar.xz","DeskPet-Model-1.0-linux-arm64.tar.gz")
SUFFIXES={".py",".sh",".md",".cpp",".rc",".ico",".cs",".target",".csv",".json",".jsonl",".txt",
          ".png",".svg",".cmd",".ps1",".service",".socket",".script",".plymouth",".log",".conf",
          ".example",".dockerignore",".rs",".toml",".lock",".sql",".mjs",".ts",".yaml",".yml"}
SENSITIVE=re.compile(rb"(?i)(?:sk-proj-|sk-svcacct-|tvly-(?:dev|prod)-|github_pat_)[a-z0-9_-]{16,}|"
                     rb"-----BEGIN (?:RSA |OPENSSH |EC |ENCRYPTED )?PRIVATE KEY-----\r?\n[A-Za-z0-9+/]{32,}|"
                     rb"AKIA[A-Z0-9]{16}|[A-Z]:\\Users\\[^\\/]+\\(?:AppData|Documents|\.cargo|\.codex)")
BINARIES=("momo","deskpet-admin","deskpet-control","deskpet-update")


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def check(f,limit=5_000_000):
    if not f.is_file() or f.is_symlink() or f.stat().st_size>limit or SENSITIVE.search(f.read_bytes()):
        raise ValueError("Check source, symlink, sensitive pattern or size: "+f.name)
    return f


def inventory(groups):
    files={}
    for group in groups:
        for path in (SRC/group).rglob("*"):
            rel=path.relative_to(SRC)
            if any((k.startswith(".") and k!=".gitattributes") or k in ("target","scratch","dist","__pycache__","cache","packages","node_modules")
                   or k.startswith("candidate-") for k in rel.parts):
                continue
            if path.is_symlink():
                raise ValueError("Source links not allowed: "+str(rel))
            if not path.is_file():
                continue
            if path.suffix not in SUFFIXES and path.name not in ("Dockerfile","init","guest-init","viewer-qa","LICENSE",".gitattributes","momo-code","momo-setup","momo-start"):
                raise ValueError("Review input: "+str(rel))
            files[rel.as_posix()]=check(path)
    return files


def put(path,data):
    if path.is_symlink() or path.exists() and not path.is_file():
        raise ValueError("Unexpected destination")
    path.parent.mkdir(parents=True,exist_ok=True)
    if path.exists() and path.read_bytes()==data:
        return
    tmp=path.with_name(path.name+".new")
    with tmp.open("xb") as f:
        f.write(data)
    tmp.replace(path)


def native_binary(f):
    check(f,140_000_000)
    head=f.read_bytes()[:20]
    if head[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(head[18:20],"little")!=183:
        raise ValueError("Expected an ARM64 ELF: "+f.name)
    return f


def executable(n):
    return (n.endswith((".sh",".exe","/guest-init","/viewer-qa","/momo-code","/momo-setup","/momo-start")) or n in ("builder/init","fixtures/next-momo")
            or n in tuple("payload/"+x for x in BINARIES))


def source_zip(label,files):
    memory=io.BytesIO()
    with ZipFile(memory,"w") as z:
        for n,src in sorted(files.items()):
            i=ZipInfo(label+"/"+n,(2026,12,28,0,0,0))
            i.create_system=3
            i.external_attr=(0o100755 if executable(n) else 0o100644)<<16
            z.writestr(i,src.read_bytes(),compress_type=ZIP_DEFLATED,compresslevel=7)
    with ZipFile(memory) as z:
        for n,src in files.items():
            if z.read(label+"/"+n)!=src.read_bytes():raise ValueError(n)
    return memory.getvalue()


def package_tar(label,files):
    mem=io.BytesIO()
    with gzip.GzipFile(fileobj=mem,mode="wb",mtime=0,compresslevel=7) as gz:
        with tarfile.open(fileobj=gz,mode="w",format=tarfile.GNU_FORMAT) as t:
            for n,src in sorted(files.items()):
                h=tarfile.TarInfo(label+"/"+n)
                h.mode=0o755 if executable(n) else 0o644
                h.size=src.stat().st_size
                h.mtime=1798416000
                with src.open("rb") as f:t.addfile(h,f)
    mem.seek(0)
    with tarfile.open(mode="r:gz",fileobj=mem) as t:
        for n,src in files.items():
            if t.extractfile(label+"/"+n).read()!=src.read_bytes():raise ValueError(n)
    return mem.getvalue()


def bundle(dest):
    common=inventory(("install","payload/licenses"))
    common.update({"payload/"+n:native_binary(SRC/"payload"/n) for n in BINARIES})
    common["payload/VERSION"]=check(SRC/"payload/VERSION")
    if common["payload/VERSION"].read_text().strip()!="1.0.3":raise ValueError("Version mismatch")
    common["NOTICE.md"]=check(SRC/"NOTICE.md")
    common["docs/OTA.md"]=check(SRC/"docs/OTA.md")
    common["docs/OPENBOT.md"]=check(SRC/"docs/OPENBOT.md")
    install={**common,"README.md":SRC/"install/README.md"}
    builder={**common,**inventory(("builder",)),"README.md":SRC/"builder/README.md",
             "fixtures/next-momo":native_binary(SRC/"fixtures/next-momo")}
    for suffix,files in (("-install",install),("-builder",builder)):
        for rel,path in files.items():
            put(dest/(NAME+suffix)/rel,path.read_bytes())
    put(dest/(NAME+"-install.tar.gz"),package_tar(NAME+"-install",install))
    put(dest/(NAME+"-builder.zip"),source_zip(NAME+"-builder",builder))
    for helper in ("Verify-Release.ps1","New-LocalManifest.ps1"):
        put(dest/helper,(SRC/"builder"/helper).read_bytes())
    print("Installer",len(install),"builder",len(builder),"files before cache")


def docs_and_source(dest):
    files=inventory(GROUPS)
    files.update({name:check(SRC/name) for name in (*MANUALS,".gitattributes",".gitignore")})
    for name,p in files.items():
        put(dest/name,p.read_bytes())
    put(dest/(NAME+"-source.zip"),source_zip(NAME+"-source",files))
    print("Source ZIP checked against",len(files),"source inputs")
    simroot=dest/"DeskPet-Simulator"
    exe=check(simroot/"DeskPet-Simulator.exe",140_000_000)
    if exe.read_bytes()[:2]!=b"MZ":raise ValueError("The Windows build is missing")
    sim={"DeskPet-Simulator.exe":exe,"README.md":check(SRC/"docs/SIMULATOR.md")}
    sim["OPENBOT.md"]=check(SRC/"docs/OPENBOT.md")
    sim.update({n.removeprefix("payload/"):p for n,p in inventory(("payload/licenses",)).items()})
    for rel,path in sim.items():
        put(simroot/rel,path.read_bytes())
    put(dest/"DeskPet-Simulator.zip",source_zip("DeskPet-Simulator",sim))
    print("Simulator ZIP verified")


def release_hashes(dest):
    for name in (*ASSETS,*MANUALS):
        if not (dest/name).is_file() or not (dest/name).stat().st_size:
            raise ValueError("Missing "+name)
    put(dest/"SHA256SUMS","".join(digest(dest/n)+"  "+n+"\n" for n in sorted(ASSETS)).encode())
    paths=[]
    for p in dest.rglob("*"):
        rel=p.relative_to(dest).as_posix()
        if p.is_symlink():raise ValueError("Unexpected link "+rel)
        if not p.is_file() or rel=="LOCAL-SHA256SUMS":continue
        if rel.endswith((".new",".part")) or p.name in {"device.keys","settings.json","credentials","connections.bin","process.lock"} or any(
            k in rel.lower() for k in (".sqlite",".pem","__pycache__",".env","private.key",".wav",".html")):
            raise ValueError("Unexpected runtime artefact "+rel)
        if "\n" in rel or "\r" in rel or "\\" in rel:raise ValueError(rel)
        paths.append((rel,p))
    put(dest/"LOCAL-SHA256SUMS","".join(digest(p)+"  "+rel+"\n" for rel,p in sorted(paths)).encode())
    print("SHA256SUMS",len(ASSETS),"assets and",len(paths),"local files")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage",choices=["bundle","source","hash"])
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    out=args.output.resolve()
    if out.is_relative_to(SRC) or SRC.is_relative_to(out):
        parser.error("Use a dedicated release directory outside source")
    {"bundle":bundle,"source":docs_and_source,"hash":release_hashes}[args.stage](out)
