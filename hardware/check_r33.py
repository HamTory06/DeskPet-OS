#!/usr/bin/env python3
"""Read-only inspection of the R3.3 handoff. Python 3.11+ standard library.

No design code is executed. The optional manufacturer comparisons accept only
the two pinned STEP revisions below. This is not a general CAD loader.
"""
from __future__ import annotations

import argparse
import ast
import csv
import hashlib
import io
import itertools
import json
import math
import re
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile
from bisect import bisect_left, bisect_right
from collections import Counter
from pathlib import Path
from urllib.request import urlopen


BASE = Path(__file__).resolve().parent
PINNED = {
    "BOM.csv": "82df68dcb1d44891f97e104382acd9d7aeb5a540e7c590ef4690e1dd1420c144",
    "wiring.csv": "c87b6d69c6f0cefe03a4cb5cd17ff7e4065de172cf6a4b5bd881422b3e399d9c",
    "face.svg": "8877da149e58c5bf273aa11dee4ae59fab479732eb3c1e4a0983dbbb060549c2",
}
RELEASE = "8abb2d6e91365fe9a41057272d7671dcf5be7d0e74dadcd100eeb3b404078b6c"
PANEL_URL = "https://www.waveshare.net/w/upload/a/a5/4inch_DSI_LCD_3D.zip"
PANEL_SHA = "0a4252efe6424ac931ece35e49aa18f0822f233501b55921e3e925e42bd4746b"
STEP_SHA = "b3c6a1d6bee45e0f3f53563d93b8ff1c9fc03eeb846dc22afd9d68c859a0bee5"
AUDIO_URL = "https://files.seeedstudio.com/wiki/respeakerv3/ReSpeakerLitev1.1.step"
AUDIO_SHA = "4a9585d0177dbcfc0efa7d740c8731d0848484c89ee47e4a0cc919afd65d1528"
STL_IDS = "B01 B02 B03 H01 H02 H03 H04 H05 T00".split()
NAMES = sorted([
    *PINNED, "gasket.svg", "rear-tabs.svg", "DeskPet-R3.3.glb", "DeskPet-R3.3.scad",
    *(f"STL/{n}.stl" for n in STL_IDS),
    *(f"{n}.csv" for n in "audit fit insertion mesh open_area parts plug-fit".split()),
    *(f"source/{n}.py" for n in "air assembly audit core export3 fit geom model pathcheck".split()),
])
C6, S6 = math.cos(math.pi / 30), math.sin(math.pi / 30)
C12, S12 = math.cos(math.pi / 15), math.sin(math.pi / 15)


def check(condition, detail):
    if not condition:
        raise ValueError(detail)


def near(actual, expected, tolerance, label):
    check(abs(actual - expected) <= tolerance, f"{label} / {actual:.6f} vs {expected:.6f}")


def rounded(values, places=4):
    return [round(x, places) for x in values]


def digest(path):
    with path.open("rb") as fh:
        return hashlib.file_digest(fh, "sha256").hexdigest()


def verify_release(root):
    checksum = hashlib.sha256()
    for name in NAMES:
        file = root / name
        check(file.is_file() and file.resolve().is_relative_to(root), name)
        checksum.update(f"{digest(file)}  {name}\n".encode())
    check(checksum.hexdigest() == RELEASE, "원본 R3.3 검사 파일 32개 중 다른 버전이 있습니다.")
    return checksum.hexdigest()


def rows(root, name):
    with (root / (name + ".csv")).open(encoding="utf-8-sig", newline="") as fh:
        reader = csv.reader(fh)
        next(reader)
        return list(reader)


def keyed(root, name):
    entries = rows(root, name)
    result = {r[0]: r[1:] for r in entries}
    check(len(result) == len(entries), f"{name} 중복 ID")
    return result


def local_contract():
    for name, expected in PINNED.items():
        check(digest(BASE / name) == expected, f"{name} 원본과 다름")
    parts, links = keyed(BASE, "BOM"), keyed(BASE, "wiring")
    labels = {"PS1": "27W", "P01": "Pi 5 4GB", "SD": "32GB A2", "P05": "Active Cooler",
              "L01": "21687", "C01": "Module 3 Standard", "A01": "reSpeaker Lite USB",
              "A02": "1374 AT42QT1010", "A03": "3968", "C-CBL": "Camera Cable",
              "L-CBL": "Display Cable"}
    for code, label in labels.items():
        check(label in parts[code][0] and parts[code][1] == "1", code)
    check(all("300mm" in parts[n][0] for n in ("C-CBL", "L-CBL")), "FPC 길이")
    expected = {"IN": ("PS1", "Pi 5 USB-C"), "FAN": ("Pi 5 FAN", "Active Cooler"),
                "DSI": ("CAM/DISP1", "Waveshare DSI"), "CSI": ("CAM/DISP0", "Camera Module 3"),
                "AUDIO": ("Pi USB-A", "reSpeaker Lite USB"), "SPK": ("SPK±", "3968"),
                "TOUCH": ("1·6·11", "AT42QT1010")}
    check(set(links) == set(expected), "배선 구성")
    for code, (a, b) in expected.items():
        check(a in links[code][0] and b in links[code][1], code)
    check("BCM17" in links["TOUCH"][2] and "3.3V" in links["TOUCH"][2], "터치 전압과 핀")
    check("동시 외부 급전 금지" in links["AUDIO"][2] and "GND와 묶지 않음" in links["SPK"][2],
          "오디오 전원과 스피커 극성")
    svg = ET.parse(BASE / "face.svg").getroot()
    cut, opening = svg.findall(".//{*}rect")
    lens = svg.find(".//{*}circle")
    check(cut.get("width") == "119" and cut.get("height") == "87", "전면창")
    viewport = [float(opening.get(k)) for k in ("width", "height")]
    check(viewport == [88.2, 53.6], "표시창")
    near(float(opening.get("x")) + viewport[0] / 2, 59.5, .001, "마스크 중심 X")
    near(float(opening.get("y")) + viewport[1] / 2, 43.5 + 10.35, .001, "마스크 중심 Y")
    near(float(lens.get("r")) * 2, 15.3, .001, "카메라 창")
    return {"bom_lines": len(parts), "nets": len(links), "external_power_inputs": 1,
            "face_opening_mm": viewport, "lens_window_diameter_mm": 15.3}


def world(p):
    x, y, z = p
    y, z = y * C12 + z * S12, -y * S12 + z * C12
    return x * C6 - z * S6, y, x * S6 + z * C6 + 107


def local(p):
    x, y, z = p
    z -= 107
    x, z = x * C6 + z * S6, -x * S6 + z * C6
    return x, y * C12 - z * S12, y * S12 + z * C12


def bounds(points):
    axes = list(zip(*points))
    return tuple(map(min, axes)), tuple(map(max, axes))


def dimensions(box):
    return tuple(hi - lo for lo, hi in zip(*box))


def glb(root):
    parts = keyed(root, "parts")
    check({k for k, v in parts.items() if v[-2] == "Y"} == set(STL_IDS) - {"T00"}, "조립 STL 목록")
    check(not any(re.search("모터|귀|servo|motor", v[0], re.I) for v in parts.values()), "구동 부품")
    with (root / "DeskPet-R3.3.glb").open("rb") as fh:
        magic, ver, total, length, kind = struct.unpack("<4sIII4s", fh.read(20))
        check((magic, ver, kind) == (b"glTF", 2, b"JSON"), "GLB 헤더")
        doc = json.loads(fh.read(length))
        n_data, kind = struct.unpack("<I4s", fh.read(8))
        data = memoryview(fh.read())
        check(kind == b"BIN\0" and total == fh.tell() and n_data == len(data), "GLB 크기")
    nodes = doc["nodes"]
    roots = doc["scenes"][doc["scene"]]["nodes"]
    children = [i for n in roots for i in nodes[n]["children"]]
    check(sorted(children + roots) == list(range(len(nodes))), "GLB 노드 연결")
    check(not any({"translation", "matrix", "rotation", "scale"} & n.keys() for n in nodes),
          "지원하지 않는 GLB 좌표 변환")

    def array(i, vector):
        a = doc["accessors"][i]
        view = doc["bufferViews"][a["bufferView"]]
        size, flag, shape = (12, 5126, "VEC3") if vector else (4, 5125, "SCALAR")
        check((a["componentType"], a["type"]) == (flag, shape), "GLB 접근자")
        offset = view["byteOffset"]
        size *= a["count"]
        check(offset + size <= len(data) and view["byteLength"] == size, "GLB 배열 크기")
        return data[offset:offset + size]

    extent, triangles, vertices = {}, 0, 0
    for index in children:
        node = nodes[index]
        mesh = doc["meshes"][node["mesh"]]
        key = mesh["name"].split(" · ")[0]
        check(node["name"] == mesh["name"] and key not in extent, "GLB 부품명")
        prim, = mesh["primitives"]
        positions = array(prim["attributes"]["POSITION"], True)
        normals = array(prim["attributes"]["NORMAL"], True)
        indices = array(prim["indices"], False)
        count = len(positions) // 12
        check(len(normals) == len(positions) and len(indices) % 12 == 0 and
              max(i for (i,) in struct.iter_unpack("<I", indices)) < count, f"{key} 인덱스")
        vertices += count
        triangles += len(indices) // 12
        # The original exporter stores X,Z,-Y in metres. Read real vertices, not cached min/max.
        lo, hi = bounds((1000 * x, -1000 * y, 1000 * z) for x, z, y in struct.iter_unpack("<3f", positions))
        extent[key] = (lo, hi)
        actual = (*dimensions((lo, hi)), *((a+b)/2 for a, b in zip(lo, hi)))
        for value, reported in zip(actual, parts[key][2:8]):
            near(value, float(reported), .0011, f"{key} parts.csv")
    check(set(extent) == set(parts) and len(parts) == 86, "GLB 조립 목록")
    box = bounds(itertools.chain.from_iterable(extent.values()))
    size = dimensions(box)
    near(box[0][2], -1, .001, "발 패드")
    check(size[2] <= 170, "조립 높이 초과")
    return {"parts": len(parts), "vertices": vertices, "triangles": triangles,
            "size_mm": rounded(size), "height_margin_mm": round(170 - size[2], 4)}, extent


def review_csv(root, extent):
    fit = rows(root, "fit")
    items = set(itertools.chain.from_iterable(r[:2] for r in fit))
    pairs = {frozenset(row[:2]) for row in fit}
    check(len(items) == 28 and items <= extent.keys() and len(pairs) == len(fit) == math.comb(28, 2)
          and all(len(pair) == 2 for pair in pairs), "간섭 비교 대상")
    counts = Counter(row[2] for row in fit)
    check(counts == {"sampled": 54, "bounds separated": 324}, "간섭 분류")
    check(all(0 <= float(row[3]) <= .05 for row in fit), "겹침 0.05 mm 초과")
    isolated = 0
    for a, b, method, _ in fit:
        amin, amax = extent[a]
        bmin, bmax = extent[b]
        separate = any(amin[k] > bmax[k] + .08 or bmin[k] > amax[k] + .08 for k in range(3))
        check(separate == (method == "bounds separated"), f"{a}/{b} GLB 경계 분류")
        if separate:
            isolated += 1
    insertion = rows(root, "insertion")
    check(Counter(r[0] for r in insertion) == {"LCD 1": 121, "LCD 2": 22, "LCD 3": 34, "M2.5": 4},
          "삽입 단계")
    way = [(0, 48, 0), (0, -11.5, 0), (0, -11.5, -10.35), (0, -27.65, -10.35)]
    for i, (start, end) in enumerate(itertools.pairwise(way), 1):
        pts = [tuple(map(float, r[1:4])) for r in insertion if r[0] == f"LCD {i}"]
        check(pts[0] == start and pts[-1] == end and
              all(math.dist(a, b) <= .5001 for a, b in itertools.pairwise(pts)), "삽입 경로")
    check({tuple(map(float, r[1:4])) for r in insertion if r[0] == "M2.5"}
          == set(itertools.product((-30, 19), (1, 17), (-52,))), "체결부")
    plugs = rows(root, "plug-fit")
    for label, sign in (("power 15x25x9", 1), ("audio 9.3x14x10", -1)):
        check([float(r[2]) for r in plugs if r[0] == label] == [i * sign for i in range(41)], label)
    check(len(plugs) == 82 and all(0 <= float(r[-1]) <= .05 for r in insertion + plugs), "삽입 겹침")
    return {"pairs": len(fit), "reported_sampled": counts["sampled"],
            "reported_separated": counts["bounds separated"], "glb_aabb_separated": isolated,
            "peak_reported_mm": max(float(r[-1]) for r in fit + insertion + plugs),
            "lcd_steps": len(insertion) - 4, "bolt_axes": 4, "plug_steps": len(plugs)}


def paths(root):
    source = (root / "source/assembly.py").read_text(encoding="utf-8-sig")
    # Read literal points only. Importing the original generators would create a rebuild directory.
    routes, = [ast.literal_eval(n.iter.args[0]) for n in ast.parse(source).body
               if isinstance(n, ast.For) and isinstance(n.iter, ast.Call)
               and isinstance(n.iter.func, ast.Name) and n.iter.func.id == "enumerate"
               and isinstance(n.iter.args[0], ast.List) and len(n.iter.args[0].elts) == 5]
    model = (root / "source/model.py").read_text(encoding="utf-8-sig")
    check("tunnel=p(-5.5,9,-53,36,15,20,5,0,2)" in model and
          "p(31.3,47,11.5,17.4,24,11.4,3.05,0)" in model, "통로와 베젤")
    check("b(x,-27.6,-9,5.6,17.8,59,.7) for x in [-55.5,55.5]" in model and
          "b(x,34.8,21,2.5,6,29,.45) for x in [-45,45]" in model, "LCD 레일과 오디오 가이드")
    result = {}
    for i, (label, _, trunk, end) in enumerate(routes):
        pts = list(trunk) + [world(p) for p in end]
        length = sum(math.dist(a, b) for a, b in itertools.pairwise(pts))
        row = {"label": label, "centerline_mm": round(length, 3)}
        if i < 3:
            nominal = (300, 300, 200)[i]
            check(length < nominal, f"{label} 중심선 길이")
            row["nominal_minus_line_mm"] = round(nominal - length, 3)
        if trunk:
            a, b = [(a, b) for a, b in itertools.pairwise(map(local, pts)) if a[2] <= -52 <= b[2]][0]
            t = (-52 - a[2]) / (b[2] - a[2])
            x, y = (a[k] + t * (b[k] - a[k]) for k in (0, 1))
            # 36 × 15 mm rounded slot R5 at the mating plane. Clearance is for a line only.
            dx, dy = abs(x + 5.5) - 13, abs(y - 9) - 2.5
            clearance = 5 - math.hypot(max(0, dx), max(0, dy)) - min(0, max(dx, dy))
            check(clearance > 0, f"{label} 중심선 통로 이탈")
            row.update(neck_xy_mm=rounded((x, y), 3), line_clearance_mm=round(clearance, 3))
        result[f"W{i}"] = row
    return result


def vents(root):
    scad = (root / "DeskPet-R3.3.scad").read_text(encoding="utf-8-sig")
    check(set(re.findall(r'pick=="([A-Z][0-9]{2})"', scad)) == set(STL_IDS), "SCAD 선택부")
    check(scad.count("translate([0,0,107.0]) rotate([0,-6,0]) rotate([-12,0,0])") == 5, "SCAD 머리 각도")

    def grid(x, z, nx, nz, pitch):
        for j in range(-nz, nz + 1):
            for i in range(-nx, nx + 1 - j % 2):
                yield x + pitch * (i + (j % 2) / 2), z + pitch * j * math.sqrt(3) / 2

    holes = [
        [(x, z, 1.15) for x, z in grid(0, 24, 9, 5, 3.45) if not (x > 17.5 and z < 22)],
        [(x, z, 1.10) for s in (-1, 1) for x, z in grid(s * 36.5, -18, 3, 5, 3.4)],
        [(x, z, 1.05) for s in (-1, 1) for x, z in grid(s * 32, 21, 3, 3, 3.1)],
        [(x, z, 1.10) for x, z in grid(0, -20, 6, 6, 3.25) if x*x + (z+20)**2 < 17.5**2],
    ]
    for part, y, h, expected in (("B02", 44, 37, holes[0]), ("H05", 41, 6, sum(holes[1:], []))):
        section = scad.split(f'pick=="{part}"')[1].split("if(pick")[0]
        cuts = re.findall(rf"translate\(\[([^,]+),{y},([^\]]+)\]\) rotate\(\[90,0,0\]\) "
                          rf"cylinder\(h={h},r=([^,]+),center=true,\$fn=64\);", section)
        actual = [tuple(map(float, c)) for c in cuts]
        check(len(actual) == len(expected) and
              all(min(math.dist(p, q) for q in actual) < .0001 for p in expected), "SCAD 타공")
    stats = []
    for entry, circles in zip(rows(root, "open_area"), holes, strict=True):
        label, previous, count, diameter, raw, _, measured, minimum, delta = entry
        check(int(count) == len(circles) and float(diameter) == 2 * circles[0][2], label)
        near(sum(math.pi*r*r for x, z, r in circles), float(raw), .006, label)
        near(100 * (float(measured) / float(previous) - 1), float(delta), .06, label)
        stats.append({"group": label, "holes": int(count), "diameter_mm": float(diameter),
                      "nominal_mm2": float(raw), "reported_mm2": float(measured),
                      "reported_min_mm2": float(minimum), "gain_percent": float(delta)})
    return holes, stats


def triangles(path):
    record = struct.Struct("<12x9f2x")
    with path.open("rb") as fh:
        (count,) = struct.unpack("<80xI", fh.read(84))
        check(path.stat().st_size == 84 + count * record.size, f"{path.stem} STL 크기")
        while block := fh.read(32768 * record.size):
            for row in record.iter_unpack(block):
                yield row[:3], row[3:6], row[6:]


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return y*w - z*v, z*u - x*w, x*v - y*u


def sub(a, b):
    return a[0]-b[0], a[1]-b[1], a[2]-b[2]


def dot(a, b):
    return a[0]*b[0] + a[1]*b[1] + a[2]*b[2]


class Sweep:
    """Exact triangle/box separating axes on a straight axis-aligned swept envelope.

    The clearance is the minimum uniform enlargement of the box to touch a triangle
    (L-infinity distance). A negative sign indicates overlap with the model.
    """
    def __init__(self, name, center, half):
        self.name = name
        self.center = center
        self.half = half
        self.lo = sub(center, half)
        self.hi = tuple(a + b for a, b in zip(center, half))
        self.gap = math.inf

    def test(self, a, b, c):
        lo, hi = self.lo, self.hi
        margin = max(min(a[0], b[0], c[0])-hi[0], lo[0]-max(a[0], b[0], c[0]))
        if margin >= self.gap:
            return
        for i in (1, 2):
            margin = max(margin, min(a[i], b[i], c[i])-hi[i], lo[i]-max(a[i], b[i], c[i]))
            if margin >= self.gap:
                return
        a, b, c = sub(a, self.center), sub(b, self.center), sub(c, self.center)
        edges = (sub(b, a), sub(c, b), sub(a, c))
        axes = [cross(edges[0], edges[1])]
        for x, y, z in edges:
            axes.extend(((0, z, -y), (-z, 0, x), (y, -x, 0)))
        for axis in axes:
            scale = sum(map(abs, axis))
            if scale < 1e-15:
                continue
            values = dot(axis, a), dot(axis, b), dot(axis, c)
            support = dot(self.half, tuple(map(abs, axis)))
            margin = max(margin, (max(min(values), -max(values)) - support) / scale)
        self.gap = min(self.gap, margin)


class Projection:
    """Opaque triangle projection on XZ. Integer bitsets represent 0.05 mm pixels."""
    def __init__(self):
        self.bits = [0] * 1840  # [-65,65] × [-46,46] mm

    def cover(self, a, b, c):
        if max(a[1], b[1], c[1]) <= 26:
            return
        (z, x), (u, y), (v, w) = sorted(((p[2]+46)*20-.5, (p[0]+65)*20-.5) for p in (a, b, c))
        if abs((u-z)*(w-x) - (v-z)*(y-x)) <= 1e-8:
            return
        start, end = max(0, math.ceil(z)), min(1839, math.floor(v))
        if end < start:
            return
        left = (w-x)/(v-z)
        top = (y-x)/(u-z) if u > z else 0
        bottom = (w-y)/(v-u) if v > u else 0
        for line in range(start, end+1):
            x0 = x + left * (line-z)
            x1 = x + top * (line-z) if line < u else y + bottom * (line-u)
            if x0 > x1:
                x0, x1 = x1, x0
            low = max(0, math.ceil(x0 - 1e-9))
            high = min(2599, math.floor(x1 + 1e-9))
            if low <= high:
                self.bits[line] |= ((1 << (high-low+1)) - 1) << low

    def clear(self, holes):
        areas = []
        for x, z, radius in holes:
            cx, cz, r = (x+65)*20-.5, (z+46)*20-.5, radius*20
            count = 0
            for j in range(math.ceil(cz-r), math.floor(cz+r)+1):
                dx = math.sqrt(max(0, r*r - (j-cz)**2))
                low, high = math.ceil(cx-dx), math.floor(cx+dx)
                mask = ((1 << (high-low+1)) - 1) << low
                count += (mask & ~self.bits[j]).bit_count()
            areas.append(count / 400)
        return sum(areas), min(areas)


def inspect_stl(path, audit, mesh, screen=None, sweeps=()):
    points, edges, parents = {}, {}, []

    def find(i):
        while parents[i] >= 0:
            if parents[parents[i]] >= 0:
                parents[i] = parents[parents[i]]
            i = parents[i]
        return i

    def join(a, b):
        a, b = find(a), find(b)
        if a == b:
            return
        if parents[a] > parents[b]:
            a, b = b, a
        parents[a] += parents[b]
        parents[b] = a

    n, volume6 = 0, 0.
    for a, b, c in triangles(path):
        n += 1
        ids = []
        for p in (a, b, c):
            index = points.get(p)
            if index is None:
                index = points[p] = len(points)
                parents.append(-1)
            ids.append(index)
        i, j, k = ids
        join(i, j)
        join(j, k)
        for u, v in ((i, j), (j, k), (k, i)):
            code, direction = ((u << 32) | v, 1) if u < v else ((v << 32) | u, -1)
            prev = edges.get(code)
            if prev is None:
                edges[code] = direction
            elif prev == -direction:
                edges[code] = 0
            else:
                raise ValueError(f"{path.stem} 중복 또는 방향 오류 모서리")
        normal = cross(sub(b, a), sub(c, a))
        if not dot(normal, normal) > 1e-20:
            raise ValueError(f"{path.stem} 퇴화 삼각형")
        volume6 += dot(a, normal)
        if screen:
            screen.cover(a, b, c)
        for sweep in sweeps:
            sweep.test(a, b, c)

    code = path.stem
    connected = sum(1 for p in parents if p < 0)
    unmatched = sum(1 for value in edges.values() if value)
    check(connected == 1 and unmatched == 0, f"{code} 연결체 또는 열린 모서리")
    check([n, len(points), connected, unmatched] == list(map(int, audit[:4])) and
          [len(points), n] == list(map(int, mesh[:2])), f"{code} 꼭짓점 및 삼각형")
    check(volume6 > 0 and math.isfinite(volume6), f"{code} 방향 및 부피")
    near(volume6 / 6000, float(mesh[2]), .006, f"{code} 체적")
    del edges, parents
    low = tuple(min(p[i] for p in points) for i in range(3))
    high = tuple(max(p[i] for p in points) for i in range(3))
    size = dimensions((low, high))
    for width, expected in zip(size, audit[4:], strict=True):
        near(width, float(expected), .001, f"{code} 크기")
    if code.startswith("H"):
        low = [math.inf] * 3
        high = [-math.inf] * 3
        for point in points:
            for i, v in enumerate(world(point)):
                low[i] = min(low[i], v)
                high[i] = max(high[i], v)
    return (low, high), {"part": code, "vertices": len(points), "facets": n, "components": connected,
                         "unmatched_edges": unmatched, "size_mm": rounded(size),
                         "volume_cm3": round(volume6 / 6000, 3)}


def solids(root, extent, holes, stats, log):
    audit, mesh = keyed(root, "audit"), keyed(root, "mesh")
    check(audit.keys() == mesh.keys() == set(STL_IDS), "STL 9종")
    body, head = Projection(), Projection()
    # Sweeps include every intermediate position between each endpoint.
    lcd = [Sweep("lcd_1", (0, 18.25, 0), (52.185, 36.25, 32.72)),
           Sweep("lcd_2", (0, -11.5, -5.175), (52.185, 6.5, 37.895)),
           Sweep("lcd_3", (0, -19.575, -10.35), (52.185, 14.575, 32.72))]
    power = Sweep("power", (31.3, 67.6, 11.5), (7.5, 32.5, 4.5))
    audio = Sweep("audio", (-49.25, 7.5, 0), (4.65, 7., 25.))
    tests = {"H01": lcd, "B02": [power, audio], "B03": [power]}
    screens = {"B02": body, "B03": body, "H01": head, "H02": head, "H05": head}
    results, assembly = [], dict(extent)
    for key in STL_IDS:
        log("STL " + key)
        box, result = inspect_stl(root / "STL" / (key + ".stl"), audit[key], mesh[key],
                                  screens.get(key), tests.get(key, ()))
        results.append(result)
        if key != "T00":
            assembly[key] = box
    size = dimensions(bounds(itertools.chain.from_iterable(assembly.values())))
    check(size[2] <= 170, "실제 STL 조립 높이 초과")
    for projection, circles, entry in zip([body, head, head, head], holes, stats, strict=True):
        area, minimum = projection.clear(circles)
        near(area, entry["reported_mm2"], .05, entry["group"])
        near(minimum, entry["reported_min_mm2"], .01, entry["group"])
        entry.update(recomputed_mm2=round(area, 3), min_hole_mm2=round(minimum, 3))
    margins = {s.name: round(s.gap, 5) for s in (*lcd, power, audio)}
    check(all(math.isfinite(x) and x >= -.05 for x in margins.values()), "명목 치수 삽입 간섭")
    return {"stl": results, "facets": sum(r["facets"] for r in results),
            "assembly_mm": rounded(size), "height_margin_mm": round(170 - size[2], 4),
            "sweep_clearance_Linf_mm": margins}


def pinned_data(source, url, expected):
    """Use only the official HTTPS address or a local file. Nothing is installed."""
    limit = 8_000_000
    if source == "official":
        with urlopen(url, timeout=20) as response:
            blob = response.read(limit)
    else:
        with Path(source).open("rb") as fh:
            blob = fh.read(limit)
    check(hashlib.sha256(blob).hexdigest() == expected, "제조사 파일 버전 또는 해시 불일치")
    return blob


def step_assembly(data, capture=()):
    """Apply the nested assembly placements, including repeated components."""
    entities = {int(n): expr.strip() for n, expr in re.findall(
        r"#([0-9]+)\s*=\s*([^;]+);", data.decode("latin1"), re.S)}
    check(any("SI_UNIT(.MILLI.,.METRE.)" in v for v in entities.values()), "STEP 단위")

    def ref(index):
        return [int(n) for n in re.findall(r"#([0-9]+)", entities[index])]

    def vector(index):
        return tuple(float(n) for n in entities[index].split("(")[-1].split(")")[0].split(","))

    def placement(index):
        point, z_axis, x_axis = map(vector, ref(index))
        return point, (x_axis, cross(z_axis, x_axis), z_axis)

    transforms = {}
    for index, value in entities.items():
        if "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION" in value:
            child, parent, transform = ref(index)
            origin, aligned = map(placement, ref(transform))
            check(origin == ((0, 0, 0), ((1, 0, 0), (0, 1, 0), (0, 0, 1))), "STEP 기준 프레임")
            transforms.setdefault(parent, []).append((child, aligned))

    def to_world(chain, v):
        for offset, basis in chain:
            v = tuple(offset[i] + sum(v[j] * basis[j][i] for j in range(3)) for i in range(3))
        return v

    shapes, reached = {}, set()

    def visit(index, chain):
        if index in transforms:
            merged = []
            for child, frame in transforms[index]:
                merged.extend(visit(child, (frame, *chain)))
            if index in capture:
                shapes.setdefault(index, []).append(merged)
            return merged
        stack, visited = [index], set()
        while stack:
            current = stack.pop()
            if current not in visited:
                visited.add(current)
                stack.extend(ref(current))
        vertices = [v for v in sorted(visited) if entities[v].startswith("VERTEX_POINT(")]
        reached.update(vertices)
        points = [to_world(chain, vector(ref(v)[0])) for v in vertices]
        shapes.setdefault(index, []).append(points)
        return points

    root, = transforms.keys() - {i for children in transforms.values() for i, _ in children}
    visit(root, ())
    check(reached == {i for i, v in entities.items() if v.startswith("VERTEX_POINT(")}, "미연결 STEP 꼭짓점")
    return shapes


def compare_audio(root, source):
    data = pinned_data(source, AUDIO_URL, AUDIO_SHA)
    shapes = step_assembly(data, capture=(120128,))
    mics = shapes.pop(120128)
    points = [p for copies in shapes.values() for shape in copies for p in shape]
    check(len(shapes) == 87 and len(points) == 15948, "reSpeaker v1.1 부품과 꼭짓점")
    board, = shapes[121248]
    left, right = [tuple((a+b)/2 for a, b in zip(*bounds(mic))) for mic in mics]
    pitch = math.dist(left, right)
    size = dimensions(bounds(points))
    cx, cy, _ = ((a+b)/2 for a, b in zip(*bounds(board)))
    cz = sum(p[2] for p in bounds(points)) / 2
    usb, = shapes[50288]

    def placed(p, sign):
        # Align PCB centre and component stack centre separately. W2 ends at the left.
        # Test both possible board faces towards the back of the enclosure.
        x, y, z = p
        return cx-x, 31.5+sign*(z-cz), 21+sign*(y-cy)

    candidates = {s: [placed(p, s) for p in points] for s in (-1, 1)}
    results = inside_points(root / "STL/H02.stl", candidates[-1] + candidates[1])
    probes = {}
    for sign in (-1, 1):
        lo, hi = bounds(placed(p, sign) for p in usb)
        # Extend the *receptacle's* projected cross-section in a straight line.
        # A real cable plug is not in the STEP file. This is a keep-out test only.
        probe = Sweep("usb_c", ((lo[0]-60)/2, (lo[1]+hi[1])/2, (lo[2]+hi[2])/2),
                      ((lo[0]+60)/2, (hi[1]-lo[1])/2, (hi[2]-lo[2])/2))
        for tri in triangles(root / "STL/H02.stl"):
            probe.test(*tri)
        probes[str(sign)] = {"board_points_inside_H02": sum(p in results for p in candidates[sign]),
                             "gap_to_nominal_guide_x_mm": round(lo[0] + 45 - 2.5/2, 4),
                             "straight_receptacle_projection_hits_H02": probe.gap < 0}
    return {"file_sha256": AUDIO_SHA, "placed_vertices": len(points),
            "pcb_vertex_bounds_mm": rounded(dimensions(bounds(board))),
            "board_and_components_vertex_bounds_mm": rounded(size),
            "extra_depth_vs_model_mm": round(size[2]-10, 4), "microphone_package_pitch_mm": round(pitch, 4),
            "grille_pitch_mm": 64, "lateral_diff_per_side_mm": round((pitch-64)/2, 4),
            "left_usb_c_hypotheses": probes}


def inside_points(stl, points):
    """Cast +Y rays through candidate STEP points and count crossings of the closed STL."""
    intersections = {p: set() for p in points}
    by_x = {}
    for p in intersections:
        by_x.setdefault(p[0], []).append(p)
    keys = sorted(by_x)
    for (x1, y1, z1), (x2, y2, z2), (x3, y3, z3) in triangles(stl):
        first = bisect_left(keys, min(x1, x2, x3))
        last = bisect_right(keys, max(x1, x2, x3))
        if first == last:
            continue
        low, high = min(z1, z2, z3), max(z1, z2, z3)
        a, b, c, d = x2-x1, z2-z1, x3-x1, z3-z1
        det = a*d - b*c
        if abs(det) < 1e-12:
            continue
        for x in keys[first:last]:
            for p in by_x[x]:
                z = p[2]
                if not low <= z <= high:
                    continue
                u = ((x-x1)*d - (z-z1)*c) / det
                if not 0 <= u <= 1:
                    continue
                v = ((z-z1)*a - (x-x1)*b) / det
                if v >= 0 and u+v <= 1:
                    intersections[p].add(round(y1 + u*(y2-y1) + v*(y3-y1), 6))
    check(all(len(ys) % 2 == 0 for ys in intersections.values()), f"{stl.stem} 교차 홀짝 판정 불가")
    return {p for p, ys in intersections.items() if sum(y > p[1] for y in ys) % 2}


def compare_panel(root, source):
    blob = pinned_data(source, PANEL_URL, PANEL_SHA)
    with zipfile.ZipFile(io.BytesIO(blob)) as zf:
        data = zf.read("4inch-dsi-lcd_SKU21687.stp")
    check(hashlib.sha256(data).hexdigest() == STEP_SHA, "공식 SKU21687 STEP 해시 불일치")
    shapes = {k: copies[0] for k, copies in step_assembly(data).items()}
    check(len(shapes) == 7 and sum(map(len, shapes.values())) == 730, "STEP 부품과 꼭짓점 수")
    glass = shapes[3443]
    box = bounds(itertools.chain.from_iterable(shapes.values()))
    width, depth, height = dimensions(box)
    center_x, _, center_z = ((a+b)/2 for a, b in zip(*bounds(glass)))
    front = max(p[1] for p in glass)
    # Select the inner rectangle independently of the outer rounded glass corners.
    inner = [(x, y, z) for x, y, z in glass if abs(z-center_z) < 27]
    aperture = bounds(inner)
    clear_x, _, clear_z = dimensions(aperture)
    near(clear_x, 87, .001, "STEP 내부 창 가로")
    near(clear_z, 52.44, .001, "STEP 내부 창 세로")
    offset = abs(sum(a[0] for a in aperture) / 2 - center_x)
    mask_width = local_contract()["face_opening_mm"][0]
    crop = max(0., offset + (clear_x - mask_width) / 2)
    # Keep the same R3.3 cover-glass centre and front plane. The two landscape
    # rotations flip X or Z with Y so each transform remains a proper rotation.
    candidates = {s: [(s*(x-center_x), -34.15+front-y, -10.35-s*(z-center_z))
                      for x, y, z in itertools.chain.from_iterable(shapes.values())] for s in (-1, 1)}
    combined = candidates[1] + candidates[-1]
    hits = {part: inside_points(root / "STL" / f"{part}.stl", combined)
            for part in ("H01", "H03", "H04")}
    intrusions = {}
    for sign, side in ((1, "H03"), (-1, "H04")):
        samples = candidates[sign]
        contacts = {part: [rounded(p) for p in samples if p in selected]
                    for part, selected in hits.items()}
        intrusions[side] = {"tested_points": len(samples), "inside_points": sum(map(len, contacts.values())),
                            "xyz_mm_by_part": contacts}
    return {"file_sha256": STEP_SHA, "shape_vertices": 730,
            "vertex_bounds_width_height_depth_mm": rounded((width, height, depth)),
            "extra_depth_vs_model_mm": round(depth-13, 4), "window_x_offset_mm": round(offset, 4),
            "max_nominal_rail_shift_mm": round((2*55.5-5.6-width)/2, 4),
            "mask_crop_risk_mm": round(crop, 4), "mask_crop_equivalent_px": round(crop*800/clear_x, 2),
            "landscape_alternatives": intrusions}


def run(root=None, *, quick=False, panel=None, audio=None, log=lambda message: None):
    report = {"contract": local_contract(), "hardware_acceptance": "실물 확인 필요"}
    if root is None:
        check(not panel and not audio and not quick, "전체 검사는 원본 R33 폴더를 지정하세요.")
        report["scope"] = "BOM, 배선, 전면창만"
        return report
    root = Path(root).resolve()
    report["scope"] = "원본, 경로, GLB, CSV, SCAD" + ("" if quick else ", STL 전체")
    report["release_sha256"] = verify_release(root)
    report["glb"], extent = glb(root)
    report["reports"] = review_csv(root, extent)
    report["paths"] = paths(root)
    circles, stats = vents(root)
    report["ventilation"] = stats
    if not quick:
        report["mesh"] = solids(root, extent, circles, stats, log)
    report["warnings"] = [
        "간략화한 Active Cooler와 실제 부품 크기, FFC 폭·곡률·단자 방향을 확인하세요.",
        "R3.3 LCD 외곽 두께 13mm 가정은 후면 부품과 배선 여유를 보증하지 않습니다.",
    ]
    if panel:
        report["panel"] = compare_panel(root, panel)
        report["panel"]["interference_candidate"] = any(
            m["inside_points"] for m in report["panel"]["landscape_alternatives"].values())
        if report["panel"]["interference_candidate"]:
            report["warnings"].append("제조사 STEP 후면 돌출부와 고정 바 사이에 간섭 후보가 있습니다.")
        if report["panel"]["mask_crop_risk_mm"] > 0:
            report["warnings"].append("창 중심이 치우쳐 한쪽 화면이 일부 가려질 수 있습니다.")
    else:
        report["warnings"].append("제조사 STEP과 고정 바 비교는 생략했습니다.")
    if audio:
        report["respeaker"] = compare_audio(root, audio)
        report["warnings"].append("오디오 보드의 후면 돌출부와 마이크 음향 포트 위치를 대조하세요.")
        if any(m["straight_receptacle_projection_hits_H02"]
               for m in report["respeaker"]["left_usb_c_hypotheses"].values()):
            report["warnings"].append("USB-C 소켓 단면을 곧게 연장하면 H02를 만납니다. 실제 플러그와 배선을 대조하세요.")
    else:
        report["warnings"].append("제조사 오디오 보드 STEP 비교는 생략했습니다.")
    return report


def main():
    parser = argparse.ArgumentParser(description="R3.3 자료를 읽기 전용으로 대조합니다.")
    parser.add_argument("r33", nargs="?", type=Path, help="압축 해제한 원본 R33 폴더. 생략 시 동봉 표만 검사")
    parser.add_argument("--quick", action="store_true", help="대용량 STL 위상·투영 및 삽입 경로 재계산 생략")
    parser.add_argument("--panel-zip", metavar="ZIP", help="Waveshare 21687 STEP ZIP 경로. official이면 제조사에서 메모리로 읽음")
    parser.add_argument("--audio-step", metavar="STP", help="Seeed reSpeaker Lite v1.1 STEP 경로. official이면 제조사에서 메모리로 읽음")
    parser.add_argument("--strict-fit", action="store_true", help="제조사 패널 간섭·가림 후보 발견 시 종료 코드 2")
    options = parser.parse_args()
    if options.strict_fit and not options.panel_zip:
        parser.error("--strict-fit에는 --panel-zip이 필요합니다.")
    try:
        report = run(options.r33, quick=options.quick, panel=options.panel_zip, audio=options.audio_step,
                     log=lambda msg: print(msg, file=sys.stderr, flush=True))
    except (OSError, ValueError, KeyError, IndexError, struct.error, zipfile.BadZipFile) as exc:
        print(f"검사 실패 · {exc}", file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2, ensure_ascii=False))
    if options.strict_fit and (report["panel"]["interference_candidate"] or report["panel"]["mask_crop_risk_mm"] > 0):
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
