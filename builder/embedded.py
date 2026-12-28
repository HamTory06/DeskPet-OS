"""Fixed, checksummed engine and model bundles. No cloud login or model downloads during install."""
from pathlib import Path, PurePosixPath
import hashlib
import re
import tarfile

NAMES={
    "DeskPet-OpenBot-1.0-linux-arm64.tar.xz":("DeskPet-OpenBot","node","server.mjs"),
    "DeskPet-Model-1.0-linux-arm64.tar.gz":("DeskPet-Model","llama-server","Qwen3-0.6B-Q8_0.gguf"),
}
PIN_PATH=Path(__file__).resolve().parents[1]/"install"/"embedded-ai.txt"


def sha(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def pins(text=None):
    result={}
    for line in (PIN_PATH.read_text(encoding="ascii") if text is None else text).splitlines():
        h,name=line.split("  ",1)
        if not re.fullmatch("[0-9a-f]{64}",h) or name not in NAMES or name in result:
            raise ValueError("Invalid DeskPet engine archive lock")
        result[name]=h
    if set(result)!=set(NAMES):
        raise ValueError("Missing bundled AI pin")
    return result


def members(path, *, detailed=False):
    prefix,*required=NAMES[path.name]
    size=0
    result={}
    with tarfile.open(path,mode="r|*") as bundle:
        for item in bundle:
            p=PurePosixPath(item.name)
            if (p.is_absolute() or not p.parts or p.parts[0]!=prefix or ".." in p.parts or
                 "\\" in item.name or ":" in item.name or not (item.isfile() or item.isdir())
                 or p.name in ("engine.token","openbot.token","credentials",".env","settings.json","connections.bin")):
                raise ValueError("Unsafe entry in "+path.name)
            if item.isdir():
                continue
            rel=p.relative_to(prefix).as_posix()
            if rel in result or len(p.parts)<2:
                raise ValueError("Ambiguous entry in "+path.name)
            size+=item.size
            if size>1_120_000_000 or len(result)>=75000:
                raise ValueError("Unexpected size of "+path.name)
            result[rel]=None
            if detailed:
                with bundle.extractfile(item) as f:
                    result[rel]=hashlib.file_digest(f,"sha256").hexdigest()
    if not all(k in result for k in required):
        raise ValueError("Incomplete package "+path.name)
    return result


def inputs(cache, *, inspect=False):
    result={}
    for name,want in pins().items():
        path=Path(cache)/name
        if path.is_symlink() or not path.is_file() or sha(path)!=want:
            raise ValueError(f"Provide verified {name} in the cache or use the offline builder ZIP.")
        if inspect:
            members(path)
        result["payload/engines/"+name]=path
    return result
