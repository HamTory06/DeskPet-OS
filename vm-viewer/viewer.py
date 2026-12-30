#!/usr/bin/env python3
"""Boot a verified DeskPet release in a disposable offline QEMU ARM64 guest."""
from __future__ import annotations

import argparse
import hashlib
import json
import lzma
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import vm_runtime as runtime

RELEASE = "DeskPet-OS-1.0-arm64.img.xz"
MANIFEST = "DeskPet-OS-1.0.rpi-imager-manifest"
SHA = re.compile(r"^[\da-f]{64}$", re.ASCII)
CANCEL = threading.Event()


class Cancelled(Exception):
    pass


def status(percent, message):
    print(f"MOMO {percent} {message}", flush=True)


def positive(condition, message):
    if not condition:
        raise ValueError(message)


def monitor_input():
    # A dedicated pipe, owned by the optional Windows launcher. Never invoked for a terminal.
    try:
        os.read(0, 1)
    except OSError:
        pass
    CANCEL.set()


def check_cancel():
    if CANCEL.is_set():
        raise Cancelled()


def local_path(text):
    if re.match(r"^[a-zA-Z]:[\\/]", text):
        text = subprocess.check_output(["/usr/bin/wslpath", "-u", text], text=True).rstrip("\n")
    return Path(text).absolute()


def ordinary(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"일반 파일을 찾지 못했습니다. {path.name}")
    return path


def small(path):
    positive(ordinary(path).stat().st_size < 4 * 1024**2, "검증 정보가 너무 큽니다.")
    return path.read_text(encoding="utf-8-sig")


def requirements():
    data = json.loads(small(HERE/"packages.json"))
    names = set()
    for pkg in data:
        name = pkg["name"]
        url = urlsplit(pkg["url"])
        positive(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9+_.-]+\.deb", name)
                 and name not in names and pkg["scope"] in {"guest", "host"}
                 and url.scheme == "https" and url.netloc in {
                     "deb.debian.org", "archive.ubuntu.com", "security.ubuntu.com"}
                 and 0 < pkg["size"] < 128 * 1024**2 and SHA.fullmatch(pkg["sha256"]),
                 "가상 머신 패키지 명세가 올바르지 않습니다.")
        names.add(name)
    positive(len(data) == 43, "패키지 명세가 불완전합니다.")
    return data


def checked_package(cache, pkg, fetch):
    path = cache/pkg["name"]
    if not os.path.lexists(path) and fetch:
        cache.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory(dir=cache) as d:
            target = Path(d)/"input"
            subprocess.run(["/usr/bin/curl", "--disable", "--fail", "--location", "--silent", "--show-error",
                            "--proto", "=https", "--proto-redir", "=https", "--retry", "2",
                            "--connect-timeout", "15", "--max-time", "600",
                            "--max-filesize", str(pkg["size"]), "-o", str(target), pkg["url"]], check=True)
            positive(target.stat().st_size == pkg["size"] and runtime.digest(target) == pkg["sha256"],
                     f"다운로드 검증 실패 · {path.name}")
            # Never replace or truncate an existing package during fetch.
            with target.open("rb") as src, path.open("xb") as dst:
                shutil.copyfileobj(src, dst, 1024**2)
    positive(ordinary(path).stat().st_size == pkg["size"] and runtime.digest(path) == pkg["sha256"],
             f"패키지 해시 불일치 · {path.name}")
    return path


def select_image(arg):
    if arg:
        return ordinary(local_path(arg))
    for base in (HERE.parent, HERE):
        if (base/RELEASE).exists():
            return ordinary(base/RELEASE)
    raise ValueError(f"{RELEASE} 파일을 vm-viewer 옆에 두거나 실행 파일로 끌어오세요.")


def image_identity(image, explicit=None):
    """Check every available hash source; fail closed if a checksum is missing."""
    expected, raw = set(), None
    if explicit:
        expected.add(explicit.lower())
    manifest = image.parent/MANIFEST
    raw_entry = image.name == RELEASE.removesuffix(".xz") and os.path.lexists(manifest)
    sidecar = image.with_name(image.name + ".sha256")
    for index in (sidecar, image.parent/"SHA256SUMS"):
        if os.path.lexists(index):
            count = 0
            for row in small(index).splitlines():
                entry = row.split(None, 1)
                if len(entry)==2 and entry[1].removeprefix("*").removeprefix("./") == image.name:
                    expected.add(entry[0].lower())
                    count += 1
            if raw_entry and index.name=="SHA256SUMS" and not count:
                # A published image is indexed in compressed form. The manifest also
                # pins the exact bytes used when checking an extracted .img sibling.
                continue
            positive(count == 1, f"{index.name}에서 이 파일의 체크섬을 한 개만 찾아야 합니다.")
    if raw_entry or (image.name == RELEASE and os.path.lexists(manifest)):
        entry, = json.loads(small(manifest))["os_list"]
        positive(entry["extract_size"] == runtime.IMAGE_BYTES and
                 entry["extract_size" if raw_entry else "image_download_size"] == image.stat().st_size and
                 SHA.fullmatch(entry["extract_sha256"]), "Imager 매니페스트 길이 또는 형식 오류")
        expected.add(entry["extract_sha256" if raw_entry else "image_download_sha256"])
        raw = entry["extract_sha256"]
    positive(len(expected)==1 and SHA.fullmatch(next(iter(expected))),
             "원본 SHA-256 목록, .sha256 파일 또는 Imager 매니페스트를 이미지와 함께 두세요.")
    actual = runtime.digest(image)
    positive(actual in expected, "이미지 SHA-256 검증에 실패했습니다. 원본 파일을 확인하세요.")
    return actual, raw


def expand(image, work, raw_digest):
    """Write holes for empty ranges. Bound both the decoder memory and expanded size."""
    output = work/"appliance.img"
    block = 256 * 1024
    zero = bytes(block)
    hasher = hashlib.sha256()
    decoder = lzma.LZMADecompressor(lzma.FORMAT_XZ, memlimit=128 << 20)
    total = 0
    stage = 0
    with image.open("rb") as src, output.open("xb") as dst:
        while not decoder.eof:
            check_cancel()
            chunk = b""
            if decoder.needs_input:
                chunk = src.read(block)
                positive(chunk, "이미지 압축 파일이 끝나기 전에 잘렸습니다.")
            data = decoder.decompress(chunk, max_length=block)
            total += len(data)
            positive(total <= runtime.IMAGE_BYTES, "압축 해제 용량이 예상 범위를 벗어났습니다.")
            hasher.update(data)
            if data == zero:
                dst.seek(block, os.SEEK_CUR)
            else:
                dst.write(data)
            if total * 10 >= runtime.IMAGE_BYTES * (stage + 1):
                stage += 1
                status(20 + 3 * stage, f"메모리에서 OS 이미지를 풀고 있습니다 · {stage*10}%")
        positive(total == runtime.IMAGE_BYTES and not decoder.unused_data and not src.read(1),
                 "이미지의 실제 길이가 예상과 다릅니다.")
        dst.truncate(total)
    output.chmod(0o400)
    digest = hasher.hexdigest()
    positive(raw_digest is None or digest == raw_digest, "압축 해제한 원본 해시가 일치하지 않습니다.")
    runtime.verify_raw(output)
    return output, digest


def prepare(work, cache, image, explicit):
    status(5, "로컬 이미지의 SHA-256 값을 확인합니다.")
    actual, raw = image_identity(image, explicit)
    compressed = image.name.lower().endswith(".img.xz")
    positive(compressed or image.name.lower().endswith(".img"), "DeskPet OS .img.xz 또는 .img 파일이 필요합니다.")
    status(12, "가상 머신 파일 43개를 검증하고 있습니다.")
    for spec in requirements():
        check_cancel()
        pkg = checked_package(cache, spec, False)
        target = work / ("environment" if spec["scope"] == "host" else "guest")
        subprocess.run(["/usr/bin/dpkg-deb", "-x", str(pkg), str(target)], check=True,
                       cwd=work, env={"LANG":"C.UTF-8","PATH":"/usr/bin:/bin","TMPDIR":str(work)})
    env=runtime.qemu_environment(work, True)
    for name in ("qemu-system-aarch64", "qemu-img"):
        exe=work/"environment/usr/bin"/name
        positive(ordinary(exe).is_file() and os.access(exe,os.X_OK),
                 "실행 가능한 전용 임시 폴더가 필요합니다.")
        version=subprocess.check_output([str(exe), "--version"], env=env, cwd=work, text=True)
        positive("8.2.2" in version, "예상과 다른 QEMU 버전입니다.")
    display=subprocess.check_output(["qemu-system-aarch64", "-display", "help"], env=env, cwd=work, text=True)
    positive("sdl" in display.splitlines(), "QEMU SDL 표시 모듈을 사용할 수 없습니다.")
    status(20, "검증을 마쳤습니다. 원본은 그대로 둡니다.")
    if compressed:
        base, raw = expand(image, work, raw)
    else:
        base, raw = image, actual
        runtime.verify_raw(base)
    return base, actual, raw


def launch(args):
    positive(platform.machine()=="x86_64" and sys.platform=="linux" and os.geteuid()!=0,
             "Ubuntu 24.04 x64 일반 계정에서 실행하세요.")
    positive(sys.version_info >= (3,11) and Path("/usr/bin/dpkg-deb").is_file(),
             "Python 3.11 이상과 dpkg-deb가 필요합니다.")
    os_info=platform.freedesktop_os_release()
    if (os_info.get("ID"),os_info.get("VERSION_ID"))!=("ubuntu","24.04"):
        status(0,"이 리눅스 배포판에서는 시험하지 않았습니다. Ubuntu 24.04용 도구로 시작합니다.")
    os.umask(0o077)
    if args.pipe:
        threading.Thread(target=monitor_input,daemon=True).start()
    for sig in (signal.SIGINT, signal.SIGHUP, signal.SIGTERM):
        signal.signal(sig, lambda *_: CANCEL.set())
    status(1, "DeskPet OS 1.0.4 · Rust와 OpenBot이 내장된 가상 머신을 준비합니다.")
    width,height=runtime.dimensions(args.resolution)
    resolution=f"{width}x{height}"
    cache = local_path(args.cache) if args.cache else HERE/"packages"
    if args.fetch:
        for spec in requirements():
            check_cancel()
            checked_package(cache,spec,True)
        status(100, "가상 머신 패키지 43개를 확인했습니다.")
        return 0
    image=select_image(args.image)
    parent=local_path(args.tmp) if args.tmp else Path("/dev/shm")
    positive(parent.is_dir() and not parent.is_symlink(), "리눅스 임시 폴더를 확인하세요.")
    needed=(6 if image.name.lower().endswith(".xz") else 1) << 30
    positive(shutil.disk_usage(parent).free>=needed, f"임시 폴더에 여유 공간 {needed >> 30}GiB 이상이 필요합니다.")
    if not args.qa and not args.check:
        positive(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"),
                 "WSLg가 활성화된 Ubuntu 24.04에서 시작하세요.")
    with tempfile.TemporaryDirectory(dir=parent,prefix="momo-vm-") as d:
        work=Path(d)
        process=None
        try:
            base, compressed_hash, raw_hash = prepare(work,cache,image,args.sha256)
            check_cancel()
            if args.check:
                runtime.initramfs(work)
                status(100, "이미지와 가상 머신 준비 검증을 마쳤습니다.")
                return 0
            status(55, f"ARM64 시스템을 {width} × {height} 화면으로 시작합니다.")
            started=time.monotonic()
            process=runtime.boot(work,base,hidden=bool(args.qa),resolution=resolution,fullscreen=args.fullscreen)
            if args.qa:
                from qa_input import exercise
                destination=local_path(args.qa)
                report=exercise(work,process,destination,started,compressed_hash,raw_hash,resolution)
                positive(runtime.digest(base)==raw_hash and (base==image or runtime.digest(image)==compressed_hash),
                         "가상 머신 실행 후 이미지의 해시가 달라졌습니다.")
                subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", "changes.qcow2"],
                               env=runtime.qemu_environment(work, True), cwd=work, check=True)
                report.update(overlay_consistent=True,raw_sha256_unchanged=True,source_sha256_unchanged=True)
                with (destination/"viewer.json").open("x",encoding="utf8") as out:
                    out.write(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
                status(100,"가상 그래픽·입력·종료와 원본 보존 검증을 마쳤습니다.")
                return 0
            previous=55
            while process.poll() is None:
                check_cancel()
                log=work/"console.log"
                if log.is_file() and previous<100:
                    messages=log.read_bytes()[-32768:]
                    positive(b"MOMO_VIEWER_MODE_MISMATCH" not in messages,
                             "요청한 가상 해상도를 표시할 수 없습니다. 800x480 또는 다른 해상도를 선택해 보세요.")
                    positive(b"MOMO_VIEWER_RELEASE_MISMATCH" not in messages,
                             "이 가상 머신에는 DeskPet OS의 Rust 1.0.4 이미지가 필요합니다.")
                    positive(b"MOMO_VIEWER_INIT_FAILED" not in messages and b"MOMO_QA_FAILED" not in messages,
                             "가상 머신이 준비되지 않았습니다. Ubuntu와 배포 파일을 점검하세요.")
                    for mark, n, desc in ((b"MOMO_VIEWER_HANDOFF", 69, "DeskPet 전용 부팅 단계로 진입했습니다."),
                                          (b"MOMO_QA_START",85,"비서 서비스와 화면을 연결합니다."),
                                          (b"MOMO_QA_READY",100,"모모를 사용할 수 있습니다.")):
                        if n>previous and mark in messages:
                            previous=n
                            status(n,desc)
                positive(previous==100 or time.monotonic()-started<300, "5분 안에 모모 화면이 준비되지 않았습니다.")
                CANCEL.wait(.35)
            if previous<100 and (work/"console.log").is_file():
                messages=(work/"console.log").read_bytes()[-32768:]
                positive(b"MOMO_VIEWER_MODE_MISMATCH" not in messages,
                         "요청한 가상 해상도를 표시할 수 없습니다. 800x480 또는 다른 해상도를 선택해 보세요.")
                positive(b"MOMO_VIEWER_RELEASE_MISMATCH" not in messages,
                         "이 가상 머신에는 DeskPet OS의 Rust 1.0.4 이미지가 필요합니다.")
                positive(b"MOMO_VIEWER_INIT_FAILED" not in messages and b"MOMO_QA_FAILED" not in messages,
                         "가상 머신 초기화에 실패했습니다. Ubuntu와 배포 파일을 확인하세요.")
            positive(process.returncode==0, "가상 머신 실행을 마치지 못했습니다.")
        finally:
            if process is not None and process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=4)
    return 0


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--image", help="DeskPet OS 1.0 .img.xz or .img")
    p.add_argument("--resolution","--mode",default=runtime.DEFAULT_DISPLAY,
                   help="Virtual display WIDTHxHEIGHT (default 800x480). The guest checks the advertised mode.")
    p.add_argument("--fullscreen",action="store_true",help="Open the interactive SDL display in full screen")
    p.add_argument("--sha256", help="Expected hash of the input file")
    p.add_argument("--cache", help="Verified packages folder")
    p.add_argument("--tmp", help="Temporary Linux directory, default /dev/shm")
    p.add_argument("--pipe", action="store_true", help=argparse.SUPPRESS)
    only=p.add_mutually_exclusive_group()
    only.add_argument("--check", action="store_true", help="Verify and extract only")
    only.add_argument("--qa", metavar="FOLDER", help="Headless virtual input test in a fresh output directory")
    only.add_argument("--fetch", action="store_true", help="Download and check the pinned host packages only")
    args=p.parse_args()
    try:
        return launch(args)
    except Cancelled:
        status(0,"가상 머신을 닫았습니다.")
        return 0
    except ValueError as exc:
        status(-1, str(exc))
    except (KeyError,TypeError, EOFError,lzma.LZMAError):
        status(-1,"배포 이미지와 매니페스트가 올바른지 확인하세요.")
    except (OSError, subprocess.SubprocessError):
        status(-1,"파일 접근과 메모리 여유, Ubuntu 24.04 및 그래픽 구성 요소를 확인하세요.")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
