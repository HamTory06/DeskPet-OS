#!/usr/bin/env python3
"""Build the native service set and retain upstream notices. Run on a development host.
Requires Cargo.lock, Python 3.11+ and an AArch64 Linux compiler or cross linker.
No root privileges, physical media or installed service is used here.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

BASE = Path(__file__).resolve().parents[1]
ARM = "aarch64-unknown-linux-gnu"
WIN = "x86_64-pc-windows-msvc"
NATIVE = {"runtime": ["momo"], "device": ["deskpet-admin", "deskpet-control"], "update": ["deskpet-update"]}
VERSION = "1.0.2"
NEXT = "1.0.3"


def text(path, body):
    path.write_text(body.rstrip() + "\n", encoding="utf-8", newline="\n")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def crate_tree(manifest, target, offline):
    opts = ["--offline"] if offline else []
    command = ["cargo", "tree", "--locked", *opts, "--manifest-path", str(manifest),
               "--edges", "normal,no-proc-macro", "--target", target,
               "--prefix", "none", "--format", "{p} {l}"]
    output = subprocess.check_output(command, encoding="utf-8")
    for row in output.splitlines():
        row = row.removesuffix(" (*)").strip()
        if not row or row.startswith(("momo ", "deskpet-")):
            continue
        name, version, *license_list = row.split()
        if not version.startswith("v") or not license_list or "(" in license_list[0] and " OR " not in row:
            raise ValueError(f"Review license for {name}")
        yield name + "-" + version[1:], " ".join(license_list)


def notices(folder, windows, offline):
    sources = Path(os.environ.get("CARGO_HOME", Path.home()/".cargo"))/"registry"/"src"
    packages = {}
    for component in NATIVE:
        manifest = BASE/"rust"/component/"Cargo.toml"
        targets = [ARM, WIN] if windows and component == "runtime" else [ARM]
        for target in targets:
            for package, license_expr in crate_tree(manifest, target, offline):
                meta = packages.setdefault(package, {"license":license_expr, "targets":[], "notices":[]})
                if target not in meta["targets"]:
                    meta["targets"].append(target)
    # Reference identical notice texts by digest instead of repeating hundreds of copies.
    blobs = {}
    standard = {}
    def notice(body):
        body = body.replace("\r\n", "\n").strip()
        if len(body) < 12 or "\x00" in body:
            raise ValueError("Empty or invalid license")
        digest = hashlib.sha256(body.encode()).hexdigest()
        blobs[digest] = body
        return digest
    missing = []
    for package, meta in sorted(packages.items()):
        roots = sorted(sources.glob("*/" + package))
        if not roots:
            raise ValueError("Missing Cargo source for " + package)
        root = roots[0]
        manifest = tomllib.loads((root/"Cargo.toml").read_text(encoding="utf-8"))["package"]
        if manifest.get("repository"):
            meta["repository"] = manifest["repository"]
        for f in sorted(root.rglob("*")):
            if f.name.lower().startswith(("license","licence","copyright","unlicense","copying","notice")):
                if not f.is_file() or not f.resolve().is_relative_to(root.resolve()) or f.suffix in {".rs",".py",".toml"}:
                    continue
                ident = notice(f.read_text(encoding="utf-8"))
                if ident not in meta["notices"]:
                    meta["notices"].append(ident)
                if package.startswith("error-code-") and f.name == "LICENSE":
                    standard["BSL-1.0"] = ident
                if package.startswith("base64-") and f.name == "LICENSE-APACHE":
                    standard["Apache-2.0"] = ident
        if not meta["notices"]:
            missing.append(package)
    for package in missing:
        meta = packages[package]
        ident = next((v for k,v in standard.items() if k in meta["license"]), None)
        if not ident:
            raise ValueError("Missing license text for " + package)
        meta["notices"].append(ident)
        meta["notice_source"] = "standard license specified in crate metadata"
    folder.mkdir(parents=True,exist_ok=True)
    for section in ("panel","agent"):
        for f in sorted((BASE/"rust"/section).glob("*-LICENSE.txt")):
            shutil.copyfile(f, folder/f.name)
    if not (folder/"OPENBOT-LICENSE.txt").is_file():
        raise ValueError("Missing CopilotKit OpenBot attribution")
    text(folder/"components.json", json.dumps(packages, ensure_ascii=False, sort_keys=True, indent=2))
    body = ["Third-party notices for DeskPet OS 1.0 and Momo", "",
            "The component list in components.json maps each crate to its license text by SHA-256.",
            "The Linux distribution supplies separate notices in /usr/share/doc.",
            "The embedded SQLite distribution is public domain. See https://sqlite.org/copyright.html",
            "The Phosphor icons and Pinyin data have separate accompanying license files.", ""]
    for digest, value in sorted(blobs.items()):
        body.extend(["="*80, digest, value, ""])
    text(folder/"THIRD_PARTY.txt", "\n".join(body))
    doc = Path(subprocess.check_output(["rustc","--print","sysroot"], text=True).strip())/"share"/"doc"/"rust"
    copyright_file = doc/"COPYRIGHT-library.html"
    if copyright_file.is_file():
        # Preserve all attribution including license text. It is packaged as inert text.
        text(folder/"RUST-LIBRARY.txt", copyright_file.read_text(encoding="utf-8"))
    else:
        raise RuntimeError("Install the rust-docs or rust-docs-json component containing COPYRIGHT-library.html")
    text(folder/"NOTICE.md", """# DeskPet OS 1.0

The native application uses Rust standard library components and third-party crates.
See RUST-LIBRARY.txt for the original Rust library notices, components.json for the
dependency inventory and THIRD_PARTY.txt for the associated license texts.
The personal assistant profile and output policy adapt CopilotKit OpenBot.
See OPENBOT-LICENSE.txt for the upstream MIT grant and copyright notice.
Graphics adapted from Phosphor and Pinyin data remain under their supplied licenses.
Application data and model weights are not distributed.
""")
    print("NATIVE_NOTICES_OK", len(packages), "components", len(blobs), "distinct texts", flush=True)


def compile_target(manifest, bins, target, target_dir, offline):
    opts = ["--offline"] if offline else []
    subprocess.run(["cargo", "build", "--locked", "--release", *opts, "--target", target,
                    "--manifest-path", str(manifest), "--target-dir", str(target_dir),
                    *[a for b in bins for a in ("--bin",b)]], check=True)


def checked_copy(src, dest, win=False):
    data = src.read_bytes()
    if win:
        if data[:2] != b"MZ":
            raise ValueError("Expected Windows PE")
    elif data[:6] != b"\x7fELF\x02\x01" or int.from_bytes(data[18:20],"little") != 183:
        raise ValueError("Expected AArch64 Linux ELF")
    if dest.is_symlink() or not dest.parent.resolve().is_relative_to(BASE):
        raise ValueError("Output must stay in the project")
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dest)
    dest.chmod(0o755)
    print("NATIVE_COPY_OK",dest.name,len(data),sha(dest),flush=True)


def fixture(target_dir,offline):
    # A version-distinct app, signed only inside a disposable guest. It never
    # goes onto the base image and does not enable a different runtime code path.
    src = BASE/"rust"/"runtime"
    with tempfile.TemporaryDirectory(prefix="candidate-",dir=src.parent) as tmp:
        d = Path(tmp)
        shutil.copytree(src/"src", d/"src")
        for name in ("build.rs","momo.ico"):
            shutil.copyfile(src/name, d/name)
        manifest = (src/"Cargo.toml").read_text(encoding="utf-8")
        manifest = manifest.replace(f'version = "{VERSION}"', f'version = "{NEXT}"\nautobins = false', 1)
        manifest += '\n[[bin]]\nname = "momo-fixture"\npath = "src/main.rs"\n'
        text(d/"Cargo.toml",manifest)
        lock = (src/"Cargo.lock").read_text(encoding="utf-8")
        old = f'name = "momo"\nversion = "{VERSION}"'
        if lock.count(old)!=1:
            raise ValueError("Unexpected Rust runtime lock")
        text(d/"Cargo.lock",lock.replace(old,old.replace(VERSION,NEXT)))
        compile_target(d/"Cargo.toml", ["momo-fixture"], ARM, target_dir, offline)
        checked_copy(target_dir/ARM/"release"/"momo-fixture", BASE/"fixtures"/"next-momo")


def main():
    a=argparse.ArgumentParser(description=__doc__)
    a.add_argument("--target-dir",type=Path,default=Path(os.environ.get("CARGO_TARGET_DIR",BASE/"target")))
    a.add_argument("--offline",action="store_true")
    a.add_argument("--windows",action="store_true",help="Include Windows simulator and its notices")
    a.add_argument("--fixture",action="store_true",help="Make a separate candidate for disposable OTA tests")
    a.add_argument("--only",choices=("notices","fixture","arm","windows","all"),default="all")
    args=a.parse_args()
    out=BASE/"payload"
    target=args.target_dir.resolve()
    if out.is_symlink() or (out/"licenses").is_symlink():
        raise ValueError("Use a regular payload directory")
    out.mkdir(exist_ok=True)
    use_pc=args.windows or args.only=="windows"
    if args.only in ("all","arm"):
        for component,bins in NATIVE.items():
            compile_target(BASE/"rust"/component/"Cargo.toml",bins,ARM,target,args.offline)
            for binary in bins:
                checked_copy(target/ARM/"release"/binary,out/binary)
        text(out/"VERSION",VERSION)
    if args.only in ("all","windows") and use_pc:
        compile_target(BASE/"rust"/"runtime"/"Cargo.toml",["momo"],WIN,target,args.offline)
        checked_copy(target/WIN/"release"/"momo.exe",BASE/"dist"/"DeskPet-Simulator.exe",win=True)
    if args.only=="fixture" or args.fixture:
        fixture(target,args.offline)
    if args.only!="fixture":
        notices(out/"licenses",use_pc,args.offline)


if __name__=="__main__":
    main()
