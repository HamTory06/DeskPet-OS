"""Check that a mixed 1.0.5 download set is rejected. Change in-memory digests only."""
import argparse
import contextlib
import io
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_release as checks


def read_bundles(root):
    product = checks.N
    with contextlib.redirect_stdout(io.StringIO()):
        manifest = root / (product + ".rpi-imager-manifest")
        return {
            "downloads": checks.index(root, "SHA256SUMS"),
            "entry": json.loads(manifest.read_bytes())["os_list"][0],
            "source": checks.members(root / (product + "-source.zip"), product + "-source"),
            "builder": checks.members(root / (product + "-builder.zip"), product + "-builder"),
            "installer": checks.members(root / (product + "-install.tar.gz"), product + "-install"),
            "sim": checks.members(root / "DeskPet-Simulator.zip", "DeskPet-Simulator"),
            "viewer": checks.members(root / "DeskPet-VM-Windows.zip"),
            "agent": checks.members(root / "DeskPet-OpenBot-1.0-win-x64.zip", "DeskPet-OpenBot"),
        }


def check_mixtures(root, original):
    with contextlib.redirect_stdout(io.StringIO()):
        checks.verify_lineage(root, **original)
    # Each test alters a single manifest field or file digest after the successful control.
    swaps = [
        ("source", "rust/system/src/policy.rs", "Agent policy"),
        ("source", "rust/system/src/schema.rs", "Agent policy"),
        ("source", "rust/runtime/src/app/system.rs", "Agent policy"),
        ("source", "rust/panel/src/navigation.rs", "Agent policy"),
        ("source", "rust/agent/src/system_tools.rs", "Agent policy"),
        ("source", "rust/planner/src/commands.rs", "Agent policy"),
        ("source", "evidence/os-catalog.json", "Agent policy"),
        ("source", "evidence/1.0.5/agent/permissions.json", "Agent policy"),
        ("source", "evidence/1.0.5/agent/work/receipt.json", "Agent policy"),
        ("source", "evidence/1.0.5/agent/alerts/receipt.json", "Agent policy"),
        ("source", "tests/agent_qa/owner_cases.json", "Agent policy"),
        ("entry", "description", "Wrong Imager release"),
        ("entry", "extract_sha256", "Boot checks"),
        ("source", "docs/imager.json", "Different public Imager repository"),
        ("source", "tests/verify_package_sources.py", "Different source inventory validator"),
        ("downloads", checks.ARM, "Different public Imager repository"),
        ("downloads", checks.N + "-notices.zip", "Distribution archives"),
        ("downloads", checks.N + "-sources-pi-ubuntu.zip", "Distribution archives"),
        ("downloads", checks.N + "-sources-debian.zip", "Distribution archives"),
        ("downloads", "Verify-Release.ps1", "Published utilities"),
        ("downloads", "DeskPet-VM-Windows.zip", "Verified VM ZIP"),
        ("sim", "DeskPet-Simulator.exe", "Windows simulator"),
        ("sim", "README.md", "Windows simulator"),
        ("builder", "payload/momo", "Native inputs"),
        ("builder", "fixtures/next-momo", "Native inputs"),
        ("builder", "install/install.sh", "Builder sources"),
        ("installer", "payload/deskpet-admin", "On-card installation"),
        ("installer", "README.md", "install documentation"),
        ("viewer", "vm-viewer/Start-DeskPet-VM.exe", "VM launcher"),
        ("viewer", "vm-viewer/viewer-qa", "VM inputs"),
        ("viewer", "docs/PLANNER.md", "VM source and manuals"),
        ("agent", "server.mjs", "OpenBot release"),
        ("agent", "Momo-Start.cmd", "OpenBot release"),
        ("source", "openbot/engine/vendor/LICENSE", "OpenBot release"),
        ("source", "openbot/engine/vendor/agent-langgraph-ts/src/capabilities.ts", "OpenBot upstream lock"),
    ]
    rejected = []
    for family, name, reason in swaps:
        if name not in original[family]:
            raise ValueError("Missing input: " + name)
        sample = {**original, family: {**original[family], name: "0" * 64}}
        try:
            checks.verify_lineage(root, **sample)
        except ValueError as error:
            if not str(error).startswith(reason):
                raise
            rejected.append({"group": family, "file": name, "check": reason})
        else:
            raise AssertionError("Mismatched file accepted: " + name)
    return {"matchedControl": True, "modifiedFilesOnDisk": 0, "rejected": rejected}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    home = args.directory.resolve()
    print(json.dumps(check_mixtures(home, read_bundles(home)), indent=2))
