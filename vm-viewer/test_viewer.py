"""Read-only checks for the local viewer. No VM, physical device or internet needed."""
from pathlib import Path
import json
import lzma
import os
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parent))
import viewer
import vm_runtime as runtime


class Checks(unittest.TestCase):
    def setUp(self):
        root=tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.work=Path(root.name)
        self.image=self.work/viewer.RELEASE
        self.image.write_bytes(b"sample")
        self.sha=runtime.digest(self.image)
        self.sidecar=self.work/(viewer.RELEASE+".sha256")
        self.line=self.sha+"  "+self.image.name+"\n"

    def test_missing_or_conflicting_hash_rejected(self):
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)
        self.sidecar.write_text(self.line)
        self.assertEqual(viewer.image_identity(self.image),(self.sha,None))
        index=self.work/"SHA256SUMS"
        index.write_text(self.line.replace(self.sha,"7"*64))
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)
        index.write_text(self.line*2)
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)

    def test_manifest_and_modification(self):
        item=dict(extract_size=runtime.IMAGE_BYTES,
                  extract_sha256="0"*64,image_download_size=6,image_download_sha256=self.sha)
        (self.work/viewer.MANIFEST).write_text(json.dumps({"os_list":[item]}))
        self.assertEqual(viewer.image_identity(self.image),(self.sha,"0"*64))
        self.image.write_bytes(b"tamper")
        with self.assertRaises(ValueError):
            viewer.image_identity(self.image)

    def test_no_device_or_symlink(self):
        dest=self.work/"alias"
        dest.symlink_to(self.image)
        for path in (Path("/dev/null"),dest,self.work):
            with self.assertRaises(ValueError):
                viewer.ordinary(path)

    def test_extracted_image_uses_only_raw_hash(self):
        raw=self.image.with_suffix("")
        raw.write_bytes(b"unpacked")
        raw_hash=runtime.digest(raw)
        item=dict(extract_size=8,extract_sha256=raw_hash,
                  image_download_size=6,image_download_sha256=self.sha)
        (self.work/"SHA256SUMS").write_text(self.line)
        (self.work/viewer.MANIFEST).write_text(json.dumps({"os_list":[item]}))
        with patch.object(runtime,"IMAGE_BYTES",8):
            self.assertEqual(viewer.image_identity(raw),(raw_hash,raw_hash))
            raw.write_bytes(b"modified")
            with self.assertRaises(ValueError):
                viewer.image_identity(raw)

    def test_bad_deb_never_overwritten(self):
        row=viewer.requirements()[1]
        bad=self.work/row["name"]
        bad.write_bytes(b"keep")
        with patch("subprocess.run", side_effect=AssertionError("no curl")):
            with self.assertRaises(ValueError):
                viewer.checked_package(self.work,row,True)
        self.assertEqual(bad.read_bytes(),b"keep")

    def test_guest_env(self):
        with patch.dict(os.environ,{"CUSTOM_SECRET":"empty","PULSE_SERVER":"dummy","DISPLAY":":0"}):
            hidden=runtime.qemu_environment(self.work,True)
            regular=runtime.qemu_environment(self.work,False)
        self.assertNotIn("DISPLAY",hidden)
        self.assertEqual(regular["DISPLAY"],":0")
        for env in (hidden,regular):
            self.assertNotIn("CUSTOM_SECRET",env)
            self.assertNotIn("PULSE_SERVER",env)
            self.assertEqual(env["SDL_AUDIODRIVER"],"dummy")

    def test_expansion_rejects_oversize(self):
        self.image.write_bytes(lzma.compress(b"data"*200))
        with patch.object(runtime,"IMAGE_BYTES",400), self.assertRaises(ValueError):
            viewer.expand(self.image,self.work,None)

    def test_invalid_layout(self):
        # Use an intentionally tiny file model. Never touch a partition or device.
        raw=self.work/"wrong.img"
        with raw.open("wb") as f:
            f.write(bytes(510)+b"\x55\xaa")
        with patch.object(runtime,"IMAGE_BYTES",512), self.assertRaises(ValueError):
            runtime.verify_raw(raw)

    def test_manifest_hash_not_used_as_an_image_path(self):
        self.assertEqual(viewer.select_image(str(self.image)),self.image)
        with self.assertRaises(ValueError):
            viewer.select_image("https://invalid.example/no.img.xz")

    def test_packages_locked(self):
        rows=viewer.requirements()
        self.assertEqual(len({s["name"] for s in rows}),43)
        self.assertEqual(sum(s["size"] for s in rows),117551706)
        self.assertEqual(sum(s["scope"]=="guest" for s in rows),2)

    def test_guest_uses_the_installed_rust_release_in_place(self):
        source=(runtime.HERE/"guest-init").read_text()
        probe=(runtime.HERE/"viewer-qa").read_text()
        self.assertIn('DESKPET_VIRTUAL_OUTPUT=1',source)
        self.assertIn('linux,dummy-virt',source)
        self.assertIn('releases/1.0.1',source)
        self.assertIn('MOMO_VIEWER_RELEASE_MISMATCH',source)
        self.assertNotIn('ExecStart=/opt/deskpet/',source)
        for label in ('MOMO_QA_NATIVE Rust 1.0.1 AF_UNIX','--health','--version','check_momo "$display_uid" panel'):
            self.assertIn(label,probe)
        self.assertFalse(any(line.strip().startswith(('python','/usr/bin/python')) for line in (source+probe).splitlines()))

    def test_published_artifact_names(self):
        self.assertEqual(viewer.RELEASE,"DeskPet-OS-1.0-arm64.img.xz")
        self.assertEqual(viewer.MANIFEST,"DeskPet-OS-1.0.rpi-imager-manifest")


if __name__=="__main__":
    unittest.main()
