#!/usr/bin/env python3
"""Compare the file inventories of two trusted local rebuilds without changing either."""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

import audit_image
import build


def scan(root):
    rows={}
    for parent,dirs,files in os.walk(root,followlinks=False):
        for name in dirs+files:
            p=Path(parent)/name
            st=p.lstat()
            if stat.S_ISREG(st.st_mode):
                with p.open("rb") as f:
                    data=hashlib.file_digest(f,"sha256").hexdigest()
            elif stat.S_ISLNK(st.st_mode):
                data=str(p.readlink())
            else:
                data=stat.S_IFMT(st.st_mode)
            rows[p.relative_to(root).as_posix()]=(data,st.st_mode,st.st_uid,st.st_gid)
    return rows


def compare(a,b):
    different=sorted(k for k in a.keys()|b.keys() if a.get(k)!=b.get(k))
    return dict(first_entries=len(a),second_entries=len(b),
                only_first=len(set(a)-set(b)),only_second=len(set(b)-set(a)),
                ownership_mode_changes=sum(a[k][1:]!=b[k][1:] for k in a.keys()&b.keys()),
                changed=len(different),paths=different[:60],
                by_location=dict(Counter("/".join(name.split("/")[:3]) for name in different)))


def read_image(path, scratch):
    build.verify_layout(path)
    with audit_image.target(path) as (root,fw):
        info=audit_image.inspect(root,fw)
        files=scan(root)
        if shutil.which("unmkinitramfs"):
            target=Path(scratch)/"initrd"
            shutil.copyfile(fw/"initramfs_2712",target)
            unpacked=Path(scratch)/"members"
            subprocess.run(["unmkinitramfs",str(target),str(unpacked)],check=True)
            rd=scan(unpacked)
        else:
            rd=None
    return info,files,rd


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("first",type=Path)
    ap.add_argument("second",type=Path)
    args=ap.parse_args()
    with tempfile.TemporaryDirectory() as first:
        a,x,u=read_image(args.first,first)
    with tempfile.TemporaryDirectory() as second:
        b,y,v=read_image(args.second,second)
    report={"package_set_equal":a["package_set_sha256"]==b["package_set_sha256"],
            "deployed_tree_equal":a["deployed_tree_sha256"]==b["deployed_tree_sha256"],
            "all_files":compare(x,y),
            "initramfs":compare(u,v) if u and v else None}
    print(json.dumps(report,indent=2,ensure_ascii=False))
    if (not report["package_set_equal"] or not report["deployed_tree_equal"]
            or report["all_files"]["ownership_mode_changes"]):
        raise SystemExit(2)


if __name__=="__main__":
    main()
