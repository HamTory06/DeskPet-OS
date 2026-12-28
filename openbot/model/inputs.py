"""Offline-by-default build inputs for the DeskPet arm64 inference service."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tarfile
import tempfile
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

HERE = Path(__file__).resolve().parent
PINS = json.loads((HERE / "inputs.lock.json").read_bytes())
SRC = PINS["llama"]
MODEL = PINS["gguf"]
HOST = PINS["toolchain"]
UI_TEMPLATES = frozenset(
    "ui/apps/chat/" + item for item in ("CMakeLists.txt", "ui.h.in", "ui.cpp.in")
)
SKIP = ("docs/", "models/", "media/", "tests/", "examples/", "gguf-py/", ".github/")


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def checked(path, pin):
    require(not path.is_symlink() and path.is_file(), f"Missing regular file: {path.name}")
    require(path.stat().st_size == pin["size"], f"Size mismatch: {path.name}")
    require(digest(path) == pin["sha256"], f"SHA-256 mismatch: {path.name}")
    return path


def git_oid(kind, data):
    # Reproduce Git object names solely to compare the archive with the commit tree.
    return hashlib.sha1(f"{kind} {len(data)}\0".encode() + data).digest()


def tree_oid(node):
    records = []
    for key, value in node.items():
        name = key.encode()
        if isinstance(value, dict):
            mode, object_id, order = b"40000", tree_oid(value), name + b"/"
        else:
            mode, object_id = value
            order = name
        records.append((order, mode + b" " + name + b"\0" + object_id))
    return git_oid("tree", b"".join(record for _, record in sorted(records)))


def source(cache, *, output=None, wanted=()):
    """Verify all tracked objects, including files omitted from the CMake source stage."""
    archive = checked(cache / SRC["name"], SRC)
    tree, taken, seen = {}, {}, set()
    if output:
        output.mkdir()
    with tarfile.open(archive, "r:gz") as tar:
        require(tar.pax_headers.get("comment") == SRC["commit"], "Commit mismatch")
        for item in tar:
            root, _, name = item.name.partition("/")
            require(root == "llama.cpp-" + SRC["commit"], "Different source directory")
            if item.isdir():
                continue
            segments = name.split("/")
            require(item.isreg() and name not in seen and "\\" not in name
                    and not set(segments).intersection({"", ".", ".."}), "Unsafe source member")
            seen.add(name)
            data = tar.extractfile(item).read()
            node = tree
            for component in segments[:-1]:
                node = node.setdefault(component, {})
            node[segments[-1]] = (b"100755" if item.mode & 0o111 else b"100644",
                                  git_oid("blob", data))
            if name in wanted:
                taken[name] = data
            if not output or name.startswith(SKIP):
                continue
            # Only CMake and the two templates for an empty table. Never stage a
            # dist directory, a package manager, a JS product or prebuilt assets.
            if name.startswith("ui/") and name not in UI_TEMPLATES:
                continue
            target = output / name
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as new:
                new.write(data)
    require(len(seen) == SRC["blobs"] and tree_oid(tree).hex() == SRC["tree"],
            "Source contents differ from the upstream Git tree")
    require(set(taken) == set(wanted), "Attribution source absent")
    return taken


def notices():
    for name, pin in PINS["licenses"].items():
        data = checked(HERE / "notices" / name, pin).read_bytes()
        require(git_oid("blob", data).hex() == pin["git_blob"], name)
        yield name, data


def packages(cache):
    yield cache / SRC["name"], SRC["url"], SRC
    for pin in HOST["packages"]:
        name = pin["file"]
        require(re.fullmatch(r"pool/(?:main|universe)/[a-z0-9/+~._-]+\.deb", name)
                and ".." not in name, "Invalid Ubuntu package path")
        yield cache / "noble" / PurePosixPath(name).name, HOST["mirror"] + name, pin


def is_official(url):
    uri = urlsplit(url)
    return uri.scheme == "https" and uri.netloc in {
        "archive.ubuntu.com", "codeload.github.com", "huggingface.co",
        "cdn-lfs.huggingface.co", "cdn-lfs-us-1.hf.co", "cas-bridge.xethub.hf.co",
    }


class OfficialRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        require(is_official(newurl), "Unexpected download host")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def fetch(path, url, pin):
    """Only the explicitly requested fetch command can reach HTTPS."""
    require(is_official(url), "Unexpected download URL")
    if path.exists() or path.is_symlink():
        checked(path, pin)
        return
    path.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        candidate = Path(tmp) / "download"
        req = Request(url, headers={"User-Agent": "DeskPet-Model/1.0"})
        with build_opener(OfficialRedirect()).open(req, timeout=90) as stream, candidate.open("xb") as dst:
            total = 0
            while block := stream.read(1024 * 1024):
                total += len(block)
                require(total <= pin["size"], "Source exceeds pinned size")
                dst.write(block)
        checked(candidate, pin)
        with candidate.open("rb") as src, path.open("xb") as out:
            shutil.copyfileobj(src, out, 1024 * 1024)
        checked(path, pin)


def stage(cache, work):
    require(os.geteuid() != 0, "Use an ordinary Linux user")
    require(work.is_absolute() and work.resolve() == work
            and not re.search(r"[^A-Za-z0-9/_.-]", str(work)), "Use a simple absolute work path")
    require(not work.exists() and not work.is_symlink(), "Use a fresh work directory")
    require(shutil.disk_usage(work.parent).free >= 1000 * 1024**2, "Insufficient work space")
    work.mkdir(mode=0o700)
    source(cache, output=work / "src")
    tool = work / "tool"
    tool.mkdir()
    for path, _, pin in packages(cache):
        if path.suffix == ".deb":
            # No installation, maintainer scripts, service management or root.
            subprocess.run(["/usr/bin/dpkg-deb", "--extract", str(checked(path, pin)), str(tool)],
                           check=True, env={"PATH": "/usr/bin:/bin", "TMPDIR": str(work)})
    require(not any(p.is_symlink() and not p.resolve().is_relative_to(tool) for p in tool.rglob("*")),
            "Unexpected external toolchain link")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("fetch", "verify", "stage"))
    parser.add_argument("--cache", required=True, type=Path)
    parser.add_argument("--with-model", action="store_true",
                        help="Also download the pinned GGUF (fetch only)")
    parser.add_argument("--model", type=Path, help="Check an existing GGUF without downloading it")
    parser.add_argument("--work", type=Path)
    args = parser.parse_args()
    cache = args.cache.resolve()
    if args.command == "fetch":
        for pin in packages(cache):
            fetch(*pin)
        if args.with_model:
            fetch(cache / MODEL["name"], MODEL["url"], MODEL)
    elif args.with_model:
        parser.error("--with-model is valid only for fetch")
    if args.model:
        checked(args.model, MODEL)
    list(notices())
    if args.command == "stage":
        if args.work is None:
            parser.error("--work required for stage")
        stage(cache, args.work)
    else:
        for path, _, pin in packages(cache):
            checked(path, pin)
        source(cache)
    print(f"Verified {SRC['blobs']} source files and {len(HOST['packages'])} host packages")


if __name__ == "__main__":
    main()
