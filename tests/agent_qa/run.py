"""Boot the 1.0.5 ARM64 card on a virtual tablet and check Momo's local agent and owner controls."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from trial import Trial, timestamp, require, viewer, vm, VIEWER, RESOLUTION
from observer import VERSION
from verify import verify


def stage(work, alerts):
    prefix, separator, _ = (VIEWER / "viewer-qa").read_text().partition("# A synthetic, empty profile")
    require(separator and all(s in prefix for s in (
        "deskpet.viewer=1", "linux,dummy-virt", "/dev/vda2", "MOMO_QA_MODEL_FILES", "MOMO_QA_READY",
    )), "viewer guest guards")
    probe = (HERE / "observer.py").read_text(encoding="utf8")
    program = prefix + f"export MOMO_AGENT_ALERTS={int(alerts)}\n"
    program += "python3 -I -S -B -u - <<'AGENT_OBSERVER'\n" + probe + "\nAGENT_OBSERVER\n"
    with (work / "viewer-qa").open("x", encoding="utf8") as guest:
        guest.write(program)
    shutil.copyfile(VIEWER / "guest-init", work / "guest-init")


def run_guest(work, base, output, report, alerts):
    stage(work, alerts)
    previous = vm.HERE
    try:
        vm.HERE = work
        process = vm.boot(work, base, hidden=True, memory=3584, resolution=RESOLUTION)
    finally:
        vm.HERE = previous
    try:
        trial = Trial(work, process, output, report)
        try:
            trial.exercise(alerts)
        except Exception:
            if process.poll() is None:
                try:
                    trial.m.capture("incomplete")
                except Exception:
                    pass
            raise
        finally:
            trial.m.close()
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=20)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", "changes.qcow2"],
                   check=True, cwd=work, env=vm.qemu_environment(work, True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--raw-sha256", required=True)
    parser.add_argument("--momo-sha256", required=True)
    parser.add_argument("--packages", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tmp", type=Path, default=Path("/dev/shm"))
    parser.add_argument("--alerts", action="store_true", help="run timer, decline, confirm, restart")
    args = parser.parse_args()
    os.umask(0o077)
    require(sys.platform == "linux" and os.getuid() != 0, "use an unprivileged Linux user")
    require(all(re.fullmatch("[0-9a-f]{64}", code) for code in
                (args.sha256, args.raw_sha256, args.momo_sha256)), "expected hashes")
    image = viewer.ordinary(args.image).resolve(strict=True)
    require(args.tmp.is_dir() and not args.tmp.is_symlink(), "private work parent")
    require(shutil.disk_usage(args.tmp).free > (7 if image.name.endswith(".xz") else 1) << 30,
            "workspace capacity")
    require(not args.out.is_symlink(), "new output directory")
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    report = dict(startUtc=timestamp(), version=VERSION, resolution=RESOLUTION, inputSha256=args.sha256,
                  rawSha256=args.raw_sha256, momoSha256=args.momo_sha256, memoryMiB=3584,
                  physicalDevices=False, externalInterfaces=0, observerSha256=vm.digest(HERE / "observer.py"),
                  input="Virtual tablet in a private overlay. The observer only reads the installed service and preferences.")
    with tempfile.TemporaryDirectory(dir=args.tmp.resolve(), prefix="momo-agent-") as temp:
        work = Path(temp)
        base, compressed, raw = viewer.prepare(work, args.packages.resolve(strict=True), image, args.sha256)
        require((raw, compressed) == (args.raw_sha256, args.sha256), "wrong input")
        run_guest(work, base, output, report, args.alerts)
        require(vm.digest(base) == raw and (image == base or vm.digest(image) == compressed), "changed input")
    report.update(endUtc=timestamp(), originalUnchanged=True, overlayConsistent=True)
    verify(output, report, dict(inputSha256=args.sha256, rawSha256=args.raw_sha256, momoSha256=args.momo_sha256))
    with (output / "receipt.json").open("x", encoding="utf8") as f:
        json.dump(report, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print("AGENT_QA_PASSED", report["scenario"], report["tabletTouches"], len(report["screens"]), flush=True)


if __name__ == "__main__":
    main()
