"""Make deterministic, offline desktop and ARM64 worker distributions.

Use only the official Node archives and a clean --compact-out from build.mjs.
No personal state, pairing code, model or credentials are collected.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
from pathlib import Path
import stat
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
VERSION = "24.24.0"
PREFIX = "DeskPet-OpenBot/"
# https://nodejs.org/dist/v24.24.0/SHASUMS256.txt
PINS = {
    "win-x64": ("zip",
        "97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc",
        "48d1892809ac34d21aed7b21b3fbf6d6a4273b34a6637215e02f2d8fcefcb38e",
        "64baf6633cdbe45fcb8c0cabcb9c278b325b1ff1f828b51481d4e4e2b4c8c7c6"),
    "linux-arm64": ("tar.xz",
        "1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31",
        "b8f5804352b9aa4f85b08680b5f0f9d98b3fa1f8962ba6666b81bc9d4e1bc04d",
        "0d3371e921ea91519c5fb046f169eb2fb3ac3a9cee53d06a7e87604425dc491b"),
}
FILES = ("server.mjs", "config.mjs", "pairing.mjs", "launch.mjs", "vendor/LICENSE", "NOTICE.md",
         "upstream.lock.json", "THIRD-PARTY-NOTICES.txt", "ENGINE.json", "START.md")


def require(cond, detail):
    if not cond:
        raise ValueError(detail)


def digest(value):
    return hashlib.sha256(value).hexdigest()


def regular(path, expected=None):
    require(path.is_file() and not path.is_symlink(), "Expected regular file " + str(path))
    data = path.read_bytes()
    require(not expected or digest(data) == expected, "SHA-256 mismatch " + path.name)
    return data


def runtime(directory):
    require(directory.is_dir() and not directory.is_symlink(), "Missing compact runtime")
    files = {name: regular(directory / name) for name in FILES}
    info = json.loads(files["ENGINE.json"])
    require(info["commit"] == "3fb50d6596a6653005b478826d34a9babacee55a"
            and info["externalPackages"] == [] and info["compiler"] == "esbuild 0.28.2"
            and info["workerSha256"] == digest(files["server.mjs"]), "Expected a verified compact build")
    for name in ("config.mjs", "pairing.mjs", "launch.mjs", "vendor/LICENSE", "upstream.lock.json"):
        require(files[name] == regular(ROOT / name), "Rebuild with matching sources")
    return files


def node_files(archives, target):
    ext, checksum, exe_sum, notice_sum = PINS[target]
    base = f"node-v{VERSION}-{target}"
    raw = regular(archives / (base + "." + ext), checksum)
    if target == "win-x64":
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            binary = archive.read(base + "/node.exe")
            notice = archive.read(base + "/LICENSE")
        name = "node.exe"
    else:
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:xz") as archive:
            files = {}
            for item in archive:
                if item.name in (base + "/bin/node", base + "/LICENSE"):
                    require(item.isfile(), "Expected a regular Node artifact")
                    files[item.name] = archive.extractfile(item).read()
            binary, notice = files[base + "/bin/node"], files[base + "/LICENSE"]
        require(binary[:6] == b"\x7fELF\x02\x01" and binary[18:20] == b"\xb7\0", "Wrong Node ABI")
        name = "node"
    require(digest(binary) == exe_sum and digest(notice) == notice_sum, "Runtime or license mismatch")
    return {name: binary, "NODE-LICENSE.txt": notice}


def release(opts, target):
    files = runtime(opts.runtime)
    files.update(node_files(opts.archives, target))
    for mode in ["Start", "Setup", "Code"]:
        name = f"Momo-{mode}.cmd" if target == "win-x64" else "momo-" + mode.lower()
        data = regular(ROOT / "launchers" / name).replace(b"\r\n", b"\n")
        files[name] = data.replace(b"\n", b"\r\n") if target == "win-x64" else data
    files["SHA256SUMS"] = "".join(f"{digest(data)}  {name}\n" for name, data in sorted(files.items())).encode()
    path = opts.out / f"DeskPet-OpenBot-1.0-{target}.{PINS[target][0]}"
    hashes = path.with_name(path.name + ".sha256")
    require(not path.exists() and not hashes.exists(), "Choose an empty release directory")
    if target == "win-x64":
        with zipfile.ZipFile(path, "x") as archive:
            for name, data in sorted(files.items()):
                entry = zipfile.ZipInfo(PREFIX + name, (2026, 12, 9, 0, 0, 0))
                entry.create_system = 3
                entry.external_attr = (stat.S_IFREG | 0o644) << 16
                archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=7)
        with zipfile.ZipFile(path) as archive:
            require(len(archive.namelist()) == len(files), "Unexpected archive members")
            for name, data in files.items():
                require(archive.read(PREFIX + name) == data, "Damaged zip member")
    else:
        with tarfile.open(path, mode="x:xz", format=tarfile.GNU_FORMAT, preset=4) as archive:
            for name, data in sorted(files.items()):
                entry = tarfile.TarInfo(PREFIX + name)
                entry.mode = 0o755 if name == "node" or name.startswith("momo-") else 0o644
                entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data))
        with tarfile.open(path, mode="r:xz") as archive:
            remaining = set(files)
            for entry in archive:
                name = entry.name.removeprefix(PREFIX)
                require(entry.isfile() and entry.name.startswith(PREFIX) and name in remaining, "Unexpected entry")
                require(archive.extractfile(entry).read() == files[name], "Damaged tar member")
                remaining.remove(name)
            require(not remaining, "Missing entries")
    checksum = digest(path.read_bytes())
    with hashes.open("x", encoding="ascii", newline="\n") as dest:
        dest.write(checksum + "  " + path.name + "\n")
    print(path.name, path.stat().st_size, checksum, "verified", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--runtime", type=Path, required=True)
    cli.add_argument("--archives", type=Path, required=True)
    cli.add_argument("--out", type=Path, required=True)
    cli.add_argument("--target", choices=["all", *PINS], default="all")
    opts = cli.parse_args()
    opts.out.mkdir(parents=True, exist_ok=True)
    for name in (["linux-arm64", "win-x64"] if opts.target == "all" else [opts.target]):
        release(opts, name)
