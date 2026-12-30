#!/usr/bin/env python3
"""Offline comparison of the DeskPet release archives with signed APT source snapshots.

Use trusted distro keyrings supplied separately. This checks release-time content,
not whether a historical index is current enough for use in an APT configuration.
"""
import argparse
import gzip
import hashlib
import json
import lzma
import re
import subprocess
import tempfile
import zipfile
from contextlib import ExitStack
from pathlib import Path
from urllib.parse import quote

from verify_release import N, filehash, require, verify_sources

EVIDENCE = Path(__file__).resolve().parents[1] / "evidence"
INVENTORY = EVIDENCE / "distribution"
CHANNELS = {
    "debian-trixie": "https://deb.debian.org/debian",
    "debian-trixie-security": "https://deb.debian.org/debian-security",
    "debian-trixie-updates": "https://deb.debian.org/debian",
    "raspberrypi-trixie": "https://archive.raspberrypi.com/debian",
    "ubuntu-noble": "https://archive.ubuntu.com/ubuntu",
    "ubuntu-noble-security": "https://archive.ubuntu.com/ubuntu",
    "ubuntu-noble-updates": "https://archive.ubuntu.com/ubuntu",
}


def field(record, name):
    values = re.findall(r"^" + re.escape(name) + r": ([^\n]+)$", record, re.M)
    require(len(values) == 1, "Missing or ambiguous field " + name)
    return values[0]


def hashes(record, name):
    """Read just the continuation lines of the specified checksum field."""
    parts = re.split(r"^" + re.escape(name) + r":[ \t]*\n", record, flags=re.M)
    require(len(parts) == 2, "Missing or ambiguous " + name)
    rows = {}
    for line in parts[1].splitlines():
        if not line.startswith((" ", "\t")):
            break
        digest, size, filename = line.split()
        require(re.fullmatch("[a-f0-9]{64}", digest) and filename not in rows, "Bad " + name)
        rows[filename] = digest, int(size)
    require(rows, "Empty " + name)
    return rows


def verify_index(notes, metadata, keyrings, home):
    channel = metadata["channel"]
    family = channel.split("-", 1)[0]
    filename = "Sources.gz" if family == "raspberrypi" else "Sources.xz"
    path = "main/source/" + filename
    require(metadata["path"] == path, "Unexpected index path")
    base = "indexes/" + channel + "."
    signed = notes.read(base + "InRelease")
    require(hashlib.sha256(signed).hexdigest() == metadata["inReleaseSha256"], channel)
    # gpgv receives one explicit family-specific keyring. Parse its verified output only.
    verified = subprocess.run(
        ["gpgv", "--homedir", home, "--keyring", keyrings[family], "--output", "-", "-"],
        input=signed, capture_output=True, timeout=60,
    )
    if verified.returncode:
        raise ValueError("InRelease verification failed for " + channel + "\n" +
                         verified.stderr.decode("utf8", "replace")[-600:])
    text = verified.stdout.decode("utf8")
    suite = field(text, "Suite" if family == "ubuntu" else "Codename")
    require(channel == family + "-" + suite, "Unexpected distribution " + channel)
    blob = notes.read(base + filename)
    digest = hashlib.sha256(blob).hexdigest()
    require(hashes(text, "SHA256")[path] == (digest, len(blob))
            and digest == metadata["indexSha256"], "Unexpected signed index " + channel)
    unpack = gzip.decompress if filename.endswith(".gz") else lzma.decompress
    return unpack(blob).decode("utf8", "replace")


def compare_source(source, record, archive):
    name, version = source["name"], source["version"]
    channel = source["channel"]
    family = channel.split("-", 1)[0]
    directory = field(record, "Directory")
    require(source["directory"] == directory, "Source directory " + name)
    expected = hashes(record, "Checksums-Sha256")
    files = source["files"]
    require(len(expected) == len(files), "Source file count " + name)
    actual = {}
    descriptors = []
    for item in files:
        filename = item["name"]
        suffix = directory + "/" + filename
        require(item["member"] == family + "/" + suffix and
                item["url"] == CHANNELS[channel] + "/" + quote(suffix, safe="/+~._-"),
                "Unexpected source path " + name)
        actual[filename] = item["sha256"], item["size"]
        if filename.endswith(".dsc"):
            descriptors.append(item)
    require(actual == expected and len(descriptors) == 1, "Source index mismatch " + name)
    desc = descriptors[0]
    descriptor = archive.read(desc["member"]).decode("utf8", "replace")
    require(field(descriptor, "Source") == name and field(descriptor, "Version") == version,
            "Descriptor name or version " + name)
    del actual[desc["name"]]
    require(hashes(descriptor, "Checksums-Sha256") == actual, "Descriptor contents " + name)


def check(root, keyrings):
    assets = json.loads((INVENTORY / "all-assets.json").read_bytes())
    expected = {N + suffix + ".zip" for suffix in ("-notices", "-sources-debian", "-sources-pi-ubuntu")}
    require(len(assets) == 3 and {a["name"] for a in assets} == expected, "Unexpected archive set")
    downloads = {}
    for item in assets:
        path = root / item["name"]
        require(path.stat().st_size == item["bytes"] and filehash(path) == item["sha256"],
                "Different archive " + path.name)
        downloads[path.name] = item["sha256"]
    verify_sources(root, downloads)
    with ExitStack() as stack:
        home = stack.enter_context(tempfile.TemporaryDirectory(prefix="deskpet-gpgv-"))
        bundles = {k: stack.enter_context(zipfile.ZipFile(root / k)) for k in downloads}
        notes = bundles[N + "-notices.zip"]
        data = {}
        for label in ("inventory", "notice-map", "source-map", "built-using"):
            member = label + ".json"
            data[label] = json.loads(notes.read(member))
            require(data[label] == json.loads((INVENTORY / member).read_bytes()), "Index " + label)
        index = data["inventory"]["indexes"]
        require(len(index) == len(CHANNELS) and {i["channel"] for i in index} == set(CHANNELS),
                "Incorrect channels")
        installed = {p["binary"] + ":" + p["architecture"]: p["version"]
                     for p in data["notice-map"] if p["scope"] == "operating-system"}
        require(len(installed) == 712, "Duplicate installed package")
        for version in ("1.0.3", "1.0.4", "1.0.5"):
            expected = json.loads((EVIDENCE / version / "packages-final.json").read_bytes())
            require(installed == expected, "Installed package mismatch " + version)
        rows = data["source-map"]
        waiting = {(s["channel"], s["name"], s["version"]): s for s in rows}
        require(len(waiting) == len(rows), "Duplicate source")
        verified = {}
        for info in index:
            channel = info["channel"]
            verified[channel] = 0
            text = verify_index(notes, info, keyrings, home)
            for paragraph in text.split("\n\n"):
                if not paragraph.strip():
                    continue
                key = (channel, field(paragraph, "Package"), field(paragraph, "Version"))
                item = waiting.pop(key, None)
                if item is not None:
                    compare_source(item, paragraph, bundles[item["asset"]])
                    verified[channel] += 1
            print("Verified", channel, verified[channel], "referenced sources", flush=True)
        require(not waiting, "Missing indexed sources " + str(list(waiting)[:3]))
        return {"verifiedInRelease": len(index), "installedPerVersion": len(installed),
                "verifiedDescriptors": len(rows), "indexedByChannel": verified,
                "sourceFiles": data["inventory"]["distinctSourceFiles"],
                "exceptions": data["inventory"]["sourceArchiveExceptions"]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path, help="Folder with the three distribution ZIPs")
    for distro in ("debian", "raspberrypi", "ubuntu"):
        parser.add_argument("--" + distro, type=Path, required=True, help="Trusted archive keyring")
    options = parser.parse_args()
    trusted = {k: getattr(options, k).resolve(strict=True) for k in ("debian", "raspberrypi", "ubuntu")}
    require(all(p.is_file() for p in trusted.values()), "Expected keyring files")
    print(json.dumps(check(options.archives, trusted), sort_keys=True))
