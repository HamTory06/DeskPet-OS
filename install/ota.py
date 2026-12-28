#!/usr/bin/python3 -I
"""DeskPet application A/B release switch. No network downloader or OS updater.

The publisher signs an immutable ZIP on a separate machine. The local
administrator installs only a verified snapshot. All mutable OTA metadata is
outside the application and outside the user's /var/lib/deskpet directory.
"""
from __future__ import annotations

import argparse
import ast
import hashlib
import socket
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import zipfile
from contextlib import contextmanager, suppress
from pathlib import Path

FORMAT = "deskpet-app-1"
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_FILES = 4096
MAX_FILE = 32 * 1024 * 1024
MAX_TOTAL = 128 * 1024 * 1024
MAX_MANIFEST = 1024 * 1024
RESERVE = 16 * 1024 * 1024
_VERSION = re.compile(r"(?:0|[1-9][0-9]{0,5})(?:\.(?:0|[1-9][0-9]{0,5})){1,2}")
_DIGEST = re.compile(r"[a-f0-9]{64}")
_PART = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,95}")
_PRIVATE = re.compile(br"-----BEGIN [A-Z0-9 ]{0,25}PRIVATE KEY-----")
_DENIED = {".key", ".pem", ".p12", ".pfx", ".log", ".db", ".sqlite", ".sqlite3", ".pyc", ".pyo",
           ".env", ".bak", ".swp", ".kdbx"}
_ENV = {"LANG": "C", "LC_ALL": "C", "PATH": "/usr/sbin:/usr/bin:/sbin:/bin"}


class OTAError(Exception):
    """An operator-facing message without key contents or subprocess output."""


def _need(condition, message="업데이트 형식이 올바르지 않습니다."):
    if not condition:
        raise OTAError(message)


def _version(value):
    _need(type(value) is str and _VERSION.fullmatch(value), "버전은 1.0 또는 1.0.1 형식이어야 합니다.")
    return tuple(map(int, value.split("."))) + ((0,) if value.count(".") == 1 else ())


def _json(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode()


def _decode(raw):
    def unique(items):
        obj = {}
        for k, v in items:
            _need(k not in obj)
            obj[k] = v
        return obj
    try:
        obj = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    except (ValueError, RecursionError):
        raise OTAError("JSON 기록을 읽을 수 없습니다.") from None
    _need(type(obj) is dict)
    return obj


def _trusted(path, *, directory=False):
    info = path.lstat()
    check = stat.S_ISDIR if directory else stat.S_ISREG
    _need(check(info.st_mode), "파일 종류 또는 심볼릭 링크가 허용되지 않습니다.")
    if os.name == "posix":
        _need(info.st_uid == os.geteuid() and not info.st_mode & 0o022,
              "업데이트 파일 소유자 또는 쓰기 권한을 확인하세요.")


def _read(path, limit):
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        info = os.fstat(stream.fileno())
        _need(stat.S_ISREG(info.st_mode) and 0 <= info.st_size <= limit,
              "입력 파일 종류 또는 크기를 확인하세요.")
        data = stream.read(info.st_size + 1)
        _need(len(data) == info.st_size, "입력 파일의 크기가 변경됐습니다.")
        return data


def _sync_dir(path):
    if os.name == "posix":
        fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)


def _write_new(path, data, mode=0o600):
    with path.open("xb") as stream:
        if os.name == "posix":
            os.fchmod(stream.fileno(), mode)
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())


def _atomic(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".state-", delete=False) as stream:
        tmp = Path(stream.name)
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    try:
        os.replace(tmp, path)
        _sync_dir(path.parent)
    finally:
        tmp.unlink(missing_ok=True)


def _crypto(*args):
    # Only the publisher/test path is supported on Windows. Deployment is Linux-only.
    exe = r"C:\Program Files\Git\usr\bin\openssl.exe" if os.name == "nt" else "/usr/bin/openssl"
    try:
        result = subprocess.run([exe, *map(str, args)], env=None if os.name == "nt" else _ENV,
                                stdin=subprocess.DEVNULL, capture_output=True, timeout=40, check=False)
    except (OSError, subprocess.TimeoutExpired):
        raise OTAError("OpenSSL 실행을 확인하세요.") from None
    _need(result.returncode == 0, "Ed25519 키 또는 서명을 검증할 수 없습니다.")
    return result.stdout


def _key(path, *, public):
    _need(path.exists(), "업데이트 공개키가 등록되지 않았습니다." if public else "서명 키가 없습니다.")
    _trusted(path)
    _need(path.stat().st_size <= 8192)
    if os.name == "posix" and not public:
        _need(not path.stat().st_mode & 0o077, "서명용 개인키는 소유자만 읽을 수 있어야 합니다.")
    params = ["-pubin"] if public else []
    info = _crypto("pkey", *params, "-in", path, "-text_pub", "-noout")
    _need(info.startswith(b"ED25519 Public-Key:"), "Ed25519 키가 필요합니다.")


def _valid_name(name):
    _need(isinstance(name, str) and len(name) <= 220 and "\x00" not in name)
    parts = name.split("/")
    _need(2 <= len(parts) <= 12 and parts[0] in {"deskpet", "vendor"})
    for part in parts:
        _need(_PART.fullmatch(part) and not part.endswith(".") and part != "__pycache__")
    _need(Path(name).suffix.lower() not in _DENIED,
          "릴리스에 포함할 수 없는 파일 형식입니다.")


def _app_version(raw):
    _need(len(raw) <= 65536)
    try:
        module = ast.parse(raw.decode("utf-8-sig"))
    except (ValueError, SyntaxError, RecursionError):
        raise OTAError("앱 버전 파일을 분석할 수 없습니다.") from None
    values = [node.value.value for node in module.body if isinstance(node, ast.Assign)
              and any(isinstance(t, ast.Name) and t.id == "VERSION" for t in node.targets)
              and isinstance(node.value, ast.Constant)]
    _need(len(values) == 1, "deskpet/__init__.py에 VERSION 문자열이 필요합니다.")
    _version(values[0])
    return values[0]


def _record(data):
    _need(not _PRIVATE.search(data), "릴리스에서 개인키 형식을 발견했습니다.")
    return {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def _tree(directory, version, *, archive=None):
    """Collect a release inventory. The package builder skips interpreter caches."""
    _version(version)
    if archive is None:
        _trusted(directory, directory=True)
        _need({p.name for p in directory.iterdir()} == {"deskpet", "vendor"},
              "설치된 릴리스의 최상위 경로를 확인하세요.")
    records = {}
    names = set()
    total = 0

    def visit(folder):
        nonlocal total
        _need(folder.is_dir() and not folder.is_symlink())
        if archive is None:
            _trusted(folder, directory=True)
        for path in sorted(folder.iterdir()):
            if archive is not None and (path.name == "__pycache__" or path.suffix in (".pyc", ".pyo")):
                continue
            name = path.relative_to(directory).as_posix()
            _valid_name(name)
            _need(name.lower() not in names and not path.is_symlink())
            names.add(name.lower())
            if path.is_dir():
                visit(path)
                continue
            _need(path.is_file() and len(records) < MAX_FILES)
            if archive is None:
                _trusted(path)
            data = _read(path, MAX_FILE)
            total += len(data)
            _need(total <= MAX_TOTAL)
            if name == "deskpet/__init__.py":
                _need(_app_version(data) == version, "앱 버전과 배포 버전이 다릅니다.")
            records[name] = _record(data)
            if archive is not None:
                _add(archive, name, data)

    visit(directory / "deskpet")
    visit(directory / "vendor")
    _need("deskpet/__init__.py" in records)
    return records


def _add(archive, name, data):
    entry = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
    entry.create_system = 3
    entry.external_attr = (stat.S_IFREG | 0o644) << 16
    archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)


def build(directory, version, output, key):
    """Offline publisher command. Never include the signing key or overwrite a bundle."""
    directory, output, key = Path(directory).resolve(), Path(output).absolute(), Path(key).absolute()
    _version(version)
    _key(key, public=False)
    signature = Path(str(output) + ".sig")
    for root in (directory / "deskpet", directory / "vendor"):
        _need(not key.resolve().is_relative_to(root.resolve())
              and not output.resolve().is_relative_to(root.resolve()))
    _need(not os.path.lexists(output) and not os.path.lexists(signature),
          "기존 배포 파일은 덮어쓰지 않습니다.")
    with tempfile.TemporaryDirectory(prefix=".sign-", dir=output.parent) as scratch:
        temp = Path(scratch) / "app.zip"
        with zipfile.ZipFile(temp, "x", allowZip64=False) as archive:
            files = _tree(directory, version, archive=archive)
            manifest = _json({"format": FORMAT, "version": version, "files": files})
            _need(len(manifest) <= MAX_MANIFEST)
            _add(archive, "manifest.json", manifest)
        _need(temp.stat().st_size <= MAX_ARCHIVE)
        signed = _crypto("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", temp)
        _need(len(signed) == 64)
        _write_new(output, _read(temp, MAX_ARCHIVE), 0o644)
        _write_new(signature, signed, 0o644)
        _sync_dir(output.parent)
    return {"version": version, "files": len(files), "signed": True}


def _unpack(snapshot, stage):
    """Only called after signature validation on the root-private copy."""
    with zipfile.ZipFile(snapshot) as archive:
        entries = archive.infolist()
        _need(2 <= len(entries) <= MAX_FILES + 1)
        names = set()
        total = 0
        for item in entries:
            name = item.filename
            _need(name == item.orig_filename and name.lower() not in names)
            _need(not item.is_dir() and not item.flag_bits & 1
                  and item.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                  and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG))
            names.add(name.lower())
            if name == "manifest.json":
                _need(item.file_size <= MAX_MANIFEST)
            else:
                _valid_name(name)
                _need(item.file_size <= MAX_FILE)
                total += item.file_size
                _need(total <= MAX_TOTAL)
        _need("manifest.json" in archive.namelist())
        _need(shutil.disk_usage(stage.parent).free >= total + RESERVE,
              "앱 릴리스를 풀 저장 공간이 부족합니다.")
        manifest = _decode(archive.read("manifest.json"))
        _need(set(manifest) == {"format", "version", "files"} and manifest["format"] == FORMAT)
        version = manifest["version"]
        _version(version)
        files = manifest["files"]
        _need(type(files) is dict and "deskpet/__init__.py" in files
              and set(files) == set(archive.namelist()) - {"manifest.json"})
        stage.mkdir()
        (stage / "vendor").mkdir()
        for name, record in files.items():
            _need(type(record) is dict and type(record.get("size")) is int)
            data = archive.read(name)
            _need(record == _record(data), "릴리스 안의 파일 해시가 일치하지 않습니다.")
            if name == "deskpet/__init__.py":
                _need(_app_version(data) == version, "앱 버전과 서명된 버전이 다릅니다.")
            path = stage.joinpath(*name.split("/"))
            path.parent.mkdir(parents=True, exist_ok=True)
            _write_new(path, data, 0o644)
        for folder, _, _ in os.walk(stage, topdown=False):
            if os.name == "posix":
                os.chmod(folder, 0o755)
            _sync_dir(folder)
        return _ref(version, files)


def _ref(version, files):
    return {"version": version, "sha256": hashlib.sha256(_json(files)).hexdigest()}


class _Service:
    @staticmethod
    def _status_payload():
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
            conn.settimeout(2.5)
            conn.connect("/run/deskpet-session/momo.sock")
            conn.sendall(b'{"op":"health"}\n')
            with conn.makefile("rb") as stream:
                return stream.readline(4097)

    @staticmethod
    def _probe(expected):
        try:
            raw = _Service._status_payload()
            if not raw.endswith(b"\n") or len(raw)>4096:
                return False
            value = _decode(raw)
            return isinstance(value,dict) and value.get("ok") is True and value.get("version") == expected
        except (OSError, ValueError, OTAError):
            return False

    def restart(self, version, *, restoring=False):
        for operation in (["reset-failed", "restart"] if restoring else ["restart"]):
            result = subprocess.run(["/usr/bin/systemctl", operation, "deskpet.service"],
                                    timeout=60, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL, env=_ENV, check=False)
            if operation == "restart" and result.returncode:
                return False
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            if self._probe(version):
                return True
            time.sleep(0.5)
        return False


class Updater:
    def __init__(self, root="/", *, service=None):
        root = Path(root).resolve()
        if root == Path("/").resolve():
            _need(sys.platform == "linux" and os.geteuid() == 0 and service is None,
                  "장치에서는 로컬 관리자로 실행하세요.")
            self.service = _Service()
        else:
            # A test root must never touch the host service.
            _need(service is not None and not isinstance(service, _Service))
            self.service = service
        self.base = root / "opt/deskpet"
        self.releases = self.base / "releases"
        self.current = self.base / "current"
        self.meta = self.base / ".ota"
        self.journal = self.meta / "state.json"
        self.public = root / "etc/deskpet/update-public.pem"

    @contextmanager
    def _lock(self):
        _trusted(self.base, directory=True)
        _trusted(self.releases, directory=True)
        if not os.path.lexists(self.meta):
            self.meta.mkdir(mode=0o700, exist_ok=True)
            _sync_dir(self.base)
        _trusted(self.meta, directory=True)
        if os.name == "posix":
            _need(not self.meta.stat().st_mode & 0o077, "OTA 전용 폴더 권한은 0700이어야 합니다.")
        lock = self.meta / "lock"
        fd = os.open(lock, os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0), 0o600)
        try:
            _trusted(lock)
            try:
                if os.name == "nt":
                    import msvcrt
                    msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except OSError:
                raise OTAError("다른 업데이트 작업이 진행 중입니다.") from None
            yield
        finally:
            os.close(fd)

    def _link(self):
        _need(self.current.is_symlink(), "현재 릴리스 링크를 확인하세요.")
        value = os.readlink(self.current)
        version = value.rsplit("/", 1)[-1]
        _version(version)
        _need(value in {f"releases/{version}", str(self.releases / version)},
              "현재 링크가 릴리스 경로를 벗어납니다.")
        return version

    def _switch(self, version):
        _version(version)
        _need(not os.path.lexists(self.current) or self.current.is_symlink())
        with tempfile.TemporaryDirectory(prefix=".next-", dir=self.meta) as tmp:
            link = Path(tmp) / "current"
            os.symlink(f"releases/{version}", link, target_is_directory=True)
            os.replace(link, self.current)
            _sync_dir(self.base)
            _sync_dir(Path(tmp))

    def _installed(self, version):
        _version(version)
        return _ref(version, _tree(self.releases / version, version))

    def _check(self, ref):
        _need(self._installed(ref["version"]) == ref,
              "설치된 릴리스가 기록과 일치하지 않습니다.")

    @staticmethod
    def _validate(state):
        _need(set(state) == {"format", "active", "previous", "highest", "pending"}
              and state["format"] == FORMAT and state["active"] is not None)
        highest = _version(state["highest"])
        for key in ("active", "previous", "pending"):
            ref = state[key]
            if ref is not None:
                _need(type(ref) is dict and set(ref) == {"version", "sha256"})
                _version(ref["version"])
                _need(type(ref["sha256"]) is str and _DIGEST.fullmatch(ref["sha256"]))
        active = _version(state["active"]["version"])
        _need(active <= highest)
        if state["previous"]:
            _need(_version(state["previous"]["version"]) < active)
        if state["pending"]:
            _need(state["pending"] == state["previous"]
                  or _version(state["pending"]["version"]) > highest)

    def _state(self):
        if not os.path.lexists(self.journal):
            version = self._link()
            return {"format": FORMAT, "active": self._installed(version), "previous": None,
                    "highest": version, "pending": None}
        _trusted(self.journal)
        state = _decode(_read(self.journal, 4096))
        self._validate(state)
        allowed = {state["active"]["version"]}
        if state["pending"]:
            allowed.add(state["pending"]["version"])
        if not state["pending"] or os.path.lexists(self.current):
            _need(self._link() in allowed, "릴리스 링크와 전환 기록이 다릅니다.")
        return state

    def _store(self, state):
        self._validate(state)
        _atomic(self.journal, _json(state))

    def _bundle(self, bundle, signature, scratch):
        _need(self.public.exists(), "업데이트 공개키가 등록되지 않았습니다.")
        _trusted(self.public.parent, directory=True)
        _key(self.public, public=True)
        snapshot, detached = scratch / "bundle.zip", scratch / "signature"
        signed = _read(Path(signature or str(bundle) + ".sig"), 64)
        _need(len(signed) == 64, "전자 서명의 길이가 올바르지 않습니다.")
        _write_new(detached, signed)
        data = _read(Path(bundle), MAX_ARCHIVE)
        _need(shutil.disk_usage(scratch).free >= len(data) + RESERVE,
              "업데이트 사본을 보관할 저장 공간이 부족합니다.")
        _write_new(snapshot, data)
        del data
        _crypto("pkeyutl", "-verify", "-pubin", "-rawin", "-inkey", self.public,
                "-in", snapshot, "-sigfile", detached)
        # Both verification and extraction use the same private snapshot.
        try:
            return _unpack(snapshot, scratch / "release")
        except (zipfile.BadZipFile, ValueError, OSError, RuntimeError, EOFError):
            raise OTAError("서명된 압축 파일을 안전하게 풀 수 없습니다.") from None

    def verify(self, bundle, signature=None):
        with self._lock(), tempfile.TemporaryDirectory(dir=self.meta, prefix=".verify-") as tmp:
            ref = self._bundle(bundle, signature, Path(tmp))
            return {"valid": True, "version": ref["version"], "sha256": ref["sha256"]}

    def status(self):
        with self._lock():
            state = self._state()
            self._check(state["active"])
            return {**{name: state[name]["version"] if state[name] else None
                       for name in ("active", "previous", "pending")},
                    "highest": state["highest"], "link": self._link(),
                    "key_present": self.public.is_file()}

    def _restore(self, state, *, restart):
        old = state["active"]
        self._check(old)
        self._switch(old["version"])
        if restart:
            _need(self.service.restart(old["version"], restoring=True),
                  "이전 버전의 상태 확인에 실패했습니다. 부팅 복구 기록을 유지합니다.")
        self._store({**state, "pending": None})

    def recover(self):
        """Run once at boot before deskpet.service. Never start services here."""
        if not os.path.lexists(self.meta):
            return {"recovered": False}
        with self._lock():
            if not os.path.lexists(self.journal):
                return {"recovered": False}
            state = self._state()
            if not state["pending"]:
                return {"recovered": False}
            self._restore(state, restart=False)
            return {"recovered": True, "active": state["active"]["version"]}

    def _activate(self, state, target, *, stage=None):
        version = target["version"]
        installing = stage is not None
        dest = self.releases / version
        if os.path.lexists(dest):
            # An interrupted transfer may have left a complete release here.
            # Only reuse it if it exactly matches the freshly verified bundle.
            self._check(target)
            stage = None
        else:
            _need(installing, "이전 버전 디렉터리가 없습니다.")
        self._store({**state, "pending": target})
        try:
            if stage is not None:
                os.replace(stage, dest)
                _sync_dir(self.releases)
                _sync_dir(stage.parent)
            self._check(target)
            self._switch(version)
            _need(self.service.restart(version), "새 버전 상태 확인에 실패했습니다.")
            self._store({"format": FORMAT, "active": target, "pending": None,
                         "previous": state["active"] if installing else None,
                         "highest": version if installing else state["highest"]})
        except Exception:
            try:
                self._restore(state, restart=True)
            except Exception:
                raise OTAError("전환과 자동 복귀를 모두 확인할 수 없습니다. 복구 기록을 확인하세요.") from None
            raise OTAError("전환에 실패해 직전 정상 버전으로 복귀했습니다.") from None
        return {"active": version, "health": True, "rollback": not installing}

    def apply(self, bundle, signature=None):
        with self._lock(), tempfile.TemporaryDirectory(dir=self.meta, prefix=".apply-") as tmp:
            state = self._state()
            _need(not state["pending"], "완료되지 않은 전환이 있습니다. 먼저 부팅 복구가 필요합니다.")
            self._check(state["active"])
            target = self._bundle(bundle, signature, Path(tmp))
            _need(_version(target["version"]) > _version(state["highest"]),
                  "이미 적용했거나 더 오래된 버전입니다.")
            return self._activate(state, target, stage=Path(tmp) / "release")

    def rollback(self):
        with self._lock():
            state = self._state()
            _need(not state["pending"] and state["previous"],
                  "복구할 수 있는 직전 정상 버전이 없습니다.")
            return self._activate(state, state["previous"])


def main(argv=None):
    parser = argparse.ArgumentParser(description="DeskPet OS · 서명된 앱 릴리스 관리")
    actions = parser.add_subparsers(dest="action", required=True)
    publish = actions.add_parser("build", help="오프라인 서명 컴퓨터에서 배포 파일 만들기")
    publish.add_argument("release_dir")
    publish.add_argument("version")
    publish.add_argument("bundle")
    publish.add_argument("--key", required=True)
    for verb in ("verify", "apply"):
        command = actions.add_parser(verb)
        command.add_argument("bundle")
        command.add_argument("--signature")
    for verb in ("rollback", "recover", "status"):
        actions.add_parser(verb)
    args = parser.parse_args(argv)
    try:
        if args.action == "build":
            result = build(args.release_dir, args.version, args.bundle, args.key)
        else:
            device = Updater()
            if args.action in ("verify", "apply"):
                result = getattr(device, args.action)(args.bundle, args.signature)
            else:
                result = getattr(device, args.action)()
        print(json.dumps({"ok": True, **result}, ensure_ascii=False))
        return 0
    except OTAError as exc:
        print(str(exc), file=sys.stderr)
    except Exception:
        print("업데이트 파일, 권한 또는 저장 공간을 확인하세요.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
