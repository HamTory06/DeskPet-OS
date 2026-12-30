"""Type a Korean meeting on the simulator's own keyboard and observe its local alert."""
import argparse
import datetime as dt
import os
from pathlib import Path
import shutil
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "openbot")]
import clock_reminder as clock
import resize
import soak
from touch_boot import KEYS


def meeting_keys(day, start):
    """Fixed Korean input using the shared 800 by 480 ARM64 keyboard layout."""
    ahead = (start.date() - day).days
    clock.need(ahead in (0, 1), "today or tomorrow")
    prefix = ("ㅇㅗㄴㅡㄹ", "ㄴㅐㅇㅣㄹ")[ahead]
    meridiem = "ㅇㅗㅈㅓㄴ" if start.hour < 12 else "ㅇㅗㅎㅜ"
    when = f"{start.hour % 12 or 12}ㅅㅣ"
    if start.minute:
        when += f" {start.minute}ㅂㅜㄴ"
    return f"{prefix} {meridiem} {when}ㅇㅔ ㄱㅓㄹㅐㅊㅓ ㅁㅣㅌㅣㅇ ㄷㅡㅇㄹㅗㄱㅎㅐㅈㅜㅓ."


def create(app, home, start, due):
    home.mkdir()
    soak.save(home / "settings.json", {"setup": False, "config": {
        "language": "ko", "mic": False, "share": False, "camera": False, "audio": False}})
    with soak.isolated(app, home, window_size="800x480") as (desktop, process):
        hwnd, _, _ = resize.stable(desktop, process, clock.SIZE, 20)
        time.sleep(1)
        buttons = 0

        def press(x, y):
            nonlocal buttons
            resize.logical_click(hwnd, process, clock.SIZE, (x, y))
            buttons += 1

        def send(keys):
            nonlocal buttons
            press(603, 429)
            time.sleep(.6)
            last = None
            for key in keys:
                # The inactive desktop reports pointer leave after each click.
                # Give a repeated key a distinct point inside the same hit area
                # so the window receives a fresh motion even for adjacent ㄹs.
                x, y = KEYS[key]
                point = (x + 1, y) if last == (x, y) else (x, y)
                resize.click(hwnd, process, *point)
                last = point
                buttons += 1
                time.sleep(.28)
            time.sleep(.4)
            press(737, 45)
            press(703, 430)
            time.sleep(1.2)

        press(543, 335)
        time.sleep(.7)
        press(296, 402)
        send(meeting_keys(clock.now().date(), start))
        first = clock.read_appointment(home, start, due, 1)
        send("ㄱㅡㄱㅓ 30ㅂㅜㄴ ㅈㅓㄴㅇㅔ ㅇㅏㄹㄹㅕㅈㅜㅓ.")
        saved = clock.read_appointment(home, start, due, 2)
        clock.need(not saved["unread"] and saved["item"] == first["item"], "one future reminder")
        resize.close_own(hwnd, process)
    return dict(saved=saved, first=first, finished=clock.stamp(), input="simulator Korean screen keyboard",
                touches=buttons, executableSha256=clock.PROG, due=due.isoformat())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--minutes", type=int, choices=range(4, 31), default=5)
    args = parser.parse_args()
    clock.need(os.name == "nt" and not args.exe.is_symlink() and
               soak.checksum(args.exe) == clock.PROG, "1.0.5 simulator required")
    clock.need(not args.out.is_symlink(), "no links")
    root = args.out.resolve()
    root.mkdir(exist_ok=False, parents=True)
    app, profile = root / "DeskPet-Simulator.exe", root / "private-profile"
    shutil.copyfile(args.exe, app)
    clock.need(soak.checksum(app) == clock.PROG, "unexpected simulator copy")
    previous = soak.checked(resize.dpi_context(-4))
    try:
        due = (clock.now() + dt.timedelta(minutes=args.minutes)).replace(second=0, microsecond=0)
        start = due + dt.timedelta(minutes=30)
        print("Meeting", start.isoformat(), "alert", due.isoformat(), flush=True)
        fixture = create(app, profile, start, due)
        clock.write(root / "fixture.json", fixture)
        print("Created", fixture["touches"], "presses", fixture["saved"], flush=True)
        result = clock.watch(app, profile, start, due, fixture)
        clock.write(root / "watch.json", result)
        print("Passed", result["firstPresent"], result["dismissAttempts"], flush=True)
    finally:
        resize.dpi_context(previous)


if __name__ == "__main__":
    main()
