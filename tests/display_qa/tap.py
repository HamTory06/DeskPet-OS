"""Fixed offline menu and agent approval contacts, only on the sealed QEMU guest."""
from contextlib import contextmanager
import ctypes as c
import runpy
import os
from pathlib import Path
import platform
import subprocess
import time


def need(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def guard(kind):
    need(platform.machine() == "aarch64" and os.geteuid() == 0, "ARM guest required")
    need(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes().split(b"\0"),
         "virtual hardware required")
    words = Path("/proc/cmdline").read_text().split()
    need(kind in ("tap", "aspect", "aspect-agent")
         and all(flag in words for flag in ("deskpet.display_qa=1", "deskpet.check=" + kind, "root=/dev/vda2")),
         "test boot")
    need(subprocess.check_output(["findmnt", "-n", "-o", "SOURCE", "/"]).strip() == b"/dev/vda2", "test root")
    need(Path("/sys/block/vdb/ro").read_text().strip() == "1" and not Path("/dev/vdc").exists(), "read-only fixture")
    need([x.name for x in Path("/sys/class/net").iterdir()] == ["lo"], "no external NIC")
    need(not Path("/dev/snd").exists() and not list(Path("/dev").glob("video*")), "unexpected devices")
    need(not list(Path("/dev/input").glob("event*")) and Path("/sys/devices/virtual/misc/uinput").is_dir(),
         "empty virtual input seat")


@contextmanager
def touch(kind, modes):
    guard(kind)
    helper = runpy.run_path("/usr/local/lib/deskpet/ratios-qa.py")
    target, selected, choices = helper["selection"](kind, modes)
    if kind == "aspect-agent":
        # Every vote is preceded by a check for a matching local screen-change
        # approval. This fixture cannot choose any other operation.
        w, h = helper["dimensions"](selected)
        factor = min(w / 800, h / 480)
        # The system approval sheet stays centred. The physical touchscreen
        # coordinate range is unchanged while the display raster changes.
        restore = (round(400 + 250 * factor * 800 / w), round(240 + 150 * factor * 480 / h))
        points = [(528, 331), (518, 390), (650, 390), restore]
    else:
        opener = (694, 170) if kind == "tap" else (681, 110)
        points = [(528, 331), (605, 405), (78, 268), opener, helper["button"](choices.index(target), len(choices))]
    api = c.CDLL("libevdev.so.2")
    ptr, num = c.c_void_p, c.c_int

    def fn(name, result, *args):
        call = getattr(api, "libevdev_" + name)
        call.restype = result
        call.argtypes = list(args)
        return call

    source = fn("new", ptr)()
    need(source, "virtual finger")
    try:
        name = b"DeskPet offline menu fixture"
        fn("set_name", None, ptr, c.c_char_p)(source, name)
        fn("set_id_bustype", None, ptr, num)(source, 6)  # BUS_VIRTUAL
        need(fn("enable_property", num, ptr, num)(source, 1) == 0, "direct surface")
        enable = fn("enable_event_type", num, ptr, num)
        code = fn("enable_event_code", num, ptr, num, num, ptr)
        need(enable(source, 1) == 0 and code(source, 1, 330, None) == 0, "touch contact")
        need(enable(source, 3) == 0, "absolute input")
        for which, maximum, resolution in [(0, 7999, 90), (1, 4799, 90), (47, 1, 0),
                                            (53, 7999, 90), (54, 4799, 90), (57, 65535, 0)]:
            spec = (num * 6)(0, 0, maximum, 0, 0, resolution)
            need(code(source, 3, which, c.byref(spec)) == 0, "contact axis")
        handle = ptr()
        with Path("/dev/uinput").open("wb", buffering=0) as stream:
            create = fn("uinput_create_from_device", num, ptr, num, c.POINTER(ptr))
            need(create(source, stream.fileno(), c.byref(handle)) == 0, "virtual touch creation")
            try:
                node = Path(fn("uinput_get_devnode", c.c_char_p, ptr)(handle).decode())
                need(node.parent == Path("/dev/input") and node.name.startswith("event"), "guest node")
                for _ in range(30):
                    properties = subprocess.run(["udevadm", "info", "--query=property", "--name", node],
                                                capture_output=True, text=True).stdout.splitlines()
                    if "ID_INPUT_TOUCHSCREEN=1" in properties:
                        break
                    time.sleep(.1)
                need("ID_INPUT_TOUCHSCREEN=1" in properties and list(Path("/dev/input").glob("event*")) == [node],
                     "one touchscreen required")
                need((Path("/sys/class/input") / node.name / "device/name").read_bytes().strip() == name,
                     "isolated contact device")
                send = fn("uinput_write_event", num, ptr, num, num, num)
                pending = iter(enumerate(points, start=1))

                def tap():
                    contact, (x, y) = next(pending)
                    u, v = x * 10, y * 10
                    for action in [(1, 330, 1), (3, 47, 0), (3, 57, contact), (3, 53, u), (3, 54, v),
                                   (3, 0, u), (3, 1, v), (0, 0, 0)]:
                        need(send(handle, *action) == 0, "press")
                    time.sleep(.18)
                    for action in [(1, 330, 0), (3, 47, 0), (3, 57, -1), (0, 0, 0)]:
                        need(send(handle, *action) == 0, "release")
                    return [x, y]

                time.sleep(1.6)
                yield tap
            finally:
                fn("uinput_destroy", None, ptr)(handle)
    finally:
        fn("free", None, ptr)(source)
