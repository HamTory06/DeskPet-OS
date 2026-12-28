"""Package or verify the model add-on without executing a service."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile

from inputs import HERE, HOST, MODEL, PINS, SRC, checked, digest, notices, require, source
from inspect_elf import COMMAND, EXPECTED_LIBS, inspect

ROOT = "DeskPet-Model/"
NAME = "DeskPet-Model-" + PINS["version"] + "-linux-arm64.tar.gz"
SERVER = PINS["server"]
TEXTS = {
    "llama.cpp-MIT.txt": ("LICENSE", None),
    "cpp-httplib-MIT.txt": ("vendor/cpp-httplib/LICENSE", None),
    "nlohmann-json-MIT.txt": ("licenses/LICENSE-jsonhpp", None),
    "miniaudio-LICENSE.txt": ("vendor/miniaudio/miniaudio.h", (96901, 96949)),
    "wuffs-Apache-2.0.txt": ("vendor/wuffs/LICENSE", None),
    "xxhash-BSD-2-Clause.txt": ("vendor/hash/xxhash/LICENSE", None),
    "rotate-bits-LICENSE.txt": ("vendor/hash/rotate-bits/LICENSE.md", None),
    "base64-Unlicense.txt": ("common/base64.hpp", (1, 26)),
    "sha1-NOTICE.txt": ("vendor/hash/sha1/sha1.h", (4, 8)),
    "sha256-NOTICE.txt": ("vendor/hash/sha256/sha256.c", (1, 3)),
}
# Exact notice text embedded in upstream headers. Retain credit lines that
# differ from the separate license files, including the years of publication.
EXTRA = {
    "vendor/cpp-httplib/httplib.h": [(4, 5)],
    "vendor/hash/xxhash/xxhash.h": [(1, 34)],
    "vendor/nlohmann/json.hpp": [(340, 342), (3198, 3200), (17609, 17611), (17635, 17637)],
    "vendor/wuffs/wuffs-v0.4.c": [(27, 35)],
    "vendor/miniaudio/miniaudio.h": [(69314, 69314), (69582, 69582)],
    "ggml/src/ggml-cpu/ops.cpp": [(6375, 6376)],
    "src/llama-vocab.cpp": [(249, 249)],
    "src/llama-sampler.cpp": [(3452, 3453)],
}


def document(payload):
    return (json.dumps(payload, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def original(data, bounds):
    if not bounds:
        return data
    first, last = bounds
    lines = data.splitlines(keepends=True)
    require(1 <= first <= last <= len(lines), "License line range")
    return b"".join(lines[first - 1:last])


def license_files(cache):
    wanted = {name for name, _ in TEXTS.values()} | set(EXTRA)
    upstream = source(cache, wanted=wanted)
    result = dict(notices())
    for dest, (name, bounds) in TEXTS.items():
        result[dest] = original(upstream[name], bounds)
    additions = []
    for name, sections in EXTRA.items():
        additions.append((name + "\n").encode())
        for bounds in sections:
            additions.append(original(upstream[name], bounds))
        additions.append(b"\n")
    result["additional-notices.txt"] = b"".join(additions)
    result["NOTICE.txt"] = (HERE / "NOTICE.txt").read_bytes()
    return {"licenses/" + path: data for path, data in result.items()}


def metadata(cache):
    """Construct the trusted inventory before processing a local archive."""
    files = license_files(cache)
    files["VERSION"] = (PINS["version"] + "\n").encode("ascii")
    inventory = {name: {"sha256": sha(data), "size": len(data), "mode": "0644"}
                 for name, data in files.items()}
    for item in (MODEL, SERVER):
        inventory[item["name"]] = dict(size=item["size"], sha256=item["sha256"],
                                      mode="0755" if item is SERVER else "0644")
    manifest = {
        "product": "DeskPet Model", "version": PINS["version"],
        "platform": "linux-arm64", "target": "Raspberry Pi 5 Cortex-A76",
        "model": MODEL, "llama_cpp_source": SRC, "files": inventory,
        "build": {
            "toolchain": "Ubuntu noble, GCC 13.2.0, binutils 2.42, CMake 3.28.3, Ninja 1.11.1",
            "toolchain_package_count": len(HOST["packages"]),
            "input_lock_sha256": digest(HERE / "inputs.lock.json"),
            "architecture": "armv8-a, ggml CPU kernels armv8.2-a+dotprod+fp16",
            "ggml_backend": "cpu", "ui_assets": 0, "openssl": False,
            "llama_subprocess": False, "rpc": False, "load_alignment_bytes": 65536,
            "dynamic_loader": "/lib/ld-linux-aarch64.so.1", "needed": EXPECTED_LIBS,
            "abi": {"GLIBC": "2.38", "GLIBCXX": "3.4.30", "CXXABI": "1.3.13",
                    "GOMP": "4.5", "GCC": "3.0", "OMP": "1.0"},
        },
        "deskpet_service": {
            "address_family": "AF_UNIX", "socket": "/run/deskpet-model/model.sock",
            "user": "deskpet-model", "group": "deskpet-openbot",
            "working_directory": "/opt/deskpet-model",
            "environment": {"GGML_NO_BACKTRACE": "1", "HF_HUB_OFFLINE": "1", "OMP_NUM_THREADS": "3"},
            "argv": COMMAND,
        },
    }
    files["manifest.json"] = document(manifest)
    inventory["manifest.json"] = dict(size=len(files["manifest.json"]),
                                      sha256=sha(files["manifest.json"]), mode="0644")
    files["SHA256SUMS"] = "".join(f"{entry['sha256']}  {path}\n" for path, entry
                                  in sorted(inventory.items())).encode()
    inventory["SHA256SUMS"] = dict(size=len(files["SHA256SUMS"]),
                                    sha256=sha(files["SHA256SUMS"]), mode="0644")
    return files, inventory


def write_archive(dest, files, inventory):
    # USTAR regular files only. Fixed order, times, owners, modes and gzip header.
    with dest.open("xb") as raw, gzip.GzipFile(
        filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=6
    ) as enc, tarfile.open(mode="w|", fileobj=enc, format=tarfile.USTAR_FORMAT) as archive:
        for name, entry in sorted(inventory.items()):
            record = tarfile.TarInfo(ROOT + name)
            record.mtime = PINS["source_date_epoch"]
            record.mode = int(entry["mode"], 8)
            record.size = entry["size"]
            item = files[name]
            with (io.BytesIO(item) if isinstance(item, bytes) else item.open("rb")) as data:
                archive.addfile(record, data)


def verify_archive(bundle, inventory):
    require(bundle.is_file() and not bundle.is_symlink(), "Not an ordinary bundle")
    expected = [ROOT + name for name in sorted(inventory)]
    with tarfile.open(bundle, "r|gz") as archive:
        for index, record in enumerate(archive):
            require(index < len(expected) and record.name == expected[index], "Unexpected member")
            entry = inventory[record.name.removeprefix(ROOT)]
            require(record.type == tarfile.REGTYPE and not record.linkname and not record.pax_headers,
                    "Only ordinary files are allowed")
            require(record.mode == int(entry["mode"], 8) and record.size == entry["size"]
                    and record.uid == record.gid == 0 and record.mtime == PINS["source_date_epoch"],
                    f"Wrong metadata for {record.name}")
            payload = archive.extractfile(record)
            h = hashlib.sha256()
            while chunk := payload.read(1024 * 1024):
                h.update(chunk)
            require(h.hexdigest() == entry["sha256"], f"Digest mismatch: {record.name}")
        require(len(archive.members) == len(expected), "Incomplete bundle")
    return {
        "name": NAME, "size": bundle.stat().st_size, "sha256": digest(bundle),
        "root": ROOT.rstrip("/"), "count": len(inventory),
        "unpacked_bytes": sum(e["size"] for e in inventory.values()),
        "files": inventory,
    }


def package(cache, server, gguf, out):
    files, inventory = metadata(cache)
    inspect(checked(server, SERVER).read_bytes())
    checked(gguf, MODEL)
    files[SERVER["name"]] = server
    files[MODEL["name"]] = gguf
    bundle = out / NAME
    sidecar = out / (NAME + ".sha256")
    listing = out / (NAME + ".manifest.json")
    out.mkdir(parents=True, exist_ok=True)
    require(all(not p.exists() and not p.is_symlink() for p in (bundle, sidecar, listing)),
            "Use a fresh output directory")
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        staging = Path(tmp) / NAME
        write_archive(staging, files, inventory)
        result = verify_archive(staging, inventory)
        # Same-volume link creates the verified file exclusively without a second copy.
        os_link(staging, bundle)
    with sidecar.open("xb") as stream:
        stream.write(f"{result['sha256']}  {NAME}\n".encode("ascii"))
    with listing.open("xb") as stream:
        stream.write(document(result))
    return result


def os_link(source_file, dest):
    import os
    import shutil
    try:
        os.link(source_file, dest)
    except FileExistsError:
        raise
    except OSError:
        with source_file.open("rb") as src, dest.open("xb") as out:
            shutil.copyfileobj(src, out, 1024 * 1024)
        require(digest(source_file) == digest(dest), "Incomplete copy")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="command")
    for name in ("pack", "verify"):
        p = commands.add_parser(name)
        p.add_argument("--cache", type=Path, required=True)
        p.add_argument("--out", type=Path, required=True)
        if name == "pack":
            p.add_argument("--server", type=Path, required=True)
            p.add_argument("--model", type=Path, required=True)
    args = parser.parse_args()
    if args.command == "pack":
        result = package(args.cache, args.server, args.model, args.out)
    else:
        _, inventory = metadata(args.cache)
        result = verify_archive(args.out / NAME, inventory)
        require((args.out / (NAME + ".manifest.json")).read_bytes() == document(result),
                "Manifest mismatch")
        require((args.out / (NAME + ".sha256")).read_bytes() ==
                f"{result['sha256']}  {NAME}\n".encode("ascii"), "Archive digest mismatch")
    print(f"{result['count']} files, {result['size']} bytes")
    print(result["sha256"], NAME)


if __name__ == "__main__":
    main()
