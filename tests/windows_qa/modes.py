"""Read-only PNG checks for the shipped renderer, with no window or host display changes.

Only the --render CLI is executed. The image input consists solely of the app's
own synthetic scenes. Requires 64-bit Windows Python 3.11+ and its standard library.
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
from statistics import median
import struct
import subprocess
import sys
import time
import zlib


BASE = "800x480"
MODES = (
    BASE, "320x240", "480x800", "1127x677", "1920x1080", "1024x1024", "640x480", "800x600",
    "1024x600", "1024x768", "1280x720", "1280x800", "1366x768", "1600x900", "1920x1200",
    "2560x1440", "3440x1440", "3840x2160", "720x1280", "1080x1920",
    "5120x1440", "1440x5120",
)
LANGS = ("ko", "en", "ja", "zh-CN")
ALL = (
    "welcome face dock wifi api settings privacy connections search health system book editor calendar "
    "chat keyboard permissions alert housing touch gateway oauth headers claude gemini lmstudio ollama "
    "control abilities listening speaking ai-openbot ai-local ai-local-ready"
).split()
CORE = (
    "welcome dock settings control abilities face chat keyboard permissions calendar book connections touch "
    "editor alert headers ai-openbot ai-local ai-local-ready api"
).split()
BOUNDARY = ("321x241", "4096x2160", "2160x4096", "4096x240", "320x4096",
            "5120x240", "320x5120", "5120x1728", "1728x5120")
BOUNDARY_SCENES = ("face", "dock", "settings", "touch")
CONTROL_MODES = ("640x480", "1024x768", "1280x720", "3440x1440",
                 "480x800", "720x1280", "1080x1920", "1024x1024")
INVALID = ("319x240", "320x239", "5121x240", "320x5121", "5120x1729", "1729x5120", "5120x2880", "4096x2161", "2161x4096",
           "0x0", "0800x480", "800X480", "auto", "800x480x2")
LOCAL_TEXT = {"welcome": "welcome", "dock": "dock0", "settings": "panel_label",
              "control": "control_header", "abilities": "header", "chat": "reply",
              "keyboard": "cancel", "permissions": "heading", "calendar": "date_header",
              "book": "item", "connections": "window", "touch": "instructions",
              "ai-openbot": "window", "ai-local": "local_note", "ai-local-ready": "local_note",
              "headers": "window", "editor": "edit_title", "alert": "alert_heading", "api": "intro"}
WINDOWS = frozenset("settings book chat connections privacy search health system gateway oauth headers "
                    "claude gemini lmstudio ollama ai-openbot ai-local ai-local-ready".split())
EVIDENCE_SCENES = (
    "800x480/welcome.png", "800x480/settings.png", "800x480/aspect.png",
    "800x480/ai-openbot.png", "800x480/ai-local.png", "800x480/ai-local-ready.png",
    "320x240/settings.png", "640x480/abilities-ja.png", "800x600/chat-en.png",
    "1024x600/headers.png", "1024x768/book.png", "1280x720/control.png",
    "1280x800/permissions-en.png", "1366x768/settings.png", "1600x900/editor.png",
    "1920x1080/settings-en.png", "1920x1200/calendar-zh-CN.png", "2560x1440/dock.png",
    "3440x1440/settings.png", "3440x1440/abilities.png", "3840x2160/welcome.png",
    "5120x1440/settings.png", "1440x5120/welcome.png",
    "480x800/welcome.png", "480x800/settings.png", "480x800/control.png",
    "720x1280/keyboard-zh-CN.png", "720x1280/ai-local-ready-ja.png",
    "1080x1920/aspect.png", "1080x1920/calendar-en.png", "1080x1920/touch.png",
    "1127x677/settings.png", "1024x1024/calendar.png",
)


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def digest(path):
    with path.open("rb") as fh:
        return hashlib.file_digest(fh, "sha256").hexdigest()


def version(path):
    """Read the fixed version resource from this exact binary without executing it."""
    dll = c.WinDLL("version")
    dll.GetFileVersionInfoSizeW.argtypes = (c.c_wchar_p, c.c_void_p)
    dll.GetFileVersionInfoW.argtypes = (c.c_wchar_p, c.c_uint, c.c_uint, c.c_void_p)
    dll.VerQueryValueW.argtypes = (c.c_void_p, c.c_wchar_p, c.c_void_p, c.c_void_p)
    size = dll.GetFileVersionInfoSizeW(str(path), None)
    if not 0 < size <= 2**20:
        return None
    data = c.create_string_buffer(size)
    ptr, length = c.c_void_p(), c.c_uint()
    require(dll.GetFileVersionInfoW(str(path), 0, size, data), "unable to read version")
    require(dll.VerQueryValueW(data, "\\", c.byref(ptr), c.byref(length)) and length.value >= 24,
            "missing fixed version")
    numbers = struct.unpack("<6I", c.string_at(ptr, 24))
    require(numbers[0] == 0xFEEF04BD, "invalid version data")

    def fmt(a, b):
        return f"{a>>16}.{a&65535}.{b>>16}.{b&65535}"

    return {"file": fmt(*numbers[2:4]), "product": fmt(*numbers[4:6])}


def timestamp():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def name(scene, language):
    return scene if language == "ko" else f"{scene}-{language}"


def jobs(with_aspect=False):
    for mode in MODES:
        for scene in (ALL if mode == BASE else CORE):
            for language in LANGS:
                yield mode, scene, language
        if with_aspect:
            for language in LANGS:
                yield mode, "aspect", language
    for scene in ALL:
        for language in LANGS:
            yield "default", scene, language
    for mode in BOUNDARY:
        for scene in BOUNDARY_SCENES:
            yield mode, scene, "ko"


def png_header(path):
    with path.open("rb") as f:
        require(f.read(8) == b"\x89PNG\r\n\x1a\n", "not a PNG")
        length = path.stat().st_size
        kinds = []
        info = None
        while f.tell() < length:
            size, kind = struct.unpack(">I4s", f.read(8))
            require(size + f.tell() + 4 <= length, "chunk overflow")
            data = f.read(size)
            require(zlib.crc32(kind + data) == struct.unpack(">I", f.read(4))[0], "CRC mismatch")
            kinds.append(kind)
            if kind == b"IHDR":
                info = struct.unpack(">IIBBBBB", data)
        require(kinds[0] == b"IHDR" and kinds[-1] == b"IEND" and b"IDAT" in kinds, "missing chunk")
        require(info and info[2] == 8 and info[3] in (2, 6), "need RGB or RGBA")
        return info[:2]


def save(path, data):
    temp = path.with_suffix(".new")
    temp.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(temp, path)


def dimensions(mode):
    return tuple(map(int, (BASE if mode == "default" else mode).split("x")))


class Decoder:
    """Load only on-disk PNG data using the OS decoder. No screen or window DC."""
    class Start(c.Structure):
        _fields_ = [("version", c.c_uint), ("debug", c.c_void_p),
                    ("background", c.c_int), ("codecs", c.c_int)]

    class Data(c.Structure):
        _fields_ = [("width", c.c_uint), ("height", c.c_uint), ("stride", c.c_int),
                    ("format", c.c_int), ("scan", c.c_void_p), ("reserved", c.c_size_t)]

    def __enter__(self):
        dll = c.WinDLL("gdiplus")
        ptr = c.c_void_p
        self.dll = dll
        self.token = c.c_size_t()
        dll.GdiplusStartup.argtypes = (ptr, ptr, ptr)
        dll.GdiplusShutdown.argtypes = (c.c_size_t,)
        dll.GdipCreateBitmapFromFile.argtypes = (c.c_wchar_p, ptr)
        dll.GdipBitmapLockBits.argtypes = (ptr, ptr, c.c_uint, c.c_int, ptr)
        dll.GdipBitmapUnlockBits.argtypes = (ptr, ptr)
        dll.GdipDisposeImage.argtypes = (ptr,)
        options = self.Start(1, None, 0, 1)
        require(dll.GdiplusStartup(c.byref(self.token), c.byref(options), None) == 0, "GDI+ setup")
        return self

    def __exit__(self, *args):
        self.dll.GdiplusShutdown(self.token)

    def decode(self, file, w, h):
        bmp = c.c_void_p()
        require(self.dll.GdipCreateBitmapFromFile(str(file), c.byref(bmp)) == 0, "PNG decode")
        try:
            bounds = (c.c_int * 4)(0, 0, w, h)
            bits = self.Data()
            # PixelFormat32bppARGB, ImageLockModeRead.
            require(self.dll.GdipBitmapLockBits(bmp, bounds, 1, 0x26200A, c.byref(bits)) == 0, "read pixels")
            try:
                require((bits.width, bits.height, bits.stride) == (w, h, 4*w), "unexpected raster")
                return c.string_at(bits.scan, w*h*4)
            finally:
                self.dll.GdipBitmapUnlockBits(bmp, c.byref(bits))
        finally:
            self.dll.GdipDisposeImage(bmp)


def quantize(p):
    return math.floor(p + 0.5)


class Probe:
    """Independent layout checks in logical panel units, measured on physical pixels."""
    def __init__(self, width, height, pixels, layout):
        self.w, self.h = width, height
        self.scale = min(width / 800, height / 480)
        self.l = (width - self.scale * 800) / 2.
        self.t = (height - self.scale * 480) / 2.
        self.upright = width <= height
        self.pad_x = math.floor(self.l/self.scale + 1e-4)
        self.pad_y = math.floor(self.t/self.scale + 1e-4)
        self.extra = min(476, self.pad_y) if self.upright else 0
        self.adaptive = layout != "classic"
        self.full_touch = layout in ("ratio", "adaptive")
        self.flow = layout == "adaptive"
        self.dx = min(180, self.pad_x) if self.adaptive else 0
        self.dy = min(476, self.pad_y) if self.adaptive else 0
        self.stage = (-self.dx, -self.dy, 800+2*self.dx, 480+2*self.dy)
        self.tabbed = self.adaptive and self.upright
        self.pixels = pixels
        self.metrics = {}
        self.issues = []
        self.cautions = []

    def physical(self, box):
        x, y, w, h = box
        left, right = (quantize(self.l + v * self.scale) for v in (x, x+w))
        top, bottom = (quantize(self.t + v * self.scale) for v in (y, y+h))
        require(0 <= left < right <= self.w and 0 <= top < bottom <= self.h, f"probe out of output: {box}")
        return left, top, right, bottom

    def region(self, box, channel=1):
        a, b, u, v = self.physical(box)
        pixels = self.pixels
        raw = b"".join(pixels[(j*self.w+a)*4+channel:(j*self.w+u)*4:4] for j in range(b, v))
        return raw, u-a, v-b

    def text(self, key, box, light=False, level=None):
        """Check contrast and glyph footprint in an area reserved for a text label."""
        data, width, height = self.region(box)
        level = level if level is not None else (149 if light else 162)
        cutoff = bytes(int(v > level if light else v < level) for v in range(256))
        mask = data.translate(cutoff)
        ink = mask.count(1)
        if not ink:
            self.issues.append(key + ": no contrast pixels")
            return
        ymin, ymax = mask.index(1) // width, mask.rindex(1) // width
        xmin, xmax = width, -1
        for y in range(ymin, ymax+1):
            row = mask[y*width:(y+1)*width]
            if 1 in row:
                xmin = min(xmin, row.index(1))
                xmax = max(xmax, row.rindex(1))
        contrast = max(data) - min(data)
        span = xmax - xmin + 1, ymax - ymin + 1
        self.metrics[key] = {"area_px": ink, "span_px": span, "range": contrast,
                             "inset_px": [xmin, ymin, width-1-xmax, height-1-ymax],
                             "ink_mask_sha256": hashlib.sha256(mask).hexdigest()}
        if ink < max(2, 4 * self.scale**2) or span[0] < max(2, 4 * self.scale) or contrast < 33:
            self.issues.append(key + ": insufficient text detail")

    def outer(self, width, height):
        """Read the complete perimeter without modifying or re-encoding the PNG."""
        stride = 4*self.w
        if not width and not height:
            return None
        check = hashlib.sha256()
        if height:
            check.update(self.pixels[:height*stride])
            check.update(self.pixels[-height*stride:])
        if width:
            for i in range(self.h):
                check.update(self.pixels[i*stride:i*stride+4*width])
                check.update(self.pixels[(i+1)*stride-4*width:(i+1)*stride])
        return check.hexdigest()

    def margin(self):
        """The guard is outside all controls and their surrounding shadows."""
        s = self.scale
        return self.outer(max(0, math.floor(self.l - (32+self.dx)*s)),
                          max(0, math.floor(self.t - (32+self.dy)*s)))

    def border(self):
        # Text may be translated or reflowed, but must not leak out at any
        # of the four physical edges. Compare only files from the same scene.
        thickness = max(1, math.floor(2*self.scale))
        return self.outer(thickness, thickness)

    def frame(self):
        """Measure four physical edges by aggregate colour transitions."""
        box = self.physical((10-self.dx, 10-self.dy, 780+2*self.dx, 460+2*self.dy))
        measurements = []
        for side, target in enumerate(box):
            axis = side % 2
            border = self.h if axis else self.w
            radius = max(2, quantize(6*self.scale))
            start, end = (box[0], box[2]) if axis else (box[1], box[3])
            offsets = [quantize(start + (end-start)*p/20) for p in range(3,18)]
            stride = self.w*4 if axis else 4
            contrasts = []
            for edge in range(max(target-radius, 1), min(target+radius+1, border)):
                contrast = []
                for off in offsets:
                    n = 4*(self.w*edge + off) if axis else 4*(self.w*off+edge)
                    contrast.append(sum(abs(self.pixels[n+i]-self.pixels[n+i-stride]) for i in range(3)))
                contrasts.append((median(contrast), -abs(edge-target), edge))
            peak, _, position = max(contrasts)
            measurements.append(position)
            if peak < 18 or abs(position-target) > max(2, self.scale*1.5):
                self.cautions.append(f"frame edge {side} near {target}: observed {position}, contrast {peak}")
        self.metrics["frame"] = {
            "expected": box, "measured": measurements,
            "max_edge_delta_px": max(abs(a-b) for a,b in zip(box, measurements)),
        }

    def green(self, key, box, enabled):
        """Inspect the color of the actual opt-in control in the local AI scenes."""
        region = [self.region(box, c)[0] for c in (2, 1, 0)]
        pixels = sum(g > 125 and g-r > 68 and g-b > 25 for r,g,b in zip(*region))
        self.metrics[key] = {"green_px": pixels, "expected": enabled}
        if (pixels > 65*self.scale**2) != enabled:
            self.issues.append(key + ": unexpected local sharing indicator")

    def sheet(self, scene):
        """Find the light dialog silhouette independently of the background UI.
        Undimmed windows or clipped sheets alter its center, width or height."""
        visible = self.pixels[1::4].translate(bytes(int(i > 217) for i in range(256)))
        if 1 not in visible:
            self.issues.append("no modal surface")
            return
        y0, y1 = visible.index(1)//self.w, visible.rindex(1)//self.w
        x0, x1 = self.w, -1
        for y in range(y0, y1+1):
            row = visible[y*self.w:(y+1)*self.w]
            if 1 in row:
                x0 = min(x0, row.index(1))
                x1 = max(x1, row.rindex(1))
        x1 += 1
        y1 += 1
        center = math.hypot(x0+x1-self.w, y0+y1-self.h)/2
        w, h = (x1-x0)/self.scale, (y1-y0)/self.scale
        self.metrics["sheet"] = {"physical_ltrb": [x0, y0, x1, y1],
                                 "logical_size": [round(w, 1), round(h, 1)],
                                 "center_delta_px": round(center, 3)}
        if center > max(2, self.scale) or min(x0, self.w-x1, y0, self.h-y1) < 1:
            self.issues.append("modal clipping or incomplete dimming")
        if w < 480 or h < 160:
            self.issues.append("modal has insufficient visible area")
        if scene == "aspect":
            self.text("aspect_title", (105, 28, 475, 43))
            for i in range(11):
                x = 116 + (i%2)*292
                y = 95 + (i//2)*61
                self.text("option"+str(i), (x, y, 265, 34), light=i == 0)

    def tabs(self, scene):
        count = 8 if scene == "book" else 7
        selected = 3 if scene == "settings" else 0
        for i in range(count):
            if self.tabbed:
                row, column = divmod(i, 4)
                span = 189
                length = min(4, count - 4*row)
                x = 400 - span*length//2 + column*span
                y = 480 + self.dy - 128 + 56*row
                w, h = 186, 54
            else:
                h = (46 if count == 8 else 50) + min(8, 2*self.dy//count)
                gap = 2 if count == 8 else 5
                x, y, w = 20-self.dx, 77-self.dy + i*(h+gap), 164
            self.text("tab"+str(i), (x+44, y+5, w-48, h-10), light=(selected == i))

    def window_labels(self, scene):
        text = self.text
        x, y = -self.dx, -self.dy
        content_x = x + (10 if self.tabbed else 194)
        content_w = 790+self.dx-content_x
        right = 790+self.dx
        bottom = 470+self.dy - (126 if self.tabbed and scene != "chat" else 0)
        self.frame()
        text("window", (190+x, 17+y, 250, 47))
        if scene in ("book", "settings", "ai-local-ready"):
            self.tabs(scene)
        if scene == "settings":
            text("panel_label", (content_x+74, 87+y, 171, 48))
            if self.full_touch:
                text("dimensions", (right-350, 87+y, 162, 48))
                text("ratio", (right-184, 92+y, 119, 36))
            else:
                text("dimensions", (right-203, 87+y, 183, 48))
            text("mode", (content_x+25, 143+y, 354, 26))
            text("fullscreen", (content_x+25, 206+y, 368, 25))
            text("function_key", (right-167, 214+y, 61, 36))
            text("escape_key", (right-97, 214+y, 61, 36))
        if scene == "chat":
            text("reply", (70+x, 141+y, 610+2*self.dx, 59))
            text("send", (right-139, bottom-57, 107, 31), True)
        if scene in ("connections", "ai-openbot", "ai-local", "ai-local-ready"):
            text("service", (content_x+180, 87+y, 310, 39))
        if scene in ("connections", "ai-openbot"):
            text("model", (content_x+181, 242+y, 243, 42))
        if scene == "ai-openbot":
            text("engine_label", (content_x+24, 193+y, 143, 33))
            text("engine_token", (content_x+24, 300+y, 143, 30))
        if scene in ("ai-local", "ai-local-ready"):
            text("local_model", (content_x+82, 151+y, 249, 35))
            text("local_note", (content_x+82, 183+y, 301, 27), level=175)
            self.green("on_device", (right-100, 274+y, 74, 49), scene=="ai-local-ready")
        if scene == "headers":
            self.scroll_end(content_x, right, y+70, bottom-72)
        if scene in ("connections", "ai-openbot", "headers", "ai-local", "ai-local-ready"):
            half = (content_w - 39)//2
            text("apply", (content_x+half+36, bottom-51, half-24, 30), True,
                 level=204 if scene.startswith("ai-local") else 149)
        if scene == "book":
            text("item", (content_x+109, 134+y, 396, 40))
            text("create", (right-136, 26+y, 109, 29), True)

    def scroll_end(self, content_x, right, top, bottom):
        """The headers fixture requests the end of a long form, including when
        additional vertical space lets every row fit without a scrollbar."""
        viewport = bottom - top
        total = 318 + 129 + 159
        offset = max(0, total-viewport)
        group_y = top + 7 + 318 + 11 - offset
        self.text("custom_headers", (content_x+23, group_y+6, 325, 41))
        self.text("custom_name", (content_x+30, group_y+68, 168, 42))
        roi, span, _ = self.region((right-6, top, 4, viewport))
        rows = [i//span for i in range(0, len(roi), span) if median(roi[i:i+span]) < 214]
        space = max(27, viewport*viewport//total) if offset else 0
        self.metrics["scroll"] = {"offset": offset, "visible_rows_px": len(rows),
                                  "expected_thumb_px": round(self.scale*space, 2)}
        if bool(offset) != bool(rows):
            self.issues.append("headers: scrollbar visibility mismatch")
        elif rows and abs(rows[-1]+1 - self.scale*viewport) > max(4, self.scale*5):
            self.issues.append("headers: scrollbar is not at end")
        elif abs(len(rows)-self.scale*space) > max(4,self.scale*5):
            self.cautions.append("headers: check scrollbar length")

    def keyboard(self, language):
        width = 800+2*self.dx if self.flow else 800
        height = min(620, 480+2*self.dy) if self.flow else 480
        left = (800-width)//2
        top = 480 + (self.dy if self.flow else 0) - height

        def key(x, y, w, h):
            x1, x2 = (left + quantize(i*width/800) for i in (x, x+w))
            y1, y2 = (top + quantize(i*height/480) for i in (y, y+h))
            return x1, y1, x2-x1, y2-y1

        self.text("cancel", key(24,20,76,42))
        self.text("done", key(700,25,69,34), True)
        self.text("letter", key(166,142,72,44))
        # Detect ink for each first-row glyph, including the far left/right
        # keys. No assumption about its language-specific outline is needed.
        dark = []
        for column in range(10):
            x = 20 + column*76 if language == "ja" else 20 + column*766//10
            area = key(x+10, 139, 50, 37 if language=="ja" else 49)
            values, _, _ = self.region(area)
            dark.append(values.translate(bytes(int(i < 168) for i in range(256))).count(1))
        self.metrics["keyboard"] = {"bounds": self.physical((left, top, width, height)),
                                    "ink_per_key_px": dark}
        if not all(dark):
            self.issues.append("keyboard: missing first-row glyph")
        if self.flow and self.upright:
            self.text("keyboard_context", (188-self.dx, 14-self.dy, 238, 49))

    def calendar(self):
        # Synthetic December 2026 starts on Tuesday. The selected 29th belongs
        # to the fifth week and the third column (Sunday first).
        dx, dy = (self.dx,self.dy) if self.flow else (0,0)
        self.text("date_header",(72-dx,4-dy,390,52))
        if self.flow and self.upright:
            header = max(120, min(192, (480 + 2*dy - 600)//4))
            self.text("selected_date",(34, 77-dy+header//2-50, 134, 100))
            gx, gy, gw = 20, 92 - dy + header, 760
            gh = 480 + dy - gy - 17
        else:
            self.text("selected_date",(44-dx, 146, 137, 76))
            gx, gy, gw, gh = 222-dx, 77-dy, 558+2*dx, 386+2*dy
        cw, ch = (gw-19)//7, (gh-56)//6
        filled = 0
        selected = None
        for day in range(42):
            row,col = divmod(day,7)
            cx = gx + 11 + col*cw + (cw-3)//2
            cy = gy + 48 + row*ch + (ch-3)//2
            glyph, _, _ = self.region((cx-20, cy-17, 40, 34))
            filled += min(glyph) < 211
            if day == 30:
                selected = (cx,cy)
        if filled != 42:
            self.issues.append(f"calendar: {filled}/42 populated cells")
        cx, cy = selected
        # Compare the expected day to the measured center of its blue disk.
        radius = max(21, min(36, (min(cw,ch)-13)//2))
        box = cx-radius-2, cy-radius-2, 2*radius+4, 2*radius+4
        raw, w, _ = self.region(box, 2)
        mask = raw.translate(bytes(int(i < 83) for i in range(256)))
        n = mask.count(1)
        if n < 0.4*math.pi*(self.scale*radius)**2:
            self.issues.append("calendar: missing selection")
            return
        start_x, start_y, _, _ = self.physical(box)
        x = start_x+0.5+sum(j*mask[j::w].count(1) for j in range(w))/n
        y = start_y+0.5+sum((j//w)*mask[j:j+w].count(1) for j in range(0,len(mask),w))/n
        err = math.dist((x,y),(self.l+self.scale*cx,self.t+self.scale*cy))
        self.metrics["calendar"]={"visible_cells":filled,"selection_center_delta_px":round(err,3)}
        if err > max(2, self.scale):
            self.cautions.append("calendar: selection center")

    def face(self):
        # Eyes + smile leave a dark surround in the face-only scene. Bounds
        # provide an independent test for stretching, clipping and centering.
        green = self.pixels[1::4]
        mask = green.translate(bytes(int(v >= 185) for v in range(256)))
        require(1 in mask, "missing face")
        top, bottom = mask.index(1)//self.w, mask.rindex(1)//self.w
        left, right = self.w, -1
        for y in range(top, bottom+1):
            line = mask[y*self.w:(y+1)*self.w]
            if 1 in line:
                left = min(left, line.index(1))
                right = max(right, line.rindex(1))
        edges = [left, top, right+1, bottom+1]
        expected = [self.l + 149*self.scale, self.t + 99.5*self.scale,
                    self.l + 651*self.scale, self.t + 336.5*self.scale]
        err = max(abs(a-b) for a,b in zip(expected, edges))
        self.metrics["face"] = {"bounds": edges, "edge_delta_px": round(err, 3)}
        if err > 2 + 0.5*self.scale:
            self.issues.append("face: unexpected physical bounds")
        if min(left, top, self.w-1-right, self.h-1-bottom) <= 0:
            self.issues.append("face: touches the frame")

    def touch_marks(self):
        deviations = []
        px, py = (self.pad_x, self.pad_y) if self.full_touch else (0, 0)
        centers = [(58-px, 58-py), (742+px, 58-py), (400, 240), (58-px, 422+py), (742+px, 422+py)]
        positions = []
        for x, y in centers:
            box = x-35, y-35, 70, 70
            data, width, height = self.region(box)
            left, top, _, _ = self.physical(box)
            mask = data.translate(bytes(int(v < 190) for v in range(256)))
            n = mask.count(1)
            if not n:
                self.issues.append("touch: missing target")
                continue
            tx = sum(j * mask[j::width].count(1) for j in range(width)) / n
            ty = sum(j * mask[j*width:(j+1)*width].count(1) for j in range(height)) / n
            actual = left+tx+0.5, top+ty+0.5
            expected = self.l + self.scale*x, self.t + self.scale*y
            positions.append({"expected": [round(v, 4) for v in expected],
                              "observed": [round(v, 4) for v in actual]})
            deviations.append(round(math.dist(actual, expected), 4))
        self.metrics["mark_delta_px"] = deviations
        self.metrics["centers"] = positions
        if deviations and max(deviations) > 2.0:
            self.issues.append("touch: target center displaced")

    def check(self, scene, language="ko"):
        # Only the app's saved file is read. Alpha and luminance are inspected on
        # the original pixels; this tool does not resample or rewrite screenshots.
        if self.pixels[3::4].count(255) != self.w*self.h:
            self.issues.append("unexpected transparency")
        values = self.pixels[1::4*max(1, self.w//139)]
        self.metrics["green_range"] = max(values)-min(values)
        if self.metrics["green_range"] < 70:
            self.issues.append("uniform output")
        text = self.text
        if scene in ("alert", "permissions", "aspect"):
            self.sheet(scene)
        if scene == "face":
            self.face()
        elif scene == "touch":
            self.touch_marks()
            py = self.pad_y if self.full_touch else 0
            text("instructions", (104, 31-py, 592, 45))
            text("retry", (280, 406+py, 128, 32))
            text("dimensions", (100, 331+py, 600, 43))
        elif scene == "welcome":
            if self.upright:
                height = min(530, max(395, (480 + 2*self.extra)*43//100))
                y = 480 + self.extra-44-height
                text("welcome", (82, y+height*5//100, 636, height*15//100))
                text("language", (518, 49-self.extra, 183, 44))
                text("start", (101, y+height*43//100+10, 484, height*17//100-20), True)
                text("offline", (112, y+height*63//100, 576, height*15//100))
            else:
                text("welcome", (368, 112, 366, 60))
                text("language", (558, 65, 127, 37))
                text("start", (382, 257, 219, 40), True)
                text("offline", (380, 315, 345, 41))
        elif scene == "dock":
            top = self.dy if self.adaptive else self.extra
            y = 480 + top - (141 if self.upright else 119)
            text("status", (55-self.dx, 10-top, 384, 46), True)
            text("center_button", (719+self.dx, 13-top, 51, 41), True)
            for i, x in enumerate((195, 295, 395, 505, 605)):
                text(f"dock{i}", (x-47, y+70, 94, 26), True)
        elif scene in WINDOWS:
            self.window_labels(scene)
        elif scene == "editor":
            text("edit_title", (74, 5, 325, 48))
            text("edit_field", (200, 83, 442, 42))
            text("save", (633, 420, 138, 31), True)
        elif scene == "alert":
            text("alert_heading", (98, 93, 440, 38))
            text("alert_label", (162, 149, 498, 37))
            text("acknowledge", (529, 345, 155, 28), True)
        elif scene == "api":
            text("intro", (86, 32, 322, 48))
            text("finish_intro", (620, 40, 130, 30), True)
        elif scene == "control":
            narrow = self.flow and self.upright
            text("control_header", (91, -110 if narrow else 28, 408, 54))
            text("privacy", (114, 57 if narrow else 179, 180, 40))
            text("capabilities", (138, 360 if narrow else 282, 542, 32))
            text("volume", (63,248,201,35) if narrow else (366,180,201,26))
        elif scene == "abilities":
            dx, dy = (self.dx,self.dy) if self.flow else (0,0)
            text("header", (82-dx, 28-dy, 338, 44))
            text("count", (616+dx, 419+dy, 139, 33), level=176)
            text("entry", (101-dx, 231-dy, 449, 30))
            step = (720+2*dx)//5
            for n in range(5):
                text(f"command{n}", (48-dx+n*step, 124-dy, step-17, 29))
        elif scene == "keyboard":
            self.keyboard(language)
        elif scene == "permissions":
            text("heading", (134, 61, 568, 44))
            text("approval", (95, 122, 601, 69))
            text("accept", (600, 375, 98, 30), True)
        elif scene == "calendar":
            self.calendar()
        return self.issues


def render(args):
    original, output = args.exe.resolve(), args.out.resolve()
    require(original.name.lower() in ("momo.exe", "deskpet-simulator.exe"), "expected a simulator")
    require(digest(original) == args.sha256, "unexpected simulator digest")
    output.mkdir(exist_ok=False, parents=True)
    exe = output / original.name
    shutil.copyfile(original, exe)
    require(digest(exe) == args.sha256, "copy has wrong digest")
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "SystemDrive", "ComSpec") if k in os.environ}
    temp = output / "temp"
    temp.mkdir()
    env.update({k: str(temp) for k in ("TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "HOME")})
    for mode in (*MODES, *BOUNDARY, "default"):
        (output / mode).mkdir()
    planned = list(jobs(args.aspect))
    status = {"started": timestamp(), "exe_sha256": args.sha256, "version": version(exe),
              "modes": MODES, "scenes": ALL,
              "core": CORE, "languages": LANGS, "expected": len(planned), "status": "rendering",
              "boundary_modes": BOUNDARY, "boundary_scenes": BOUNDARY_SCENES, "rejected_modes": [],
              "aspect_dialog": args.aspect,
              "script_sha256": digest(Path(__file__)), "completed": 0, "bytes": 0}
    save(output / "render.json", status)

    def one(item):
        mode, scene, language = item
        key = name(scene, language)
        png = output / mode / f"{key}.png"
        cmd = [str(exe), "--render", key, str(png)]
        if mode != "default":
            cmd.append(mode)
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        t = time.perf_counter()
        proc = subprocess.run(cmd, cwd=output, env=env, startupinfo=startup,
                              creationflags=subprocess.CREATE_NO_WINDOW, timeout=120,
                              stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, stdout=subprocess.PIPE)
        require(proc.returncode == 0, f"renderer failed {mode} {key} exit={proc.returncode}")
        require(png.is_file() and not png.is_symlink() and png_header(png) == dimensions(mode),
                f"bad dimensions {mode} {key}")
        return {"mode": mode, "scene": scene, "language": language,
                "path": png.relative_to(output).as_posix(), "size": png.stat().st_size,
                "sha256": digest(png), "process_ms": round((time.perf_counter() - t) * 1000, 2)}

    try:
        with (output / "files.jsonl").open("x", encoding="utf-8") as fh, ThreadPoolExecutor(max_workers=2) as pool:
            # Keep few requests in flight so an invalid output or size limit stops the run promptly.
            for offset in range(0, len(planned), 12):
                require(status["bytes"] < args.limit_mib * 2**20, "per-run output budget reached")
                for result in pool.map(one, planned[offset:offset+12]):
                    status["bytes"] += result["size"]
                    status["completed"] += 1
                    fh.write(json.dumps(result) + "\n")
                fh.flush()
                save(output / "render.json", status)
                if offset % 120 == 0:
                    print(f"{status['completed']}/{len(planned)} PNG files verified", flush=True)
        require(status["completed"] == len(planned) and digest(exe) == args.sha256, "unfinished run")
        for index, mode in enumerate(INVALID):
            dest = output / f"invalid-{index}.png"
            proc = subprocess.run([str(exe), "--render", "face", str(dest), mode], cwd=output,
                                  env=env, creationflags=subprocess.CREATE_NO_WINDOW, timeout=20,
                                  stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, stdout=subprocess.PIPE)
            require(proc.returncode == 1 and not dest.exists(), f"unexpected invalid-size result: {mode}")
            status["rejected_modes"].append(mode)
        status["profile_files"] = sum(f.is_file() for f in temp.rglob("*"))
        require(not status["profile_files"], "offline renderer wrote unexpected profile data")
        status["status"] = "complete"
    except BaseException:
        status["status"] = "failed"
        raise
    finally:
        status["finished"] = timestamp()
        save(output / "render.json", status)
        print(json.dumps(status), flush=True)


def negative_control(folder, previous, decoder):
    """An older fixed canvas is valid on its own terms. Applied to new layouts,
    its old window edges and mark locations should each be detected as stale."""
    results = []
    for mode in CONTROL_MODES:
        w, h = dimensions(mode)
        for scene in ("settings", "touch"):
            key = f"{mode}/{scene}.png"
            file = folder/key
            require(file.is_file() and not file.is_symlink() and digest(file) == previous[key],
                    "reference control changed")
            probe = Probe(w, h, decoder.decode(file, w, h), "adaptive")
            if scene == "settings":
                probe.frame()
            else:
                probe.touch_marks()
            results.append({"file": key, "sha256": previous[key], "detected": bool(probe.issues or probe.cautions),
                            "observations": probe.issues + probe.cautions})
    return results


def publication(root, info, result, records, before, dest):
    """Copy only synthetic images, relative fixture names and measured data."""
    require(not dest.exists(), "provide a new evidence destination")
    require(not result["failures"], "resolve the reported checks before exporting")
    recorded = {row["path"]: row["sha256"] for row in records}
    previous = {}
    if before and (before/"audit.json").is_file():
        reference = json.loads((before/"audit.json").read_text(encoding="utf-8"))
        require(reference["executable_sha256"] == result["reference_executable_sha256"],
                "reference rasters and measurements come from different binaries")
        previous = reference["observed_frames"]

    def rect_size(rect):
        return [rect[2]-rect[0], rect[3]-rect[1]]

    modes = {}
    for mode in (*MODES, *BOUNDARY):
        frame = result["observed_frames"][mode]
        new = rect_size(frame["measured"])
        row = {"frame_px": new, "max_edge_delta_px": frame["max_edge_delta_px"]}
        if mode in previous:
            old = rect_size(previous[mode]["measured"])
            row.update(previous_frame_px=old,
                       frame_area_change_pct=round(100*(new[0]*new[1]/(old[0]*old[1])-1), 2))
        modes[mode] = row
    evidence = {
        "format": "deskpet-render-check-1",
        "started_utc": info["started"], "completed_utc": result["finished"],
        "sha256": info["exe_sha256"], "version": info.get("version"),
        "renderer_test_sha256": info["script_sha256"], "audit_test_sha256": result["audit_script_sha256"],
        "baseline_sha256": result["reference_executable_sha256"],
        "status": "review" if result["visual_review"] else "passed",
        "scope_ko": "Windows 실행 파일의 --render 기능만 사용했다. 사용자 프로필·실제 계정·키보드 입력·창·모니터 설정은 사용하지 않았다. 장면 속 일정과 모델 설정은 모두 시험용이다.",
        "method_ko": "PNG의 원래 픽셀에서 창 경계, 팝업의 범위와 중심, 글자와 아이콘의 밝기 차이, 달력 셀, 자판 첫 줄, 스크롤 손잡이, 기기 내장 모델 선택 상태를 검사했다. 화면 가장자리의 픽셀은 같은 장면의 네 언어 간에 비교했다.",
        "limits_ko": "값은 저장한 화면에서 측정했다. 실제 터치와 마우스 반응, DPI 전환·전체 화면 동작, 화면 케이블이나 실물 가독성은 별도 검증이 필요하다. 글자 픽셀 검사는 OCR이나 번역 검수가 아니다.",
        "scenes": info["scenes"], "alternate_scenes": info["core"],
        "metrics": {k:v for k,v in result.items() if k not in {
            "observed_frames", "stale_layout_controls", "scope", "started", "finished",
            "audit_script_sha256", "reference_executable_sha256", "executable_sha256"}},
        "geometry": modes,
        "controls_detected": sum(c["detected"] for c in result["stale_layout_controls"]),
        "controls_tested": len(result["stale_layout_controls"]),
        "control_note_ko": "비교용 예전 화면의 설정 창과 터치 표적이 새 배치 기준에 맞지 않는지 별도로 점검했다.",
        "data_files": {k:digest(root/k) for k in ("render.json","audit.json","regression.json",
                                                  "files.jsonl","mode-comparison.json","checks.json")},
        "images": {},
    }
    dest.mkdir(parents=True)
    for key in EVIDENCE_SCENES:
        if key not in recorded:
            continue
        target = dest/key.replace("/", "-")
        shutil.copyfile(root/key, target)
        require(recorded[key] == digest(target), "copied image changed")
        evidence["images"][target.name] = {"source":key, "sha256":recorded[key]}
    for file in ("files.jsonl","regression.json","mode-comparison.json"):
        shutil.copyfile(root/file, dest/file)
        require(evidence["data_files"][file] == digest(dest/file), "copied data changed")
    save(dest/"render-summary.json", evidence)


def audit(args):
    root = args.out.resolve()
    info = json.loads((root/"render.json").read_text(encoding="utf-8"))
    require(info["status"] == "complete", "finish rendering first")
    binaries = [p for p in root.iterdir() if p.name.lower() in ("momo.exe","deskpet-simulator.exe")]
    require(len(binaries)==1 and digest(binaries[0]) == info["exe_sha256"],
            "the test executable must remain the verified copy")
    if "version" in info:
        require(version(binaries[0]) == info["version"], "version data changed")
    else:
        info["version"] = version(binaries[0])
    records = [json.loads(s) for s in (root/"files.jsonl").read_text(encoding="utf-8").splitlines()]
    has_aspect = info.get("aspect_dialog", False)
    planned = list(jobs(has_aspect))
    localized = dict(LOCAL_TEXT)
    if has_aspect:
        localized["aspect"] = "aspect_title"
    require(len(records) == len(planned), "missing render")
    require(info["rejected_modes"] == list(INVALID), "invalid mode checks incomplete")
    checks = {}
    labels = {}
    versions = {}
    margins = {}
    borders = {}
    frame_sizes = {}
    matched = {}
    regression = {}
    failures = []
    warnings = []
    default_same = 0
    active_same = 0
    total_labels = 0
    started = timestamp()
    previous = {}
    controls = []
    previous_digest = None
    if args.baseline and (args.baseline / "files.jsonl").is_file():
        before = json.loads((args.baseline/"render.json").read_text(encoding="utf-8"))
        require(before["status"] == "complete", "baseline run is incomplete")
        previous_digest = before["exe_sha256"]
        previous = {m["path"]: m["sha256"] for m in map(json.loads,
            (args.baseline / "files.jsonl").read_text(encoding="utf-8").splitlines())}
        require({m["path"] for m in records if m["scene"]!="aspect"}.issubset(previous),
                "different baseline coverage")
    with Decoder() as decoder:
        if args.classic_control:
            require(args.layout == "adaptive" and previous, "provide a classic --baseline for the negative control")
            controls = negative_control(args.baseline, previous, decoder)
            for entry in controls:
                if not entry["detected"]:
                    failures.append(f"missed fixed-canvas control: {entry['file']}")
        for row, (mode, scene, lang) in zip(records, planned):
            filename = name(scene, lang) + ".png"
            key = mode + "/" + filename
            path = root/mode/filename
            require(row["path"] == key and not path.is_symlink(), "unexpected path")
            require(digest(path) == row["sha256"] and png_header(path) == dimensions(mode),
                    f"changed render {key}")
            if mode == "default":
                ok = versions[(BASE, scene)][lang] == row["sha256"]
                default_same += int(ok)
                if not ok:
                    failures.append(f"default size mismatch in {filename}")
                continue
            if previous and key in previous:
                matched.setdefault(mode, {"same": [], "changed": []})
                matched[mode]["same" if previous[key] == row["sha256"] else "changed"].append(filename)
            if mode == BASE and scene != "aspect" and args.baseline:
                other = args.baseline / (key if previous else filename)
                require(other.is_file() and not other.is_symlink(), f"missing baseline {filename}")
                regression[filename] = {"previous": digest(other), "current": row["sha256"]}
            versions.setdefault((mode, scene), {})[lang] = row["sha256"]
            width, height = dimensions(mode)
            raster = Probe(width, height, decoder.decode(path, width, height), args.layout)
            for issue in raster.check(scene, lang):
                failures.append(f"{key}: {issue}")
            for issue in raster.cautions:
                warnings.append(f"{key}: {issue}")
            details = {"scale": round(raster.scale, 5), "bounds": raster.physical((0, 0, 800, 480)),
                       "stage": raster.physical(raster.stage), "metrics": raster.metrics}
            if mode not in BOUNDARY:
                details["perimeter_sha256"] = raster.border()
                borders.setdefault((mode, scene), set()).add(details["perimeter_sha256"])
            if scene == "settings":
                frame_sizes[mode] = raster.metrics["frame"]
            if scene in WINDOWS or scene in ("control", "abilities"):
                exterior = raster.margin()
                if exterior:
                    details["outer_pixels"] = exterior
                    reference = margins.setdefault(mode, exterior)
                    if reference != exterior:
                        failures.append(f"{key}: pixels beyond the guarded panel differ")
                    else:
                        active_same += 1
            for k, m in raster.metrics.items():
                if not isinstance(m, dict) or "span_px" not in m:
                    continue
                total_labels += 1
                layout = "upright" if scene == "welcome" and raster.upright else "regular"
                w0, h0 = (s/raster.scale for s in m["span_px"])
                normal = labels.setdefault((scene, lang, k, layout), (w0, h0))
                # Mark substantially smaller text footprints for visual review.
                # Footprint tests do not purport to OCR the glyph content.
                if ((w0 + 2/raster.scale < normal[0]*0.7 and k != "dimensions")
                        or h0 + 2/raster.scale < normal[1]*0.6):
                    warnings.append(f"{key}/{k}: check label extent")
                if 0 in m["inset_px"]:
                    warnings.append(f"{key}/{k}: ink reaches inspection boundary")
            checks[key] = details
            if len(checks) % 200 == 0:
                print("Inspected", len(checks), "images", flush=True)
            del raster
    for (mode, scene), by_lang in versions.items():
        if mode in BOUNDARY:
            continue
        if (scene in CORE or scene == "aspect") and scene != "face" and len(set(by_lang.values())) != len(LANGS):
            failures.append(f"{mode}/{scene}: no visible change for a locale")
        if len(borders[(mode, scene)]) != 1:
            warnings.append(f"{mode}/{scene}: locale-dependent pixels at display edge")
        if scene in localized:
            k = localized[scene]
            labels_at_position = {
                checks[f"{mode}/{name(scene, lang)}.png"]["metrics"].get(k, {}).get("ink_mask_sha256")
                for lang in LANGS
            }
            if len(labels_at_position) != 4 or None in labels_at_position:
                warnings.append(f"{mode}/{scene}: check localized {k} label")
    for mode in MODES:
        for lang in LANGS:
            ai_variants = {versions[(mode, scene)][lang] for scene in ("ai-openbot", "ai-local", "ai-local-ready")}
            if len(ai_variants) != 3:
                failures.append(f"{mode}/{lang}: server and local assistant states are indistinguishable")
    if previous:
        for mode in (*MODES, *BOUNDARY):
            if "face.png" not in matched[mode]["same"]:
                warnings.append(f"{mode}/face: verify the centered face against the baseline")
    changed = [k for k, v in regression.items() if v["previous"] != v["current"]]
    modal = [d["metrics"]["sheet"] for d in checks.values() if "sheet" in d["metrics"]]
    scroll = [d["metrics"]["scroll"] for d in checks.values() if "scroll" in d["metrics"]]
    calendar = [d["metrics"]["calendar"] for d in checks.values() if "calendar" in d["metrics"]]
    frames = [d["metrics"]["frame"] for d in checks.values() if "frame" in d["metrics"]]
    result = {
        "started": started, "finished": timestamp(), "status": "failed" if failures else "passed",
        "executable_sha256": info["exe_sha256"], "audit_script_sha256": digest(Path(__file__)),
        "total_png": len(records), "non_duplicate_inputs": len(checks), "modes": MODES,
        "layout": args.layout, "observed_frames": frame_sizes,
        "aspect_dialog_png": len(MODES)*len(LANGS) if has_aspect else 0,
        "reference_executable_sha256": previous_digest,
        "stale_layout_controls": controls,
        "profile_files": info.get("profile_files"),
        "modal_surfaces": len(modal),
        "max_modal_center_delta_px": max((r["center_delta_px"] for r in modal), default=None),
        "scrollbar_present_at_end": sum(v["offset"] > 0 for v in scroll),
        "scrollbar_not_needed": sum(v["offset"] == 0 for v in scroll),
        "max_frame_edge_delta_px": max(v["max_edge_delta_px"] for v in frames),
        "app_frame_count": len(frames),
        "touch_mark_count": sum(len(d["metrics"].get("centers", [])) for d in checks.values()),
        "first_row_key_glyphs": sum(len(d["metrics"]["keyboard"]["ink_per_key_px"])
                                    for d in checks.values() if "keyboard" in d["metrics"]),
        "calendar_cells": sum(v["visible_cells"] for v in calendar),
        "max_calendar_selection_delta_px": max((v["selection_center_delta_px"] for v in calendar), default=None),
        "boundaries": BOUNDARY, "invalid_modes_rejected": info["rejected_modes"],
        "edge_locale_groups": len(borders),
        "edge_invariant_groups": sum(len(v) == 1 for v in borders.values()),
        "local_profile_state_groups": len(LANGS)*len(MODES),
        "mode_pixel_comparisons": {m: {name: len(v) for name, v in stats.items()} for m, stats in matched.items()},
        "base_scenes": len(ALL), "core_scenes": len(CORE), "languages": LANGS,
        "default_matches_explicit": default_same, "previous_outputs_checked": len(regression),
        "previous_outputs_identical": len(regression) - len(changed), "previous_outputs_changed": changed,
        "consistent_outer_wallpapers": active_same, "outer_wallpaper_modes": len(margins),
        "label_footprints": total_labels, "locale_comparisons": len(localized)*len(MODES),
        "max_face_edge_delta_px": max(d["metrics"]["face"]["edge_delta_px"] for d in checks.values()
                                      if "face" in d["metrics"]),
        "max_touch_mark_center_delta_px": max((max(d["metrics"]["mark_delta_px"]) for d in checks.values()
                                              if d["metrics"].get("mark_delta_px")), default=None),
        "visual_review": warnings, "failures": failures,
        "scope": "Native offline PNG only. Checks size, CRC, opacity, signal, text footprint and key landmarks. "
                 "No live host monitor, physical input, app network, OCR or readability certification.",
    }
    save(root/"checks.json", checks)
    save(root/"regression.json", regression)
    save(root/"mode-comparison.json", matched)
    save(root/"audit.json", result)
    print(json.dumps({k: v if not isinstance(v, (list, dict, tuple)) else len(v) for k, v in result.items()}), flush=True)
    require(not failures, f"Review {len(failures)} diagnostics in audit.json")
    if args.evidence:
        publication(root, info, result, records, args.baseline, args.evidence.resolve())


def main():
    require(sys.platform == "win32" and c.sizeof(c.c_void_p) == 8, "64-bit Windows Python required")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--sha256", type=str.lower)
    parser.add_argument("--limit-mib", type=int, default=1600)
    parser.add_argument("--aspect", action="store_true", help="Include the ratio picker in every language")
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--evidence", type=Path, help="With --audit, export a summary and selected PNGs")
    parser.add_argument("--layout", choices=("classic", "expanded", "ratio", "adaptive"), default="adaptive")
    parser.add_argument("--classic-control", action="store_true",
                        help="Verify detection against a pre-adaptive baseline for settings and touch marks")
    parser.add_argument("--baseline", type=Path)
    args = parser.parse_args()
    if args.audit:
        audit(args)
    else:
        require(args.exe and args.sha256 and 1 <= args.limit_mib <= 2048,
                "require --exe --sha256 and an output budget of 1..2048 MiB")
        render(args)


if __name__ == "__main__":
    main()
