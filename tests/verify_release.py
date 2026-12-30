#!/usr/bin/env python3
"""Check a local Rust release and the downloadable files without executing the payload."""
import argparse
import hashlib
import json
import lzma
from pathlib import Path, PurePosixPath
import re
import struct
import tarfile
import zipfile

N="DeskPet-OS-1.0"
ARM=N+"-arm64.img.xz"
PROGRAMS=("momo","deskpet-admin","deskpet-control","deskpet-update")


def require(ok,issue):
    if not ok:
        raise ValueError(issue)


def safe(name):
    p=PurePosixPath(name)
    require(bool(p.parts) and not p.is_absolute() and ".." not in p.parts and "\\" not in name and ":" not in name
            and p.as_posix()==name and not any((k.startswith(".") and k not in (".gitignore",".gitattributes")) or k=="__pycache__" for k in p.parts), "Unsafe member "+name)
    require(p.name not in ("settings.json","device.keys","connections.bin","process.lock","credentials") and
            not any(k in name.lower() for k in (".sqlite",".pem",".pfx",".env.",".wav",".pcm",".key")),"Personal data "+name)
    return p


def digest(f):
    return hashlib.file_digest(f,"sha256").hexdigest()


def filehash(p):
    with p.open("rb") as stream:
        return digest(stream)


def index(root,filename):
    files={}
    for line in (root/filename).read_text(encoding="utf-8").splitlines():
        h,name=line.split("  ",1)
        path=root/safe(name)
        require(re.fullmatch("[a-f0-9]{64}",h) and name not in files,"Invalid hash row")
        require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(root),"Missing "+name)
        require(h==filehash(path),"Mismatch "+name)
        files[name]=h
    require(files,"Empty index")
    print("Verified",filename,len(files),"files")
    return files


def members(archive,folder=None):
    seen={}
    def add(name,file):
        safe(name)
        if folder:
            require(name.startswith(folder+"/"),"Bad root")
            name=name[len(folder)+1:]
        require(name not in seen,"Duplicate member "+name)
        seen[name]=digest(file)
    if archive.name.endswith((".tar.gz",".tar.xz")):
        with tarfile.open(archive,"r:*") as tar:
            for item in tar:
                require(item.isfile() and not item.islnk() and not item.issym(),"Non-regular tar member")
                add(item.name,tar.extractfile(item))
    else:
        with zipfile.ZipFile(archive) as z:
            for item in z.infolist():
                require((item.external_attr>>16)&0o170000 in (0,0o100000),"Non-regular ZIP member")
                with z.open(item) as file:
                    add(item.filename,file)
    require(seen,"Empty archive "+archive.name)
    print("Verified",archive.name,len(seen),"members")
    return seen


def pinned(specs,actual,prefix=""):
    for spec in specs:
        key=prefix+spec["name"]
        require(actual.get(key)==spec["sha256"],"Package mismatch "+key)


def validate_manifest(root,downloads,expand):
    data=json.loads((root/(N+".rpi-imager-manifest")).read_text(encoding="utf-8"))
    entry,=data["os_list"]
    image=root/ARM
    require(entry["image_download_sha256"]==downloads[ARM] and entry["image_download_size"]==image.stat().st_size and
            entry["extract_size"]==4831838208 and re.fullmatch(r"[a-f0-9]{64}",entry["extract_sha256"]) and
            entry["init_format"]=="cloudinit-rpi" and entry["devices"]==["pi5-64bit"] and entry["url"].endswith("/"+ARM),
            "Invalid Imager manifest")
    require((root/(ARM+".sha256")).read_text(encoding="ascii").strip()==downloads[ARM]+"  "+ARM,"Bad image checksum")
    if expand:
        raw=hashlib.sha256()
        with lzma.open(image) as f:
            mbr=f.read(512)
            require(mbr[510:]==b"\x55\xaa","Invalid boot record")
            for i,(kind,start,sz) in enumerate(((12,16384,1048576),(131,1064960,8372224))):
                item=mbr[446+i*16:462+i*16]
                require(item[4]==kind and struct.unpack_from("<II",item,8)==(start,sz),"Invalid Pi partition")
            raw.update(mbr)
            count=len(mbr)
            while block:=f.read(4<<20):
                count+=len(block)
                require(count<=entry["extract_size"],"Expanded size exceeded")
                raw.update(block)
        require(count==entry["extract_size"] and raw.hexdigest()==entry["extract_sha256"],"XZ verification failed")
        print("Verified XZ, MBR partitions, full expanded SHA-256",raw.hexdigest())
    return entry


def verify_sources(root, downloads):
    """Compare archived source members and legal notices with the published inventory."""
    notices_name=N+"-notices.zip"
    with zipfile.ZipFile(root/notices_name) as notes:
        packages=json.loads(notes.read("notice-map.json"))
        sources=json.loads(notes.read("source-map.json"))
        extra=json.loads(notes.read("built-using.json"))
        manifest=json.loads(notes.read("inventory.json"))
        require(manifest["signedIndexes"]==7 and manifest["sourceCount"]==len(sources)==689, "Source inventory")
        require(len(packages)==861 and sum(r["scope"]=="operating-system" for r in packages)==712,
                "Unexpected installed or build package list")
        needed={(r["source"],r["sourceVersion"]) for r in packages}
        for values in extra.values():
            for value in values:
                needed.update(re.findall(r"([a-z0-9.+-]+) \(= ([^\)]+)\)",value))
        available={(s["name"],s["version"]) for s in sources}
        require(available < needed and needed-available=={("rpi-connect-lite","2.16.0")},
                "Unexpected exceptions to source coverage")
        refs=set()
        for package in packages:
            refs.update([package["copyrightSha256"]] if "copyrightSha256" in package else package["copyrightTexts"])
        for sha in refs:
            with notes.open("copyright/"+sha+".txt") as f:
                require(digest(f)==sha, "Bad license document")
        internal=notes.read("SHA256SUMS").decode("utf8").splitlines()
        require(len(internal)+1==len(notes.namelist()),"Incomplete notices")
        for line in internal:
            sha,name=line.split("  ",1)
            safe(name)
            with notes.open(name) as f:
                require(digest(f)==sha, "Notice archive checksum mismatch")
    objects=set()
    for record in manifest["sourceArchives"]:
        name=record["name"]
        require(name in (N+"-sources-debian.zip", N+"-sources-pi-ubuntu.zip") and
                downloads[name]==record["sha256"], "Wrong source archive")
        inputs={f["member"]:f for s in sources if s["asset"]==name for f in s["files"]}
        with zipfile.ZipFile(root/name) as bundle:
            require(len(bundle.namelist())==len(inputs)+1==record["files"] and
                    set(bundle.namelist())==set(inputs)|{"SHA256SUMS"}, "Unexpected source files")
            totals=bundle.read("SHA256SUMS").decode("utf8").splitlines()
            require(len(totals)==len(inputs) and set(totals)=={v["sha256"]+"  "+k for k,v in inputs.items()},
                    "Source inventory checksum difference")
            for member,item in inputs.items():
                safe(member)
                require(bundle.getinfo(member).file_size==item["size"],"Source file size")
                with bundle.open(member) as f:
                    require(digest(f)==item["sha256"], "Wrong source member")
                objects.add(item["sha256"])
    require(len(objects)==2126,"Unexpected number of distinct source inputs")
    print("Verified",len(sources),"source packages and",len(refs),"distinct copyright records")


def same_files(label, actual, expected):
    """Require every expected byte digest. Additional generated files are checked separately."""
    require(bool(expected), "Empty comparison: "+label)
    for name,value in expected.items():
        require(value and actual.get(name)==value, label+" mismatch: "+name)


def check_agent_access(grants, rules, catalog, sources, version, image, momo, windows):
    """Match model permissions with actual guest receipts and the verified source tree."""
    require(grants["version"] == version and grants["imageSha256"] == image == rules["imageSha256"]
            and grants["momoSha256"] == momo and grants["simulatorSha256"] == windows,
            "Different agent verification build")
    expected = grants["trackedSources"]
    require(len([name for name in expected if name.startswith("rust/")]) == 155
            and {n for n in sources if n.startswith("rust/")} == {n for n in expected if n.startswith("rust/")}
            and {"evidence/os-catalog.json", "evidence/1.0.5/agent/permissions.json",
                 "evidence/1.0.5/agent/work/receipt.json", "evidence/1.0.5/agent/alerts/receipt.json",
                 "tests/agent_qa/owner_cases.json"}.issubset(expected), "Agent proof membership")
    same_files("Agent policy", sources, expected)
    controls = grants["system"]
    owner = set(controls["ownerOnly"])
    require(len(owner) == 36 and len(controls["actions"]) == 35 and len(controls["views"]) == 22
            and len(controls["status"]) == 15, "Agent policy counts")
    require(set(catalog) == {r["language"] for r in rules["checks"]} == {"ko","en","ja","zh-CN"}
            and len(rules["checks"]) == 4, "Language coverage")
    for record in rules["checks"]:
        data = catalog[record["language"]]
        rows = {entry["id"]:entry for entry in data["catalog"]}
        private = {k for k,row in rows.items() if row["permission"] == "local_only"}
        require(len(rows) == len(data["catalog"]) == 116 and owner == private
                and all(rows[k]["available"] is False and not rows[k]["example"] for k in private),
                "Agent policy manual-only inventory")
        require(set(record["refused"]) | set(record["protected"]) == private
                and record["settingsBefore"] == record["settingsAfter"] and not record["userVotes"]
                and not record["inference"], "Guest preference check")
        tools = {t["name"]: t["parameters"]["properties"] for t in data["tools"]}
        actions = tools["os_control"]["action"]["enum"]
        require(actions == controls["actions"] and
                tools["os_status"]["section"]["enum"] == controls["status"] and
                not owner.intersection("os_control."+name for name in actions) and
                not owner.intersection("os_control.open."+target for target in controls["views"]),
                "Agent policy exposes manual action")
        declared = [line for line in tools["os_control"]["value"]["description"].splitlines()
                    if line.startswith("open: ")]
        require(declared == ["open: " + ", ".join(controls["views"])], "Agent screen list")


def verify_lineage(root, downloads, entry, source, builder, installer, sim, viewer, agent):
    """Catch mixed builds even in a downloads-only folder without a local manifest."""
    expected_names={N+s for s in ("-source.zip","-install.tar.gz","-builder.zip","-builder-offline.zip",
                                  "-arm64.img.xz","-arm64.img.xz.sha256",".rpi-imager-manifest")}
    expected_names.update(("DeskPet-Simulator.zip","DeskPet-VM-Windows.zip","New-LocalManifest.ps1",
                           "Verify-Release.ps1","DeskPet-OpenBot-1.0-win-x64.zip",
                           "DeskPet-OpenBot-1.0-linux-arm64.tar.xz","DeskPet-Model-1.0-linux-arm64.tar.gz"))
    expected_names.update(N+suffix for suffix in ("-notices.zip","-sources-debian.zip","-sources-pi-ubuntu.zip"))
    require(set(downloads)==expected_names, "Unexpected release index membership")
    require(entry["name"]=="DeskPet OS 1.0" and entry["description"].startswith("Momo 1.0.5 "),
            "Wrong Imager release")
    prefix=N+"-source/"
    with zipfile.ZipFile(root/(N+"-source.zip")) as package:
        def report(path):
            return json.loads(package.read(prefix+path))
        grants=report("evidence/1.0.5/agent/access.json")
        rules=report("evidence/1.0.5/agent/permissions.json")
        catalog=report("evidence/os-catalog.json")
        public_manifest=report("docs/imager.json")
        public_view=report("evidence/1.0.5/boot/imager-public.json")
        source_check=report("evidence/1.0.5/rebuild/source-verification.json")
        inventories=report("evidence/distribution/all-assets.json")
        native=report("evidence/1.0.5/native-rebuild.json")
        audit=report("evidence/1.0.5/audit-final.json")
        arm_tests=report("evidence/1.0.5/arm-tests.json")
        vm=report("evidence/1.0.5/vm/summary.json")
        launch=report("evidence/vm-host.json")
        client=report("evidence/1.0.5/openbot/openbot-windows.json")
        upstream=report("openbot/engine/upstream.lock.json")
    require(native["version"]==vm["version"]==launch["build"]=="1.0.5", "Different app versions")
    require(entry["extract_sha256"]==vm["rawSha256"]==arm_tests["imageSha256"],
            "Boot checks refer to a different image")
    local=json.loads((root/(N+".rpi-imager-manifest")).read_bytes())
    public_url="https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/"+ARM
    require(public_manifest=={**local,"os_list":[{**entry,"url":public_url}]} and
            public_view["manifestSha256"]==source["docs/imager.json"] and
            public_view["screenshotSha256"]==source["evidence/1.0.5/boot/imager-public.png"] and
            public_view["image"]==downloads[ARM] and public_view["raw"]==entry["extract_sha256"],
            "Different public Imager repository")
    require(source_check["validatorSha256"]==source["tests/verify_package_sources.py"],
            "Different source inventory validator")
    require(len(inventories)==3 and {a["name"] for a in inventories}==
            {N+suffix for suffix in ("-notices.zip","-sources-debian.zip","-sources-pi-ubuntu.zip")},
            "Distribution inventory")
    same_files("Distribution archives",downloads,{a["name"]:a["sha256"] for a in inventories})
    same_files("Verified VM ZIP",downloads,{"DeskPet-VM-Windows.zip":vm["viewerZipSha256"]})
    same_files("Published utilities",downloads,{k:source["builder/"+k] for k in
               ("New-LocalManifest.ps1","Verify-Release.ps1")})
    builds=native["components"]
    same_files("Native inputs",builder,{k:builds[k]["sha256"] for k in
               ["fixtures/next-momo",*("payload/"+name for name in PROGRAMS)]})
    require(builder["payload/momo"]==vm["momoSha256"],"VM used another ARM build")
    same_files("On-card installation",installer,audit["installed_hashes"])
    same_files("Builder sources",builder,{n:h for n,h in source.items() if n.startswith(("builder/","install/"))})
    for name,archive in (("install",installer),("builder",builder)):
        same_files(name+" documentation",archive,{"README.md":source[name+"/README.md"],
                   **{n:source[n] for n in ("NOTICE.md","docs/OTA.md","docs/OPENBOT.md")}})
    exe=builds["dist/DeskPet-Simulator.exe"]["sha256"]
    require(exe==client["simulatorSha256"],"Windows checks refer to a different build")
    check_agent_access(grants,rules,catalog,source,native["version"],entry["extract_sha256"],vm["momoSha256"],exe)
    same_files("Windows simulator",sim,{"DeskPet-Simulator.exe":exe,
               "README.md":source["docs/SIMULATOR.md"],"OPENBOT.md":source["docs/OPENBOT.md"]})
    same_files("VM launcher",viewer,{"vm-viewer/Start-DeskPet-VM.exe":launch["launcher"]["sha256"]})
    same_files("VM inputs",viewer,{"vm-viewer/"+n:h for n,h in launch["scripts"].items()})
    same_files("VM source and manuals",source,{k:h for k,h in viewer.items()
               if not k.startswith("vm-viewer/packages/") and k!="vm-viewer/Start-DeskPet-VM.exe"})
    same_files("OpenBot release",agent,{"server.mjs":client["workerSha256"],
               **{n:source["openbot/engine/"+n] for n in ("config.mjs","launch.mjs","pairing.mjs",
                  "NOTICE.md","START.md","vendor/LICENSE","upstream.lock.json")},
               **{n:source["openbot/engine/launchers/"+n] for n in
                  ("Momo-Code.cmd","Momo-Setup.cmd","Momo-Start.cmd")}})
    same_files("OpenBot upstream lock",source,{"openbot/engine/vendor/"+n:h for n,h in upstream["files"].items()})
    print("Verified matching OS, installer, builder, agent, simulator, VM and source evidence")


def check_links(root):
    for f in [*root.glob("*.md"),*(root/"docs").glob("*.md"),root/"builder/README.md",root/"install/README.md"]:
        for url in re.findall(r"\]\(([^)]+)\)",f.read_text(encoding="utf-8")):
            if url.startswith(("https://","http://","mailto:","#")):continue
            path=(f.parent/url.split("#")[0]).resolve()
            require(path.is_relative_to(root) and path.exists(),f"Broken link {f.name} {url}")


def run(root,strict=False,expand=False,assets_only=False):
    root=Path(root).resolve()
    downloads=index(root,"SHA256SUMS")
    entry=validate_manifest(root,downloads,expand)
    verify_sources(root,downloads)
    source=members(root/(N+"-source.zip"),N+"-source")
    builder=members(root/(N+"-builder.zip"),N+"-builder")
    installer=members(root/(N+"-install.tar.gz"),N+"-install")
    sim=members(root/"DeskPet-Simulator.zip","DeskPet-Simulator")
    viewer=members(root/"DeskPet-VM-Windows.zip")
    offline=members(root/(N+"-builder-offline.zip"),N+"-builder")
    require({k:v for k,v in offline.items() if not k.startswith("cache/")}==builder,"Offline builder differs")
    require("fixtures/next-momo" in builder and "fixtures/next-momo" not in installer,"Unwanted QA firmware")
    for path in ["README.md","TEST_REPORT.md","ARCHITECTURE.md","builder/build.py","install/install.sh",
                 "rust/runtime/src/app/system.rs","tests/verify_release.py","rust/agent/OPENBOT-LICENSE.txt",
                 "openbot/engine/vendor/LICENSE","openbot/engine/server.mjs","openbot/model/bundle.py",
                 "rust/providers/src/openbot/stream.rs","rust/agent/src/openbot.rs","rust/runtime/examples/openbot-check.rs"]:
        require(path in source,"Source incomplete "+path)
    for key in ("runtime","device","providers","planner","update","system","panel","agent"):
        require("rust/"+key+"/Cargo.lock" in source and "rust/"+key+"/Cargo.toml" in source,"Lock not found "+key)
    require(not any(k.startswith(("payload/","fixtures/","vendor/","deskpet/")) or k.endswith((".exe",".dll",".gguf")) for k in source),
            "Generated data in source")
    require("DeskPet-Simulator.exe" in sim and "licenses/THIRD_PARTY.txt" in sim and
            all(k.endswith((".txt",".json",".md",".exe")) for k in sim),"Unexpected simulator content")
    require(all(not k.endswith((".py",".js",".css",".html",".pyd",".dll")) for k in installer),"Unexpected installer runtime")
    for name,h in installer.items():
        if name.startswith(("install/","payload/")):
            require(builder.get(name)==h,"Installer input mismatch "+name)
        if name.startswith("payload/licenses/"):
            require(sim.get(name[8:])==h,"License mismatch "+name)
    with zipfile.ZipFile(root/(N+"-builder.zip")) as z:
        prefix=N+"-builder/"
        for app in PROGRAMS:
            buf=z.read(prefix+"payload/"+app)[:20]
            require(buf[:6]==b"\x7fELF\x02\x01" and int.from_bytes(buf[18:],"little")==183,"Wrong target "+app)
        require(z.read(prefix+"payload/VERSION").strip()==b"1.0.5","Bad version")
        lock=json.loads(z.read(prefix+"builder/lock.json"))
        hosts=json.loads(z.read(prefix+"builder/host-noble.json"))
        pinned([lock["image"],*lock["packages"]],offline,"cache/")
        pinned(hosts,offline,"cache/host-noble/")
        packs={}
        for line in z.read(prefix+"install/embedded-ai.txt").decode("ascii").splitlines():
            h,filename=line.split("  ",1)
            require(offline.get("cache/"+filename)==h==downloads.get(filename),"Unverified embedded component")
            packs[filename]=h
        a="DeskPet-OpenBot-1.0-linux-arm64.tar.xz"
        m="DeskPet-Model-1.0-linux-arm64.tar.gz"
        require(set(packs)=={a,m},"Incomplete engine or model")
        require(len(offline)==len(builder)+1+len(lock["packages"])+len(hosts)+2,"Unexpected builder cache")
        require(sim.get("licenses/OPENBOT-LICENSE.txt")==source["rust/agent/OPENBOT-LICENSE.txt"]==source["openbot/engine/vendor/LICENSE"], "OpenBot notice")
    arm=members(root/a,"DeskPet-OpenBot")
    win=members(root/"DeskPet-OpenBot-1.0-win-x64.zip","DeskPet-OpenBot")
    model=members(root/m,"DeskPet-Model")
    require(all(arm.get(n)==win.get(n) and arm.get(n) for n in ("server.mjs","vendor/LICENSE","upstream.lock.json")),"Agent versions differ")
    require("node" in arm and "node.exe" in win and "llama-server" in model,"Missing local inference runtime")
    require(model.get("Qwen3-0.6B-Q8_0.gguf")=="9465e63a22add5354d9bb4b99e90117043c7124007664907259bd16d043bb031","Model weights")
    require(not any(PurePosixPath(p).name in ("engine.token","openbot.token",".env") for p in [*arm,*win,*model]),"Pre-paired package")
    with zipfile.ZipFile(root/"DeskPet-VM-Windows.zip") as z:
        pkgs=json.loads(z.read("vm-viewer/packages.json"))
        require(len(pkgs)==43,"Viewer cache size")
        pinned(pkgs,viewer,"vm-viewer/packages/")
    with zipfile.ZipFile(root/"DeskPet-Simulator.zip") as z:
        data=z.read("DeskPet-Simulator/DeskPet-Simulator.exe")
        off=struct.unpack_from("<I",data,60)[0]
        require(data[:2]==b"MZ" and data[off:off+6]==b"PE\x00\x00d\x86","Expected x64 PE")
    verify_lineage(root,downloads,entry,source,builder,installer,sim,viewer,win)
    if assets_only:
        print("Download set complete")
        return
    local=index(root,"LOCAL-SHA256SUMS")
    if strict:
        present={p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
        require(present==set(local)|{"LOCAL-SHA256SUMS"},"Untracked local files")
    for prefix,files in [("",source),(N+"-builder/",offline),(N+"-install/",installer),("DeskPet-Simulator/",sim),("",viewer)]:
        for name,h in files.items():
            require(local.get(prefix+name)==h,"Expanded source mismatch "+prefix+name)
    check_links(root)
    print("PASS local documentation, native applications, packages and locked inputs")


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("directory")
    ap.add_argument("--strict",action="store_true")
    ap.add_argument("--expand",action="store_true",help="Read XZ through to the decompressed digest without writing a disk")
    ap.add_argument("--assets-only",action="store_true",help="Check the complete release downloads without the expanded local folders")
    a=ap.parse_args()
    run(a.directory,a.strict,a.expand,a.assets_only)
