"""Cross-check the built packages against each other and the release index."""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import tarfile
import zipfile


def require(ok,msg):
    if not ok:
        raise ValueError(msg)


def safe(name):
    p=PurePosixPath(name)
    require(not p.is_absolute() and ".." not in p.parts and "\\" not in name and ":" not in name,
            "Unsafe archive or checksum path")
    require(not any(x.startswith(".") or x=="__pycache__" for x in p.parts),"Hidden file")
    return p


def filehash(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def run(root, strict=False):
    root=Path(root).resolve()
    index={}
    for row in (root/"SHA256SUMS").read_text(encoding="utf8").splitlines():
        sha,name=row.split("  ",1)
        require(re.fullmatch("[a-f0-9]{64}",sha) and name not in index,"Invalid SHA index")
        p=root/safe(name)
        require(not p.is_symlink() and p.resolve().is_relative_to(root) and p.is_file(),"Missing "+name)
        require(filehash(p)==sha,"Changed "+name)
        index[name]=sha
    if strict:
        extra=[f for f in root.rglob("*") if f.is_file() and f.relative_to(root).as_posix() not in index and f.name!="SHA256SUMS"]
        require(not extra,"Untracked files in pristine distribution")
    print("Verified file hashes",len(index))
    n="DeskPet-OS-1.0"
    img=n+"-arm64.img.xz"
    manifest=json.loads((root/(n+".rpi-imager-manifest")).read_text(encoding="utf8"))
    os_entry,=manifest["os_list"]
    require(os_entry["image_download_sha256"]==index[img] and
            os_entry["image_download_size"]==(root/img).stat().st_size and
            os_entry["extract_size"]==4831838208 and
            os_entry["url"].endswith("/"+img) and os_entry["devices"]==["pi5-64bit"] and
            os_entry["init_format"]=="cloudinit-rpi","Imager entry mismatch")
    require((root/(img+".sha256")).read_text().strip()==index[img]+"  "+img,"Mismatched sidecar")
    components={}
    sensitive=re.compile(rb"(?i)(?:sk-proj-|sk-svcacct-|tvly-(?:dev|prod)-)[A-Za-z0-9_-]{16,}|"
                         rb"AKIA[A-Z0-9]{16}|-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----\r?\n[A-Za-z0-9+/]{32,}|"
                         rb"(?:[a-z]:[\\/]+users[\\/]+[^\\/ ]+[\\/]|/mnt/[a-z]/Users/)")
    def content(name,data):
        part=safe(name)
        require(part.name not in ("device.keys","settings.json","entry.html","credentials","process.lock")
                and not any(x in name.lower() for x in (".sqlite3",".env.",".wav",".pem",".avif",".pfx")),
                "State in package "+name)
        if not name.startswith("runtime/"):
            require(not sensitive.search(data),"Inspect sensitive material "+name)
        return hashlib.sha256(data).hexdigest()
    for stem in (n+"-source",n+"-builder","DeskPet-Simulator"):
        records={}
        with zipfile.ZipFile(root/(stem+".zip")) as z:
            require(z.testzip() is None,"ZIP CRC failure")
            for item in z.infolist():
                require(item.filename.startswith(stem+"/"),"Archive root")
                name=item.filename.split("/",1)[1]
                require(name not in records and not item.is_dir(),"Duplicate or directory")
                records[name]=content(name,z.read(item))
                if stem!=n+"-source":
                    require(records[name]==index[stem+"/"+name],"Folder differs from ZIP "+name)
        components[stem]=records
    stem=n+"-install"
    records={}
    with tarfile.open(root/(stem+".tar.gz"),"r:gz") as t:
        for item in t:
            require(item.name.startswith(stem+"/") and item.isreg(),"Invalid tar entry")
            name=item.name.split("/",1)[1]
            require(name not in records,"Duplicate tar entry")
            records[name]=content(name,t.extractfile(item).read())
            require(records[name]==index[stem+"/"+name],"Folder differs from tar "+name)
    components[stem]=records
    print("Verified archive members",{k:len(v) for k,v in components.items()})
    reference=components[n+"-source"]
    for k in ("deskpet/","vendor/","install/"):
        expected={p:v for p,v in reference.items() if p.startswith(k)}
        for component,items in components.items():
            if k=="install/" and component=="DeskPet-Simulator":
                continue
            require(expected and {p:v for p,v in items.items() if p.startswith(k)}==expected,
                    "Payload mismatch "+component+" "+k)
    print("App and vendor files match in all four distributions")
    for name in [*root.glob("*.md"),*(root/"docs").glob("*.md")]:
        for href in re.findall(r"\]\(([^)]+)\)",name.read_text(encoding="utf8")):
            if not href.startswith(("http://","https://","#","mailto:")):
                require((name.parent/href.split("#")[0]).is_file(),"Broken link "+href)
    b=root/(n+"-builder")/"builder"
    lock=json.loads((b/"lock.json").read_text())
    for spec in [lock["image"],*lock["packages"]]:
        require(index[n+"-builder/cache/"+spec["name"]]==spec["sha256"],"Input cache mismatch")
    for spec in json.loads((b/"host-noble.json").read_text()):
        require(index[n+"-builder/cache/host-noble/"+spec["name"]]==spec["sha256"],"Host input mismatch")
    print("PASS local links, payloads, path and credential-pattern scan, image and pinned inputs")


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory")
    p.add_argument("--strict",action="store_true",help="Require no additional files, including those added after delivery")
    args=p.parse_args()
    run(args.directory,args.strict)
