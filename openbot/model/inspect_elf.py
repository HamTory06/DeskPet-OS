"""Check the exact arm64 service ABI without executing the target binary."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import struct
import sys

from inputs import MODEL, PINS, checked, require


COMMAND = [
    "/opt/deskpet-model/llama-server",
    "--model", "/opt/deskpet-model/" + MODEL["name"],
    "--alias", "qwen3-momo", "--host", "/run/deskpet-model/model.sock",
    "--offline", "--no-webui", "--no-ui-mcp-proxy", "--no-slots", "--no-warmup",
    "--device", "none", "--gpu-layers", "0", "--parallel", "1",
    "--threads", "3", "--threads-batch", "3", "--threads-http", "2",
    "--ctx-size", "8192", "--no-repack", "--flash-attn", "on",
    "--cache-type-k", "q8_0", "--cache-type-v", "q8_0",
    "--batch-size", "256", "--ubatch-size", "128",
    "--cache-ram", "0", "--n-predict", "192", "--reasoning", "off",
    "--temp", "0", "--seed", "27", "--jinja", "--log-disable",
]
EXPECTED_LIBS = sorted([
    "libgomp.so.1", "libstdc++.so.6", "libm.so.6", "libgcc_s.so.1",
    "libc.so.6", "ld-linux-aarch64.so.1",
])


def inspect(data):
    require(len(data) >= 64 and data.startswith(b"\x7fELF\x02\x01\x01"), "Expected ELF64 LE")
    require(struct.unpack_from("<HHI", data, 16) == (3, 183, 1), "Expected an AArch64 PIE")
    table, = struct.unpack_from("<Q", data, 32)
    stride, count = struct.unpack_from("<HH", data, 54)
    require(stride == 56 and count < 128 and table + stride * count <= len(data), "Program headers")
    loads = []
    dynamic, interp = [], None
    relro = stack = False
    for n in range(count):
        kind, flags, start, va, _, size, memory, alignment = struct.unpack_from(
            "<IIQQQQQQ", data, table + stride * n
        )
        require(start + size <= len(data), "Segment exceeds executable")
        if kind == 1:  # PT_LOAD
            require(memory >= size and flags & 3 != 3, "Unexpected writable executable segment")
            for page in (4096, 16384, 65536):
                require(alignment % page == 0 and alignment >= page and (start-va) % page == 0,
                        f"ELF load segment incompatible with {page} byte pages")
            loads.append(dict(offset=start, address=va, bytes=size, align=alignment, flags=flags))
        elif kind == 2:  # PT_DYNAMIC
            require(size % 16 == 0, "Malformed dynamic table")
            dynamic = list(struct.iter_unpack("<QQ", data[start:start+size]))
        elif kind == 3:
            interp = data[start:start+size].rstrip(b"\0").decode("ascii")
        elif kind == 0x6474E551:
            stack = flags == 6
        elif kind == 0x6474E552:
            relro = size > 0
    require(loads and relro and stack, "Missing load, GNU_RELRO or non-executable stack segment")
    require(interp == "/lib/ld-linux-aarch64.so.1", "Wrong arm64 interpreter")
    dt = dict(dynamic)
    require(dt.get(30, 0) & 8 and dt.get(0x6FFFFFFB, 0) & 0x08000000,
            "Expected eager binding and a position independent executable")
    require(15 not in dt and 29 not in dt, "RPATH or RUNPATH is not allowed")
    require(5 in dt and 10 in dt and 0 < dt[10] <= len(data), "Dynamic string table missing")
    strings = None
    for load in loads:
        offset = dt[5] - load["address"]
        if 0 <= offset <= load["bytes"] - dt[10]:
            start = load["offset"] + offset
            strings = data[start:start + dt[10]]
    require(strings is not None, "Unmapped dynamic strings")
    libs = sorted(strings[i:].partition(b"\0")[0].decode("ascii") for k, i in dynamic if k == 1)
    require(libs == EXPECTED_LIBS, f"Unexpected runtime requirements: {libs}")
    for option in COMMAND:
        if option.startswith("--"):
            require(option.encode() + b"\0" in data, f"Missing option {option}")
    for marker in [b"llama-brand", b"_app/immutable/", b"LlamaSans.", b"/run/deskpet10/"]:
        require(marker not in data, "Unexpected bundled asset or local build path")
    require(PINS["llama"]["commit"][:9].encode() + b"\0" in data, "Source ID missing")
    return {
        "sha256": hashlib.sha256(data).hexdigest(), "size": len(data), "machine": "AArch64",
        "interp": interp, "needed": libs, "load_segments": loads,
        "page_alignment_checked_bytes": [4096, 16384, 65536],
        "option_strings_checked": [s for s in COMMAND if s.startswith("--")],
    }


if __name__ == "__main__":
    binary = checked(Path(sys.argv[1]), PINS["server"])
    print(json.dumps(inspect(binary.read_bytes()), indent=2))
