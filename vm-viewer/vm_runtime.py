"""Dedicated arm64 KMS viewer. All writes go to a fresh Linux work directory."""
from __future__ import annotations

import gzip
import hashlib
import io
import json
import lzma
import os
from pathlib import Path
import re
import stat
import struct
import subprocess


HERE = Path(__file__).resolve().parent
IMAGE_BYTES = 4608 << 20
DEFAULT_DISPLAY = "800x480"
KERNEL = "6.12.122+deb13-arm64"
# Preload the virt machine's drivers before the appliance mounts its filesystems.
# Module order follows the generic Debian arm64 kernel's modules.dep.
MODULES = (
    "virtio_blk", "virtio-rng", "crc32c_generic", "crc32_generic", "libcrc32c",
    "crc16", "mbcache", "jbd2", "ext4", "nls_ascii", "nls_cp437", "nls_iso8859-1",
    "nls_utf8", "fat", "vfat", "evdev", "virtio_input", "drm", "drm_kms_helper",
    "drm_shmem_helper", "virtio_dma_buf", "virtio-gpu", "configfs", "autofs4",
    "binfmt_misc", "loop", "nfnetlink", "nf_tables", "nf_defrag_ipv4", "nf_defrag_ipv6",
    "nf_conntrack", "nf_nat", "nft_chain_nat", "nft_masq", "nft_ct", "rfkill",
)


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def verify_raw(path):
    if not path.is_file() or path.is_symlink() or path.stat().st_size != IMAGE_BYTES:
        raise ValueError("DeskPet OS 1.0 ARM64 일반 이미지 파일이 필요합니다.")
    with path.open("rb") as f:
        mbr = f.read(512)
        table = [struct.unpack_from("<B3xB3xII", mbr, 446 + i*16) for i in range(4)]
        layout = [(row[1], row[2], row[3]) for row in table]
        if mbr[440:444] != struct.pack("<I", 0x22D631A0) or mbr[-2:] != b"\x55\xaa" or layout != [
            (12, 16384, 1048576), (131, 1064960, IMAGE_BYTES // 512 - 1064960),
            (0, 0, 0), (0, 0, 0),
        ]:
            raise ValueError("파티션 배치가 DeskPet OS 1.0과 일치하지 않습니다.")
        f.seek(1064960 * 512 + 1024 + 56)
        if f.read(2) != b"\x53\xef":
            raise ValueError("ARM64 루트 파일시스템을 찾을 수 없습니다.")


def initramfs(work):
    """Generate newc completely in memory. No host mount, device nodes or kernel modules."""
    tree = work / "guest"
    kernel = tree / "boot" / f"vmlinuz-{KERNEL}"
    config = (tree / "boot" / f"config-{KERNEL}").read_text().splitlines()
    for flag in ("CONFIG_DRM_VIRTIO_GPU=m", "CONFIG_VIRTIO_INPUT=m", "CONFIG_DRM_VIRTIO_GPU_KMS=y"):
        if flag not in config:
            raise ValueError(f"가상 장치 드라이버 누락 {flag}")
    buf = io.BytesIO()
    inode = 0

    def add(name, mode, data=b"", dev=(0, 0)):
        nonlocal inode
        inode += 1
        path = name.encode("ascii") + b"\0"
        fields = (inode, mode, 0, 0, 1, 0, len(data), 0, 0, *dev, len(path), 0)
        buf.write(b"070701" + b"".join(b"%08x" % n for n in fields) + path)
        buf.write(b"\0" * (-buf.tell() % 4))
        buf.write(data)
        buf.write(b"\0" * (-buf.tell() % 4))

    for folder in ("bin", "dev", "proc", "sys", "root", "modules"):
        add(folder, stat.S_IFDIR | 0o755)
    add("dev/console", stat.S_IFCHR | 0o600, dev=(5, 1))
    add("bin/busybox", stat.S_IFREG | 0o755, (tree/"usr/bin/busybox").read_bytes())
    add("bin/sh", stat.S_IFLNK | 0o777, b"busybox")
    found = {}
    for path in (tree/"usr/lib/modules"/KERNEL/"kernel").rglob("*.ko.xz"):
        name = path.name.removesuffix(".ko.xz")
        if name in MODULES:
            if name in found:
                raise ValueError("중복 모듈 " + name)
            found[name] = path
    for number, name in enumerate(MODULES):
        if name not in found:
            raise ValueError("누락 모듈 " + name)
        add(f"modules/{number:02}-{name}.ko", stat.S_IFREG | 0o600,
            lzma.decompress(found[name].read_bytes()))
    for source, name in (("guest-init", "init"), ("viewer-qa", "viewer-qa")):
        add(name, stat.S_IFREG | 0o755, (HERE/source).read_bytes().replace(b"\r\n", b"\n"))
    add("TRAILER!!!", 0)
    archive = work / "runtime.cpio.gz"
    archive.write_bytes(gzip.compress(buf.getvalue(), compresslevel=1, mtime=0))
    return kernel, archive


def qemu_environment(work, hidden):
    root = work/"environment/usr"
    lib = root/"lib/x86_64-linux-gnu"
    # The VM does not inherit host credentials, cloud settings or audio device variables.
    env = {"HOME": str(work), "TMPDIR": str(work), "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8",
           "PATH": str(root/"bin") + ":/usr/bin:/bin",
           "LD_LIBRARY_PATH": f"{lib}:{lib}/pulseaudio",
           "QEMU_MODULE_DIR": str(lib/"qemu"),
           "SDL_RENDER_DRIVER": "software", "SDL_AUDIODRIVER": "dummy"}
    if hidden:
        env.update(SDL_VIDEODRIVER="dummy", XDG_RUNTIME_DIR=str(work))
    else:
        for name in ("DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XAUTHORITY"):
            if name in os.environ:
                env[name] = os.environ[name]
        env["SDL_VIDEODRIVER"] = "x11" if env.get("DISPLAY") else "wayland"
    return env


def dimensions(value):
    """Accept a requested virtual EDID size. Only the guest can verify its current mode."""
    m=re.fullmatch(r"([1-9][0-9]{2,3})\s*[xX×]\s*([1-9][0-9]{2,3})",value.strip())
    if not m:
        raise ValueError("해상도는 1280x720처럼 정수 두 개로 입력하세요.")
    width,height=map(int,m.groups())
    if not (320<=width<=4096 and 240<=height<=4096 and width*height<=4096*2160):
        raise ValueError("해상도 범위를 확인하세요. 가로 320~4096, 세로 240~4096, 최대 8,847,360픽셀입니다.")
    return width,height


def boot(work, base, *, hidden=False, memory=2048,resolution=DEFAULT_DISPLAY,fullscreen=False):
    """Create a new copy-on-write block device backed by a read-only raw image."""
    work = work.resolve()
    width,height=dimensions(resolution)
    display="sdl,gl=off,show-cursor=on"
    if fullscreen and not hidden:
        display+=",full-screen=on"
    if not work.is_dir() or work.stat().st_uid != os.getuid() or work.stat().st_mode & 0o077:
        raise ValueError("본인만 읽을 수 있는 임시 디렉터리가 필요합니다.")
    verify_raw(base)
    base = base.resolve()
    kernel, archive = initramfs(work)
    env = qemu_environment(work, hidden)
    overlay = work/"changes.qcow2"
    if os.path.lexists(overlay):
        raise ValueError("이미 사용 중인 가상 작업 폴더입니다.")
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", str(base), overlay.name],
                   check=True, env=env, cwd=work)
    metadata = json.loads(subprocess.check_output(
        ["qemu-img", "info", "--output=json", "-f", "qcow2", overlay.name], cwd=work, env=env))
    if (metadata["full-backing-filename"] != str(base) or metadata["backing-filename-format"] != "raw"
            or metadata["virtual-size"] != IMAGE_BYTES or metadata["format"] != "qcow2"):
        raise ValueError("가상 쓰기 계층 검사 실패")
    flags = "console=ttyAMA0 root=/dev/vda2 rw panic=1 loglevel=3 systemd.show_status=no "
    flags += "systemd.unit=deskpet.target deskpet.viewer=1 vt.global_cursor_default=0 "
    flags += f"quiet splash plymouth.ignore-serial-consoles deskpet.viewport={width}x{height}"
    args = [
        "qemu-system-aarch64", "-machine", "virt,gic-version=3", "-cpu", "cortex-a76",
        "-accel", "tcg,thread=multi", "-smp", "4", "-m", str(memory), "-name", "DeskPet OS 1.0.2 - Momo (Rust)",
        "-nodefaults", "-no-user-config", "-nic", "none", "-audiodev", "none,id=silent",
        "-monitor", "none", "-serial", "file:console.log", "-L", str(work/"environment/usr/share/qemu"),
        "-sandbox", "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
        "-display", display,
        "-device", f"virtio-gpu-pci,xres={width},yres={height},max_outputs=1",
        "-device", "virtio-keyboard-pci", "-device", "virtio-tablet-pci",
        "-object", "rng-builtin,id=random", "-device", "virtio-rng-pci,rng=random",
        "-kernel", str(kernel), "-initrd", str(archive),
        "-append", flags + (" deskpet.qa=1" if hidden else ""),
        "-drive", f"if=virtio,format=qcow2,file={overlay.name},cache=writeback",
    ]
    if hidden:
        args += ["-qmp", "unix:qmp.sock,server=on,wait=off"]
    return subprocess.Popen(args, env=env, cwd=work, stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL)
