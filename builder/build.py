#!/usr/bin/env python3
"""Rebuild DeskPet OS 1.0 from pinned upstream images in an unprivileged directory."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

import vm
import embedded

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parent
LOCK = json.loads((HERE/"lock.json").read_text())
TITLE = "DeskPet-OS-1.0-arm64"
IMAGE_BYTES = 4608 << 20
ROOT_START = 1064960
MBR_ID = "0x22d631a0"


def sha(path):
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def fetch(cache, item):
    name = item["name"]
    path = cache / name
    if path.is_symlink() or Path(name).name != name:
        raise ValueError("Refusing symlink or external cache path")
    if not path.exists():
        url = item["url"]
        if not url.startswith("https://"):
            raise ValueError(url)
        print("Downloading", name, flush=True)
        with tempfile.NamedTemporaryFile(dir=cache, delete=False) as part:
            part_path = Path(part.name)
        try:
            subprocess.run(["curl", "-fLsS", "--retry", "3", "--proto", "=https",
                            "--proto-redir", "=https", "--connect-timeout", "20",
                            "--output", str(part_path), url], check=True)
            if part_path.stat().st_size != item["size"] or sha(part_path) != item["sha256"]:
                raise ValueError(f"Failed download verification for {name}")
            part_path.replace(path)
        finally:
            part_path.unlink(missing_ok=True)
    if not path.is_file() or path.stat().st_size != item["size"] or sha(path) != item["sha256"]:
        raise ValueError(f"Wrong cached file {name}, preserve it and use a new cache directory")
    return path


def verify_layout(img, expanded=True):
    if img.is_symlink() or not img.is_file():
        raise ValueError("Expected an ordinary file")
    table = json.loads(subprocess.check_output(["sfdisk", "--json", str(img)]))["partitiontable"]
    expected = IMAGE_BYTES if expanded else LOCK["image"]["extract_size"]
    actual = [(x["start"], x["size"], x["type"]) for x in table["partitions"]]
    if (table["label"], table["id"], table["sectorsize"], img.stat().st_size, actual) != (
        "dos", MBR_ID, 512, expected, [(16384, 1048576, "c"),
                                      (ROOT_START, expected // 512 - ROOT_START, "83")]):
        raise ValueError(f"Unexpected image layout: {table}")
    return table


def verify_filesystems(img):
    """Work on one disposable byte range at a time. Neither mounts nor device nodes."""
    table = verify_layout(img)
    for p, check in zip(table["partitions"], (["fsck.fat", "-n"], ["e2fsck", "-fn"])):
        with tempfile.TemporaryDirectory(dir=img.parent) as tmp:
            dst = Path(tmp)/"partition"
            with img.open("rb") as src, dst.open("xb") as out:
                src.seek(p["start"] * 512)
                left = p["size"] * 512
                while left > 0:
                    block = src.read(min(left, 4 << 20))
                    if not block:
                        raise ValueError("Truncated partition")
                    out.write(block)
                    left -= len(block)
            subprocess.run([*check, str(dst)], check=True)
    print("DOS layout, FAT32 and ext4 verified", flush=True)


def prepare(work, cache):
    base = fetch(cache, LOCK["image"])
    pkgs = {}
    for pkg in LOCK["packages"]:
        src = fetch(cache, pkg)
        if pkg["scope"] == "vm":
            subprocess.run(["dpkg-deb", "-x", str(src), str(work/"kernel")], check=True)
        else:
            pkgs["packages/"+src.name] = src
    img = work/"pi.img"
    with img.open("xb") as f:
        subprocess.run(["xz", "-dc", str(base)], stdout=f, check=True)
    verify_layout(img, False)
    if sha(img) != LOCK["image"]["extract_sha256"]:
        raise ValueError("Upstream raw SHA-256 mismatch")
    with img.open("r+b") as f:
        f.truncate(IMAGE_BYTES)
    subprocess.run(["sfdisk", "--no-reread", "--no-tell-kernel", "-N", "2", str(img)],
                   input=b",+\n", check=True)
    verify_layout(img)
    vm.vm(work, img, "prepare", {"guest.sh": HERE/"guest.sh", **pkgs})
    return img


def runtime_files():
    files = {"guest.sh": HERE/"guest.sh"}
    for sub in ("install","payload"):
        for f in (SOURCE/sub).rglob("*"):
            if f.is_symlink():
                raise ValueError("No links in installation payload")
            rel=f.relative_to(SOURCE)
            if f.is_file() and not any(n.startswith((".", "__pycache__")) for n in rel.parts):
                if f.suffix in {".png",".txt",".json",".sh",".service",".socket",".conf",".plymouth",".script",".target"} or (
                  sub=="payload" and (f.name in ("momo","deskpet-admin","deskpet-control","deskpet-update","VERSION") or f.suffix==".md")):
                    files[rel.as_posix()] = f
    for name in ("momo","deskpet-admin","deskpet-control","deskpet-update"):
        binary=files["payload/"+name]
        with binary.open("rb") as fd:
            h=fd.read(20)
        if h[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(h[18:20],"little")!=183:
            raise ValueError("ARM64 executable required: "+name)
    if files["payload/VERSION"].read_text().strip()!="1.0.4":
        raise ValueError("Wrong Rust payload")
    return files


def install(work, img, engines):
    verify_layout(img)
    log = vm.vm(work, img, "install", {**runtime_files(),**engines}, timeout=2400)
    if "DESKPET_INSTALLED" not in log or "OPENBOT_PACKS_INSTALLED" not in log:
        raise RuntimeError("Target did not acknowledge installation")


def probe(work, img, mode="probe", *, snapshot=True):
    payload = {name: HERE/name for name in ("inject.sh", "probe.sh", "guest_client.py")}
    payload["check.sh"] = HERE/"check.sh"
    candidate=SOURCE/"fixtures/next-momo"
    if mode=="probe" and candidate.is_file():
        payload["next-momo"]=candidate
    # Load test-kernel drivers only in the disposable guest overlay.
    tree = Path(work)/"kernel/usr"
    version, = (tree/"lib/modules").iterdir()
    subprocess.run(["depmod","-b",str(tree),version.name],check=True)
    payload["qemu-modules.tar"] = Path(work)/"qemu-modules.tar"
    subprocess.run(["tar","-cf",str(payload["qemu-modules.tar"]),"-C",str(tree.parent),
                    "usr/lib/modules/"+version.name],check=True)
    log=vm.vm(work, img, mode, payload, timeout=1100, snapshot=snapshot,
                 extra="systemd.unit=deskpet.target systemd.show_status=false systemd.default_timeout_start_sec=150s"+
                 (" ds=nocloud;i=rpi-imager-1798426800000" if mode=="imager" else ""),
                 marker="DESKPET_TEST_OK "+mode)
    if mode=="reboot" and ("POWER_REQUEST_OK" not in log or "reboot: Power down" not in log):
        raise RuntimeError("Guest did not confirm and complete power-off")
    return log


def identity_marker(log):
    ids=re.findall(r"MACHINE_ID_CHECK ([a-f0-9]{64})",log)
    if len(ids)!=1:
        raise ValueError("Missing first-boot system identity check")
    return ids[0]


def paired_boot(work, img):
    """Two genuinely separate virtual boots of the same writable overlay."""
    work, img = Path(work).resolve(), Path(img)
    if img.is_symlink() or not img.is_file() or img.resolve().parent!=work:
        raise ValueError("Expected a local image")
    verify_layout(img)
    qcow = work/"qa-state.qcow2"
    if qcow.exists() or qcow.is_symlink():
        raise FileExistsError("Preserving previous QA overlay. Start in a fresh directory.")
    subprocess.run(["qemu-img","create","-q","-f","qcow2","-F","raw","-b",img.name,
                    qcow.name], cwd=work,check=True)
    first_id = identity_marker(probe(work, qcow, snapshot=False))
    again = identity_marker(probe(work, qcow, mode="reboot", snapshot=False))
    if first_id!=again:
        raise RuntimeError("Identity not retained across VM boots")
    subprocess.run(["qemu-img","check","-q","-f","qcow2",str(qcow)],check=True)
    qcow.unlink()
    return first_id


def manifest(xz, extract_hash, size):
    url = xz.resolve().as_uri()
    # Local Imager normally runs on Windows when the build finishes on a shared WSL drive.
    match = re.match(r"^file:///mnt/([a-z])/(.*)$", url)
    if match and "microsoft" in os.uname().release.lower():
        url = "file:///" + match[1].upper() + ":/" + match[2]
    entry = dict(name="DeskPet OS 1.0", description="Momo 1.0.4 • DSI / HDMI • 한국어 / EN / 日本語 / 简体中文",
                 url=url, icon="icons/cat_home_automation.png", devices=["pi5-64bit"], init_format="cloudinit-rpi",
                 release_date="2026-12-30", image_download_sha256=sha(xz),
                 image_download_size=xz.stat().st_size, extract_size=size,
                 extract_sha256=extract_hash)
    device = dict(name="Raspberry Pi 5", tags=["pi5-64bit"], description="DeskPet R3.3",
                  matching_type="exclusive", capabilities=[])
    dest = xz.with_name("DeskPet-OS-1.0.rpi-imager-manifest")
    dest.write_text(json.dumps({"imager":{"devices":[device]},"os_list":[entry]},
                               ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    return dest


def publish(img, output, threads=4):
    verify_filesystems(img)
    rawsha = sha(img)
    dest = output/(TITLE+".img.xz")
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(dest)
    tmp = output/(dest.name+".part")
    with tmp.open("xb") as f:
        subprocess.run(["xz", "-5", "--check=crc64", "--block-size=32MiB",
                        "-T"+str(threads), "-c", str(img)], stdout=f, check=True)
        f.flush()
        os.fsync(f.fileno())
    with subprocess.Popen(["xz", "-dc", str(tmp)], stdout=subprocess.PIPE) as dec:
        h = hashlib.file_digest(dec.stdout, "sha256").hexdigest()
        if dec.wait() or h != rawsha:
            raise ValueError("Compressed image did not round-trip")
    tmp.rename(dest)
    checkfile = dest.with_name(dest.name + ".sha256")
    with checkfile.open("x",encoding="ascii",newline="\n") as f:
        f.write(sha(dest)+"  "+dest.name+"\n")
    print("Created", dest, manifest(dest, h, img.stat().st_size))
    print("RAW_SHA256", rawsha, "XZ_SHA256", sha(dest), flush=True)
    return dest


def main():
    a = argparse.ArgumentParser(description=__doc__)
    for opt in ("work", "cache", "output"):
        a.add_argument("--"+opt, type=Path, required=True)
    a.add_argument("--threads", type=int, default=4, choices=range(1, 17))
    a.add_argument("--test-existing", action="store_true", help="Also test installation and restoration in a disposable VM")
    args = a.parse_args()
    work, cache, output = (p.resolve() for p in (args.work, args.cache, args.output))
    if sys.platform != "linux":
        a.error("Use Linux or WSL 2 with an empty Linux working directory")
    for name in ("curl", "dpkg-deb", "xz", "sfdisk", "qemu-system-aarch64", "e2fsck", "fsck.fat", "depmod", "tar", "qemu-img"):
        if not shutil.which(name):
            a.error(f"Install {name} first")
    for p in (work, cache, output):
        p.mkdir(parents=True, exist_ok=True)
    if any(work.iterdir()) or cache == work or output == work:
        a.error("Work directory must be empty and separate from cache and output")
    if shutil.disk_usage(work).free < (11 << 30):
        a.error("Reserve at least 11 GiB of free workspace and 2 GiB for output")
    engines = embedded.inputs(cache, inspect=True)
    img = prepare(work, cache)
    if args.test_existing:
        log = vm.vm(work, img, "check", {**runtime_files(),"check.sh":HERE/"existing.sh"},
                    timeout=1800,snapshot=True)
        if not all(k in log for k in ("EXISTING_INSTALL_OK","EXISTING_RESTORE_OK")):
            raise RuntimeError("Existing OS installer recovery check failed")
    install(work, img, engines)
    first_id = paired_boot(work, img)
    independent_id = identity_marker(probe(work, img, "imager"))
    if first_id==independent_id:
        raise RuntimeError("Independent first boots shared an identity")
    print("IDENTITY_OK: persisted across reboot, distinct on independent first boot",flush=True)
    publish(img, output, args.threads)


if __name__ == "__main__":
    main()
