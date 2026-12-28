"""Prepare a private scratch tree. Run from run.ps1, never from the OS image."""
import hashlib
import json
import os
import shutil
import stat
import urllib.request
import zipfile
from pathlib import Path

MODEL = "vosk-model-small-ko-0.22"
WHEEL = "vosk-0.3.45-py3-none-win_amd64.whl"
# The model's upstream index publishes length + MD5. Pin the independently
# computed SHA-256 of the HTTPS download too, to make reruns byte-identical.
SOURCES = [
    (MODEL + ".zip", "https://alphacephei.com/vosk/models/" + MODEL + ".zip", 86914329,
     "eea36124087fed26c59996a4761519458e3bd185e8ea9d9865ad8760c4a1d989",
     "fa8029a173787a159e0e72fe6135f890", 264364726),
    (WHEEL, "https://files.pythonhosted.org/packages/c0/4c/deb0861f7da9696f8a255f1731bb73e9412cca29c4b3888a3fcb2a930a59/" + WHEEL,
     13997596, "6994ddc68556c7e5730c3b6f6bad13320e3519b13ce3ed2aa25a86724e7c10ac", "", 54067177),
]
# One synthetic Korean voice. Labels are fixed before evaluation.
UTTERANCES = {
    "wake": ["모모야", "모모야 오늘 날씨 알려 줘", "모모야 지금 몇 시야",
             "모모야 오늘 일정을 읽어 줘", "모모야 내일 아침 일곱 시에 깨워 줘",
             "모모야, 삼 분 뒤에 알려 줘", "모모야 잠깐만", "모모야 안녕"],
    "similar": ["모모", "모야", "뭐야", "뭐 뭐야", "고모야", "무무야",
                "토토야", "보보야", "미모야", "엄마야", "모모는 어디 있어", "모모가 왔어"],
    "general": ["오늘 날씨 알려 줘", "지금 몇 시야", "점심 메뉴가 뭐야", "내일 우산을 챙겨야 해",
                "오늘 일정을 읽어 줘", "내일 아침 일곱 시에 깨워 줘", "삼 분 뒤에 알려 줘", "잠깐만",
                "아까 그 이야기 다시 해 줘", "이름이 뭐니", "고양이가 창가에 있어", "다음 달에 다시 만나자"],
}
RATES = (-4, -2, 0, 2, 4)


def scratch():
    root = Path.cwd().resolve()
    if any(Path(os.environ[k]).resolve() != root for k in ("TEMP", "TMP", "TMPDIR")):
        raise SystemExit("Run from a dedicated scratch directory with local TEMP/TMP/TMPDIR.")
    if root == Path(root.anchor) or Path(__file__).resolve().is_relative_to(root):
        raise SystemExit("Use a separate working folder outside the project.")
    return root


def digest(path, alg):
    with path.open("rb") as source:
        return hashlib.file_digest(source, alg).hexdigest()


def fetch(name, url, length, sha256, md5, expanded):
    path = Path(name)
    if not path.exists():
        with urllib.request.urlopen(url, timeout=90) as source:
            if source.url != url:
                raise RuntimeError("Unexpected redirect")
            with path.open("xb") as sink:
                while chunk := source.read(1024 * 1024):
                    if sink.tell() + len(chunk) > length:
                        raise RuntimeError("Oversized download")
                    sink.write(chunk)
    if (path.is_symlink() or path.stat().st_size != length or digest(path, "sha256") != sha256
            or md5 and digest(path, "md5") != md5):
        raise RuntimeError("Archive verification failed: " + name)
    with zipfile.ZipFile(path) as archive:
        if sum(i.file_size for i in archive.infolist()) != expanded or archive.testzip() is not None:
            raise RuntimeError("Corrupt archive")
        for member in archive.infolist():
            parts = Path(member.filename).parts
            if member.is_dir() or name == WHEEL and not member.filename.endswith(".dll"):
                continue
            if (not parts or parts[0] not in {MODEL, "vosk"} or ".." in parts
                    or stat.S_ISLNK(member.external_attr >> 16)):
                raise RuntimeError("Unexpected archive path")
            dest = Path(*parts)
            dest.parent.mkdir(parents=True, exist_ok=True)
            if not dest.resolve().is_relative_to(Path.cwd().resolve()):
                raise RuntimeError("Unsafe archive path")
            with archive.open(member) as source, dest.open("xb") as sink:
                shutil.copyfileobj(source, sink, 1024 * 1024)
    print("Verified", name, length, sha256, flush=True)


def main():
    root = scratch()
    if shutil.disk_usage(root).free < 550_000_000:
        raise RuntimeError("Insufficient scratch space")
    for spec in SOURCES:
        fetch(*spec)
    clips = root / "wav"
    clips.mkdir()
    rows = [{"category": category, "text": text, "rate": rate,
             "name": f"{category}-{index:02d}-{rate:+d}.wav"}
            for category, phrases in UTTERANCES.items() for index, text in enumerate(phrases)
            for rate in RATES]
    (root / "utterances.json").write_text(json.dumps(rows, ensure_ascii=False, indent=2), encoding="utf-8")
    print("Prepared", len(rows), "utterances")


if __name__ == "__main__":
    main()
