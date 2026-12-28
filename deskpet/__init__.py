"""DeskPet OS · Momo. No I/O at import time."""
from pathlib import Path
import sys

VERSION = "1.0"
ROOT = Path(__file__).resolve().parent.parent
VENDOR = ROOT / "vendor" / "websockets-17.1.zip"
if VENDOR.is_file():
    sys.path.insert(0, str(VENDOR))


class Problem(Exception):
    """Only deliberately public, localised messages may be sent to the UI."""
