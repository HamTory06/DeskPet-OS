"""Boot an isolated AArch64 VM. Only ordinary project files are block backends."""
from __future__ import annotations
import gzip
import io
import lzma
from pathlib import Path
import re
import stat
import subprocess
import tarfile
import time

HERE = Path(__file__).resolve().parent
# These dependencies are ordered. They belong to the test kernel, never the Pi.
MODULES = ("virtio_blk", "virtio-rng", "failover", "net_failover", "virtio_net",
           "nls_ascii", "nls_cp437", "nls_iso8859-1", "nls_utf8", "fat", "vfat")


def initrd(tree, out):
    """Create a tiny Linux newc initramfs without mknod, loop or binfmt_misc."""
    buf = io.BytesIO()
    inode = 0

    def add(name, mode, data=b"", dev=(0, 0)):
        nonlocal inode
        inode += 1
        name = name.encode("ascii") + b"\0"
        fields = (inode, mode, 0, 0, 1, 0, len(data), 0, 0, *dev, len(name), 0)
        buf.write(b"070701" + b"".join(b"%08x" % x for x in fields) + name)
        buf.write(b"\0" * (-buf.tell() % 4))
        buf.write(data)
        buf.write(b"\0" * (-buf.tell() % 4))

    for sub in ("bin", "dev", "proc", "sys", "root", "modules"):
        add(sub, stat.S_IFDIR | 0o755)
    add("dev/console", stat.S_IFCHR | 0o600, dev=(5, 1))
    add("bin/busybox", stat.S_IFREG | 0o755, (tree/"usr/bin/busybox").read_bytes())
    add("bin/sh", stat.S_IFLNK | 0o777, b"busybox")
    for idx, module in enumerate(MODULES):
        m = list((tree/"usr/lib/modules").rglob(module + ".ko.xz"))
        if len(m) != 1:
            raise ValueError(f"Missing or ambiguous module {module}")
        add(f"modules/{idx:02d}-{module}.ko", stat.S_IFREG | 0o600,
            lzma.decompress(m[0].read_bytes()))
    add("init", stat.S_IFREG | 0o755, (HERE/"init").read_bytes())
    add("TRAILER!!!", 0)
    out.write_bytes(gzip.compress(buf.getvalue(), compresslevel=1, mtime=0))


def pack(files, dst):
    with tarfile.open(dst, "w", format=tarfile.GNU_FORMAT, dereference=True) as ar:
        for name, source in sorted(files.items()):
            if source.is_symlink() or not source.is_file():
                raise ValueError(f"Not regular: {source}")
            info = ar.gettarinfo(str(source), arcname=name)
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mode = 0o644
            info.mtime = 0
            with source.open("rb") as fh:
                ar.addfile(info, fh)


def vm(work, img, mode, files, *, timeout=1200, snapshot=False, mem=3584,
       extra="", marker=None, isolated_link=False, live_log=None, cut_marker=None):
    work, img = Path(work).resolve(), Path(img)
    if not img.is_file() or img.is_symlink() or img.resolve().parent != work:
        raise ValueError("Use an ordinary raw image in the VM work directory")
    if not re.fullmatch(r"[a-z0-9_-]+", mode):
        raise ValueError(mode)
    kernel, = (work/"kernel/boot").glob("vmlinuz-*")
    initrd(work/"kernel", work/"builder.cpio.gz")
    pack(files, work/"payload.tar")
    log = work/(mode+".log") if live_log is None else Path(live_log)
    disk_format = "qcow2" if img.name=="qa-state.qcow2" else "raw"
    # No host drives, sharing or monitor. Normal builds have no NIC.
    # Only the optional Imager viewer test exercises a disconnected user-mode link.
    if isolated_link and (mode!="check" or not snapshot):
        raise ValueError("An isolated link is only for disposable QA")
    network = (["-netdev", "user,id=ui,restrict=on","-device","virtio-net-pci,netdev=ui,romfile="]
               if isolated_link else ["-nic","none"])
    args = [
        "qemu-system-aarch64", "-machine", "virt,gic-version=3", "-accel", "tcg",
        "-cpu", "cortex-a76", "-m", str(mem), "-smp", "4", "-nodefaults",
        "-nographic", "-no-reboot", "-serial", "stdio", "-monitor", "none", *network,
        "-kernel", str(kernel), "-initrd", "builder.cpio.gz",
        "-append", "console=ttyAMA0 panic=1 loglevel=3 root=/dev/vda2 rw deskpet.mode="+mode+" "+extra,
        "-drive", f"if=virtio,format={disk_format},file={img.name},cache=writeback"+(",snapshot=on" if snapshot else ""),
        "-drive", "if=virtio,format=raw,file=payload.tar,readonly=on",
        "-device", "virtio-rng-pci"]
    if not re.fullmatch(r"[a-zA-Z0-9_.-]+", img.name):
        raise ValueError("Unsafe raw file name")
    print(f"Starting AArch64 {mode} VM · {log}", flush=True)
    with log.open("wb" if live_log is None else "xb") as f:
        if cut_marker is not None:
            if (mode!="smoke" or snapshot or disk_format!="qcow2" or isolated_link
                    or not re.fullmatch("RUST_CUT_[A-Z_]+",cut_marker)):
                raise ValueError("Interruption requires a private, disposable guest overlay")
            deadline=time.monotonic()+timeout
            # Kill only the VM created here, never another VM or the host. Its
            # boot disk is the disposable overlay, not the reference image.
            with subprocess.Popen(args,cwd=work,stdin=subprocess.DEVNULL,stdout=f,
                                  stderr=subprocess.STDOUT) as child:
                try:
                    with log.open("rb") as serial:
                        fragment=b""
                        while child.poll() is None and time.monotonic()<deadline:
                            fragment=(fragment+serial.read(1024*1024))[-65536:]
                            if re.search(rb"(?:^|\n)"+cut_marker.encode()+rb"\r*\n",fragment):
                                child.kill()
                                child.wait(timeout=15)
                                return log.read_text(errors="replace")
                            time.sleep(.1)
                    raise RuntimeError("Guest did not reach interruption point: "+cut_marker)
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait(timeout=15)
        else:
            result = subprocess.run(args, cwd=work, stdin=subprocess.DEVNULL,
                                    stdout=f, stderr=subprocess.STDOUT, timeout=timeout)
    output = log.read_text(errors="replace")
    if result.returncode or (marker or "DESKPET_VM_OK "+mode) not in output:
        tail = output.split("TEST START")[-1].split("Stopping ")[0]
        tail = re.sub("ARM_SCREENSHOT_BEGIN.*?ARM_SCREENSHOT_END","[screenshot]",tail,flags=re.S)
        raise RuntimeError(tail[-3100:])
    return output
