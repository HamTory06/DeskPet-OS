"""Checks for the QA's own predictions. No VM, IPC, or input devices are used."""
import importlib.util
import sys
import types
from pathlib import Path
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location("fixture_" + name, HERE / (name + ".py"))
    script = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(script)
    return script


with patch.dict(sys.modules, {"pwd": types.ModuleType("pwd")}):
    ratios, guest = load("ratios"), load("inside")

MODES = ["800x480", "4096x2160", "3840x2160", "1920x1440", "2560x1080",
         "1856x1392", "1792x1344", "2048x1152", "1920x1200", "1920x1080",
         "1600x1200", "1680x1050", "1400x1050", "1280x1024", "1440x900", "1280x960",
         "1360x768", "1280x768", "1024x768", "800x600", "640x480"]


class Logic(unittest.TestCase):
    def test_ratio_names_and_orientation(self):
        for mode, label in {"800x480": "5:3", "1280x800": "16:10", "1360x768": "16:9",
                            "768x1366": "9:16", "3440x1440": "21:9", "1080x2560": "9:21",
                            "1080x1920": "9:16", "640x480": "4:3", "768x768": "1:1"}.items():
            self.assertEqual(ratios.aspect(mode), label)
        for invalid in ["unsupported", "0x0", "320x100", "0800x480", "4096x2161", "auto"]:
            with self.assertRaises(RuntimeError):
                ratios.dimensions(invalid)

    def test_menu_and_reduction(self):
        expected = ratios.measured({"width": 800, "height": 480, "modes": MODES})
        self.assertEqual(expected["aspectRatio"], "5:3")
        self.assertEqual(expected["supportedRatios"], ["5:3", "256:135", "16:9", "4:3", "21:9", "16:10", "5:4"])
        for check, mode, center in [("tap", "1920x1080", (248, 417)), ("aspect", "640x480", (248, 288)),
                                    ("aspect-agent", "1360x768", (540, 227))]:
            target, chosen, rows = ratios.selection(check, MODES)
            self.assertEqual(chosen, mode)
            self.assertEqual(ratios.button(rows.index(target), len(rows)), center)
        with self.assertRaises(RuntimeError):
            ratios.nearest(MODES, "9:16")

    def test_compositor_catalogue(self):
        raw = {"modes": [{"width": 5120, "height": 2160},
                         {"width": 1920, "height": 1080, "refresh": 60},
                         {"width": 1920, "height": 1080, "refresh": 50},
                         {"width": 720, "height": 1280, "current": True}]}
        self.assertEqual(ratios.catalogue(raw, 0), ["720x1280", "1920x1080"])
        self.assertEqual(ratios.catalogue(raw, 270), ["1280x720", "1080x1920"])

    def test_32_by_9_catalogue_excludes_large_5k_desktops(self):
        output = {"modes": [{"width": 5120, "height": 1440, "current": True},
                            {"width": 5120, "height": 1729},
                            {"width": 5120, "height": 2880},
                            {"width": 5121, "height": 1440}]}
        self.assertEqual(ratios.catalogue(output, 0), ["5120x1440"])
        self.assertEqual(ratios.catalogue(output, 90), ["1440x5120"])

    def test_read_ppm(self):
        data = b"P6\n800 480\n255\n" + bytes((19, 98, 250)) * (800 * 480)
        with patch.object(guest, "command", return_value=data), patch.object(guest, "emit"), patch.object(guest.time, "sleep"):
            guest.wait_page("fixture", lambda pixel, blue: blue(680, 110) and pixel(681, 110)[1] == 98)

    def test_configured_home_needs_two_colored_regions_even_on_a_dark_background(self):
        header = b"P6\n800 480\n255\n"
        frame = bytearray(800 * 480 * 3)
        with patch.object(guest, "PATH_TAP", "aspect", create=True), patch.object(guest, "emit"), \
                patch.object(guest, "capture"), patch.object(guest, "command") as output, \
                patch.object(guest, "request", return_value={"setup": True}), patch.object(guest.time, "sleep"):
            output.return_value = header + bytes(frame)
            with self.assertRaises(RuntimeError):
                guest.settled()
            for x in (220, 530):
                for y in range(150, 210):
                    start = (y * 800 + x) * 3
                    frame[start:start + 180] = bytes((135, 215, 204)) * 60
                output.return_value = header + bytes(frame)
                if x == 220:
                    with self.assertRaises(RuntimeError):
                        guest.settled()
            self.assertGreater(min(guest.settled()["eye_samples"]), 4)

    def test_agent_setting_request_cannot_open_a_vote_or_change_the_display(self):
        question=guest.RATIO_COMMAND
        state={"busy":False, "pending":None, "config":{"displayMode":"auto"},
               "history":[{"role":"user","text":question,"sources":[]},
                          {"role":"assistant","text":"설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요.","sources":[]}]}
        guest.manual_only(state,question,"auto")
        for field, value in (("pending",{"kind":"system"}),("busy",True),
                             ("config",{"displayMode":"1360x768"}),("history",[])):
            with self.assertRaises(RuntimeError):
                guest.manual_only({**state,field:value},question,"auto")
        with self.assertRaises(RuntimeError):
            guest.manual_only(state,guest.RATIO_RESET,"auto")


if __name__ == "__main__":
    unittest.main()
