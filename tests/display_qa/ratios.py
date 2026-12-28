"""Independent fixture calculations for the finite set of advertised display modes."""
from fractions import Fraction
import re


def need(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def dimensions(mode):
    need(isinstance(mode, str) and re.fullmatch(r"[1-9][0-9]{2,3}x[1-9][0-9]{2,3}", mode), "mode syntax")
    w, h = map(int, mode.split("x"))
    need(320 <= w <= 4096 and 240 <= h <= 4096 and w * h <= 4096 * 2160, "mode limits")
    return w, h


def aspect(mode):
    w, h = dimensions(mode)
    hi, lo = max(w, h), min(w, h)
    fraction = Fraction(hi, lo)
    if fraction == Fraction(8, 5):
        a, b = 16, 10
    elif fraction in {Fraction(7, 3), Fraction(64, 27), Fraction(43, 18), Fraction(12, 5)}:
        a, b = 21, 9
    elif (hi, lo) == (1360, 768) or abs(hi - Fraction(16 * lo, 9)) <= 1:
        a, b = 16, 9
    else:
        a, b = fraction.numerator, fraction.denominator
    return f"{b}:{a}" if w < h else f"{a}:{b}"


def nearest(modes, target, initial="800x480"):
    """Compute an independent expected result from the actual, oriented list."""
    w, h = dimensions(initial)
    def distance(mode):
        x, y = dimensions(mode)
        return abs(x * y - w * h)
    candidates = [mode for mode in modes if aspect(mode) == target]
    need(candidates, "requested ratio is absent")
    return min(candidates, key=distance)


def button(index, length):
    need(1 <= index < min(length, 12), "visible choice required")
    height = max(173, min(444, 91 + (length + 1) // 2 * 61))
    first = (480 - height) // 2 + 68 + 26
    return 248 + index % 2 * 292, first + index // 2 * 61


def selection(kind, modes):
    need(modes and modes[0] == "800x480" and len(set(modes)) == len(modes), "initial mode list")
    if kind == "tap":
        target = "1920x1080"
        choices = ["auto", *modes]
        selected = target
    else:
        need(kind in ("aspect", "aspect-agent"), "test flow")
        target = "4:3" if kind == "aspect" else "16:9"
        choices = ["auto", *dict.fromkeys(aspect(mode) for mode in modes)]
        selected = nearest(modes, target)
    need(target in choices, "required option absent")
    w, h = dimensions(selected)
    need(selected != modes[0] and w * h <= 1920 * 1080, "avoid large fixture modes")
    return target, selected, choices


def measured(info):
    size = f"{info['width']}x{info['height']}"
    return {**info, "aspectRatio": aspect(size),
            "supportedRatios": list(dict.fromkeys(map(aspect, info["modes"])))}


def catalogue(head, rotation):
    """Independent expectation from all compositor timings, including duplicate refresh rates."""
    current, = [entry for entry in head["modes"] if entry.get("current")]
    modes = []
    for item in [current, *head["modes"]]:
        w, h = item["width"], item["height"]
        if rotation in (90, 270):
            w, h = h, w
        value = f"{w}x{h}"
        if 320 <= w <= 4096 and 240 <= h <= 4096 and w * h <= 4096 * 2160 and value not in modes:
            modes.append(value)
    return modes[:256]
