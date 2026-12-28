"""Atomic per-device settings. Credentials never enter the public settings schema."""
from __future__ import annotations

import copy
import json
import os
from pathlib import Path
import re
import stat
import tempfile
import threading

from . import Problem

DEFAULTS = dict(mic=False, camera=False, audio=True, alerts=True, volume=28, provider="auto",
                servers=[], rotation=90, brightness=80, share=False,
                reduceMotion=False, reduceTransparency=False)
OLD_FIELDS = ("volume", "brightness", "rotation", "alerts", "audio")
BACKUP_FIELDS = (*OLD_FIELDS, "reduceMotion", "reduceTransparency")
PROVIDERS = ("openai", "tavily", "exa")


def atomic(path: Path, data: bytes, mode=0o600):
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".write-")
    try:
        with os.fdopen(fd, "wb") as f:
            if os.name == "posix":
                os.fchmod(f.fileno(), mode)
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(name, path)
        if os.name == "posix":
            directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
    finally:
        Path(name).unlink(missing_ok=True)


def protect(data: bytes, *, decode=False):
    # Windows user-scoped data protection, never the machine-wide mode.
    if os.name != "nt":
        return data
    import ctypes as c
    from ctypes.wintypes import DWORD, BOOL
    class Blob(c.Structure):
        _fields_ = [("size", DWORD), ("data", c.c_void_p)]
    buf = c.create_string_buffer(data)
    source = Blob(len(data), c.addressof(buf))
    out = Blob()
    crypt = c.WinDLL("crypt32", use_last_error=True)
    fn = crypt.CryptUnprotectData if decode else crypt.CryptProtectData
    fn.argtypes = [c.POINTER(Blob), c.c_void_p, c.c_void_p, c.c_void_p,
                   c.c_void_p, DWORD, c.POINTER(Blob)]
    fn.restype = BOOL
    if not fn(c.byref(source), None, None, None, None, 1, c.byref(out)):
        raise Problem("현재 Windows 사용자로 설정을 보호하거나 읽을 수 없어요.")
    try:
        return c.string_at(out.data, out.size)
    finally:
        c.memset(out.data, 0, out.size)
        c.windll.kernel32.LocalFree(c.c_void_p(out.data))


def private_dir(home: Path):
    if home.is_symlink():
        raise Problem("데이터 폴더를 확인해 주세요.")
    home.mkdir(parents=True, exist_ok=True, mode=0o700)
    if os.name == "posix":
        if home.stat().st_uid != os.geteuid():
            raise Problem("데이터 폴더 소유자를 확인해 주세요.")
        home.chmod(0o700)


def read_private(path, limit=65536):
    meta = path.lstat()
    if (not stat.S_ISREG(meta.st_mode) or meta.st_size > limit or
        (os.name == "posix" and (meta.st_uid != os.geteuid() or meta.st_mode & 0o077))):
        raise Problem("데이터 파일과 접근 권한을 확인해 주세요.")
    return path.read_bytes()


class Settings:
    def __init__(self, home):
        self.home = Path(home)
        private_dir(self.home)
        self.lock = threading.RLock()
        self.file = self.home / "settings.json"
        self.vault = self.home / "device.keys"
        self.backup_path = self.home / "preferences.backup"
        self.values = copy.deepcopy(DEFAULTS)
        self.keys = {}
        self.setup = False
        self.warning = ""
        if self.file.exists():
            try:
                raw = json.loads(read_private(self.file))
                opts = raw["config"]
                self.validate(opts, internal=True)
                self.values.update(opts)
                self.setup = raw["setup"] is True
            except (ValueError, KeyError, OSError, TypeError, Problem, AttributeError):
                self.warning = "설정을 읽지 못해 안전한 기본값으로 시작했어요. 백업을 확인하세요."
        if self.vault.exists():
            try:
                keys = json.loads(protect(read_private(self.vault), decode=True))
                if not isinstance(keys, dict) or not set(keys) <= set(PROVIDERS):
                    raise ValueError()
                for k, v in keys.items():
                    self._validate_key(k, v)
                self.keys = keys
            except (OSError, ValueError, TypeError, Problem):
                self.warning = "키 저장소를 읽을 수 없어 외부 연결을 중지했어요."
                self.broken_vault = True

    def public(self):
        with self.lock:
            return {**copy.deepcopy(self.values), **{k: bool(self.keys.get(k)) for k in PROVIDERS}}

    def credentials(self):
        with self.lock:
            return self.keys.copy()

    @staticmethod
    def _validate_key(provider, value):
        if provider not in PROVIDERS or not isinstance(value, str):
            raise Problem("키 제공처를 확인해 주세요.")
        if value and (not re.fullmatch(r"[!-~]{12,512}", value) or
                      (provider == "openai") != value.startswith("sk-")):
            raise Problem("키 형식과 선택한 제공처가 맞는지 확인해 주세요.")

    def key(self, provider, value):
        with self.lock:
            if getattr(self, "broken_vault", False):
                raise Problem("손상된 키 저장소를 먼저 별도 보관해 주세요.")
            self._validate_key(provider, value)
            keys = self.keys.copy()
            keys.pop(provider, None)
            if value:
                if value in keys.values():
                    raise Problem("제공처별로 서로 다른 키를 입력해 주세요.")
                keys[provider] = value
            atomic(self.vault, protect(json.dumps(keys).encode()))
            self.keys = keys

    def validate(self, opts, *, internal=False):
        if not isinstance(opts, dict) or not set(opts) <= set(DEFAULTS):
            raise Problem("지원하지 않는 설정이에요.")
        servers = opts.get("servers", self.values["servers"])
        if "servers" in opts and not internal:
            raise Problem("검색 서버 화면을 사용하세요.")
        if not isinstance(servers, list) or len(servers) > 5:
            raise Problem("추가 검색 서버는 최대 다섯 곳이에요.")
        for field, v in opts.items():
            ok = type(v) is type(DEFAULTS[field])
            if ok and field == "volume":
                ok = 0 <= v <= 100
            if ok and field == "brightness":
                ok = 10 <= v <= 100
            if ok and field == "rotation":
                ok = v in (90, 270)
            if ok and field == "provider":
                ok = v in ["auto", "tavily", "exa", "firecrawl"] + [s["name"] for s in servers]
            if not ok:
                raise Problem("설정 값의 범위와 형식을 확인해 주세요.")
        if servers:
            from .mcp_search import Search, SearchError
            try:
                Search(servers=servers, enabled=[s["name"] for s in servers])
            except (ValueError, SearchError, KeyError, TypeError, AttributeError):
                raise Problem("검색 서버의 이름, HTTPS 주소와 허용할 도구를 확인하세요.") from None

    def change(self, opts, *, setup=None, internal=False):
        with self.lock:
            self.validate(opts, internal=internal)
            new = {**self.values, **copy.deepcopy(opts)}
            flag = self.setup if setup is None else bool(setup)
            data = json.dumps({"setup": flag, "config": new}, ensure_ascii=False).encode()
            atomic(self.file, data)
            self.values, self.setup = new, flag
            return self.public()

    def backup(self):
        with self.lock:
            data = {"format":"deskpet-prefs-1",
                    "config":{k:self.values[k] for k in BACKUP_FIELDS}}
            atomic(self.backup_path, json.dumps(data).encode())
            return data

    def load_backup(self, data=None):
        if data is None:
            try:
                data = json.loads(read_private(self.backup_path))
            except (OSError, ValueError):
                raise Problem("저장된 설정 백업을 찾을 수 없어요.") from None
        if (not isinstance(data, dict) or data.get("format") != "deskpet-prefs-1"
                or not isinstance(data.get("config"), dict)
                or set(data["config"]) not in (set(BACKUP_FIELDS),set(OLD_FIELDS))):
            raise Problem("모모 설정 백업 형식을 확인해 주세요.")
        self.validate(data["config"])
        return {**data["config"], "mic": False, "camera": False, "share": False}
