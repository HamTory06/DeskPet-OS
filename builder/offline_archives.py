#!/usr/bin/env python3
"""Package verified offline tools without acquiring credentials or uploading anything."""
from __future__ import annotations
import argparse
import json
from pathlib import Path
import shutil
from zipfile import ZIP_DEFLATED,ZIP_STORED,ZipFile,ZipInfo
from hashlib import file_digest
from distribute import NAME,digest
import embedded


def payload(folder,metadata,sub=""):
    results={}
    for spec in metadata:
        key=spec["name"]
        if key!=Path(key).name or "/" in key or "\\" in key or ":" in key:
            raise ValueError("Invalid cache name")
        name=sub+key
        file=folder/name
        if file.is_symlink() or file.stat().st_size!=spec["size"] or digest(file)!=spec["sha256"]:
            raise ValueError("Wrong input or digest "+name)
        if name in results:raise ValueError(name)
        results[name]=spec["sha256"]
    return results


def archive(base,stem,entries):
    dest=base/(stem+".zip")
    temp=base/(stem+".zip.new")
    if dest.is_symlink() or temp.exists() or temp.is_symlink():
        raise ValueError("This output is not an ordinary, free staging path")
    with ZipFile(temp,"x") as z:
        for name,h in sorted(entries.items()):
            source=base/name
            if (source.is_symlink() or not source.resolve().is_relative_to(base)
                    or digest(source)!=h or not source.is_file()):
                raise ValueError("Changed input "+name)
            entry=ZipInfo(name,(2026,12,28,0,0,0))
            entry.create_system=3
            executable=name.endswith((".sh",".exe","builder/init","guest-init","viewer-qa"))
            entry.external_attr=(0o100755 if executable else 0o100644)<<16
            entry.compress_type=ZIP_STORED if name.endswith((".deb",".xz",".zip",".gz")) else ZIP_DEFLATED
            with source.open("rb") as f,z.open(entry,"w") as out:
                shutil.copyfileobj(f,out,1<<20)
    with ZipFile(temp) as z:
        if set(z.namelist())!=set(entries) or len(z.namelist())!=len(entries):
            raise ValueError("Unexpected archive structure")
        for key,h in entries.items():
            with z.open(key) as f:
                if file_digest(f,"sha256").hexdigest()!=h:
                    raise ValueError("Archive mismatch "+key)
    if dest.is_file() and digest(dest)==digest(temp):
        temp.unlink()
    elif dest.exists():
        raise FileExistsError("Preserved prior archive and verified .new file for review")
    else:
        temp.replace(dest)
    print(dest.name,len(entries),dest.stat().st_size,digest(dest),flush=True)


def create(folder):
    release=folder.resolve()
    vm=release/"vm-viewer"
    review=json.loads((release/"evidence/vm-host.json").read_text(encoding="utf8"))
    approved={"vm-viewer/"+n:h for n,h in review["scripts"].items()}
    approved["vm-viewer/Start-DeskPet-VM.exe"]=review["launcher"]["sha256"]
    for doc in ("VM.md","AGENT.md","COMMANDS.md","PLANNER.md","MCP.md","OTA.md","OPENBOT.md"):
        approved["docs/"+doc]=digest(release/"docs"/doc)
    approved["evidence/os-catalog.json"]=digest(release/"evidence/os-catalog.json")
    packages=json.loads((vm/"packages.json").read_text(encoding="utf8"))
    approved.update(payload(release,packages,"vm-viewer/packages/"))
    archive(release,"DeskPet-VM-Windows",approved)
    prefix=NAME+"-builder/"
    pinned=release/prefix/"builder"
    lock=json.loads((pinned/"lock.json").read_text(encoding="utf8"))
    files=payload(release,[lock["image"],*lock["packages"]],prefix+"cache/")
    files.update(payload(release,json.loads((pinned/"host-noble.json").read_text(encoding="utf8")),
                         prefix+"cache/host-noble/"))
    for path in embedded.inputs(release/prefix/"cache",inspect=True).values():
        name=prefix+"cache/"+path.name
        files[name]=digest(path)
    with ZipFile(release/(NAME+"-builder.zip")) as z:
        for name in z.namelist():
            if not name.startswith(prefix) or name in files or ".." in Path(name).parts:
                raise ValueError(name)
            with z.open(name) as f:
                files[name]=file_digest(f,"sha256").hexdigest()
    archive(release,NAME+"-builder-offline",files)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output",type=Path,required=True)
    create(p.parse_args().output)
