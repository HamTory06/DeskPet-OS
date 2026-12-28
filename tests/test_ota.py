"""Real OpenSSL signatures on disposable releases. Never contact a live service."""
from __future__ import annotations

import io
import json
import os
import shutil
import stat
import subprocess
import tempfile
import unittest
import warnings
import zipfile
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import patch

from install import ota


class PowerCut(BaseException):
    """Bypass ordinary exception rollback to exercise the boot journal."""


class TestDevice(ota.Updater):
    """Windows may lack symlink privileges. Linux runs the production switch."""

    if os.name == "nt":
        def _link(self):
            value = self.current.read_text(encoding="ascii")
            ota._version(value)
            return value

        def _switch(self, version):
            ota._version(version)
            ota._atomic(self.current, version.encode("ascii"))


class Service:
    def __init__(self):
        self.events = []
        self.fail = set()
        self.cut = None
        self.device = None

    def restart(self, version, *, restoring=False):
        if self.device._link() != version:
            raise AssertionError("service pointed at wrong release")
        self.events.append((version, restoring))
        if self.cut == version:
            raise PowerCut()
        return version not in self.fail


def release(directory, version):
    (directory / "deskpet/web").mkdir(parents=True)
    (directory / "vendor").mkdir()
    (directory / "deskpet/__init__.py").write_text(f'VERSION = "{version}"\n', encoding="utf-8")
    (directory / "deskpet/web/index.html").write_text(f"모모 {version}", encoding="utf-8")
    (directory / "vendor/dependency.txt").write_text("local", encoding="utf-8")
    return directory


class OTATests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.keys = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.keys.cleanup)
        cls.signer = Path(cls.keys.name) / "sign.pem"
        cls.verifier = Path(cls.keys.name) / "verify.pem"
        cls.unrelated = Path(cls.keys.name) / "other.pem"
        for key in (cls.signer, cls.unrelated):
            ota._crypto("genpkey", "-algorithm", "Ed25519", "-out", key)
        ota._crypto("pkey", "-in", cls.signer, "-pubout", "-out", cls.verifier)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.root = self.work / "device"
        self.service = Service()
        self.device = TestDevice(self.root, service=self.service)
        self.service.device = self.device
        self.a = release(self.device.releases / "1.0", "1.0")
        self.device.meta.mkdir(mode=0o700)
        self.device._switch("1.0")
        self.device.public.parent.mkdir(parents=True)
        shutil.copyfile(self.verifier, self.device.public)
        self.data = self.root / "var/lib/deskpet/user-data"
        self.data.parent.mkdir(parents=True)
        self.data.write_bytes(b"unchanged")
        self.app = release(self.work / "source", "1.1")
        self.bundle = self.work / "deskpet-1.1.zip"
        self.signature = Path(str(self.bundle) + ".sig")

    def tearDown(self):
        self.assertEqual(self.data.read_bytes(), b"unchanged")
        self.assertTrue(self.a.exists())

    def publish(self):
        return ota.build(self.app, "1.1", self.bundle, self.signer)

    def signed_fixture(self, entries, manifest=None):
        if manifest is None:
            manifest = ota._json({"format": ota.FORMAT, "version": "1.1", "files": {}})
        with warnings.catch_warnings(), zipfile.ZipFile(self.bundle, "w") as archive:
            warnings.simplefilter("ignore", UserWarning)
            for key, value in entries:
                archive.writestr(key, value)
            archive.writestr("manifest.json", manifest)
        self.signature.write_bytes(ota._crypto("pkeyutl", "-sign", "-rawin", "-inkey",
                                               self.signer, "-in", self.bundle))

    def test_publish_verify_deterministic_zip_and_separate_signature(self):
        (self.app / "deskpet/__pycache__").mkdir()
        (self.app / "deskpet/__pycache__/old.pyc").write_bytes(b"unneeded")
        (self.app / "local-state.sqlite").write_bytes(b"not included")
        self.assertEqual(self.publish()["files"], 3)
        copy = self.work / "copy.zip"
        ota.build(self.app, "1.1", copy, self.signer)
        self.assertEqual(copy.read_bytes(), self.bundle.read_bytes())
        self.assertEqual(Path(str(copy) + ".sig").read_bytes(), self.signature.read_bytes())
        self.assertEqual(self.signature.stat().st_size, 64)
        with zipfile.ZipFile(copy) as reader:
            self.assertEqual(sorted(reader.namelist()), [
                "deskpet/__init__.py", "deskpet/web/index.html", "manifest.json", "vendor/dependency.txt"])
        result = self.device.verify(self.bundle)
        self.assertTrue(result["valid"])
        self.assertEqual(result["version"], "1.1")
        self.assertFalse(self.device.journal.exists())
        self.assertEqual(self.service.events, [])
        with self.assertRaises(ota.OTAError):
            self.publish()

    def test_public_key_required_and_no_network_boot_when_not_registered(self):
        self.publish()
        self.device.public.unlink()
        self.assertEqual(self.device.recover(), {"recovered": False})
        self.assertFalse(self.device.status()["key_present"])
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.assertEqual(self.device._link(), "1.0")
        self.assertEqual(self.service.events, [])

    def test_signature_tamper_rejected_before_zip_reader(self):
        self.publish()
        raw = self.bundle.read_bytes()
        self.bundle.write_bytes(raw + b"tampered")
        with patch.object(ota, "_unpack") as reader, self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        reader.assert_not_called()
        self.bundle.write_bytes(raw)
        self.signature.write_bytes(b"\0" * 64)
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.signature.write_bytes(b"short")
        with self.assertRaises(ota.OTAError):
            self.device.verify(self.bundle)
        self.assertEqual(self.service.events, [])

    def test_wrong_key_and_other_signature_algorithm_rejected(self):
        self.publish()
        ota._crypto("pkey", "-in", self.unrelated, "-pubout", "-out", self.device.public)
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        other = self.work / "p256.pem"
        ota._crypto("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", other)
        ota._crypto("pkey", "-in", other, "-pubout", "-out", self.device.public)
        with self.assertRaises(ota.OTAError):
            self.device.verify(self.bundle)
        with self.assertRaises(ota.OTAError):
            ota.build(self.app, "1.1", self.work / "bad.zip", other)
        self.assertEqual(self.service.events, [])

    def test_signed_path_traversal_symlink_and_duplicate_rejected(self):
        symlink = zipfile.ZipInfo("deskpet/log")
        symlink.create_system = 3
        symlink.external_attr = (stat.S_IFLNK | 0o777) << 16
        for entries in [[("deskpet/../../escape", "x")], [("/etc/machine-id", "x")],
                        [(r"deskpet\..\evil", "x")], [("var/lib/deskpet/user-data", "x")],
                        [("deskpet/state.db", "x")], [("deskpet/.env", "x")],
                        [("deskpet/entry.py", "x"), ("deskpet/entry.py", "y")],
                        [("deskpet/entry.py", "x"), ("deskpet/Entry.py", "y")],
                        [(symlink, "/etc")]]:
            with self.subTest(item=str(entries[0][0])):
                self.signed_fixture(entries)
                with self.assertRaises(ota.OTAError):
                    self.device.apply(self.bundle)
        self.assertFalse((self.work / "escape").exists())
        self.assertEqual(self.service.events, [])

    def test_manifest_digest_size_and_version_mismatch(self):
        data = b'VERSION = "1.1"'
        key = "deskpet/__init__.py"
        for version, meta in [("1.1", {"size": len(data), "sha256": "f" * 64}),
                              ("1.1", {**ota._record(data), "size": 1}),
                              ("1.2", ota._record(data)), ("../1.1", ota._record(data))]:
            manifest = ota._json({"format": ota.FORMAT, "version": version, "files": {key: meta}})
            self.signed_fixture([(key, data)], manifest)
            with self.assertRaises(ota.OTAError):
                self.device.apply(self.bundle)
        self.assertEqual(self.service.events, [])

    def test_private_files_and_incompatible_releases_cannot_be_signed(self):
        for name, data in [("notes.sqlite3", b"data"), ("secret.key", b"confidential"),
                           ("app.txt", b"-----BEGIN PRIVATE KEY-----")]:
            path = self.app / "deskpet" / name
            path.write_bytes(data)
            with self.assertRaises(ota.OTAError):
                self.publish()
            path.unlink()
        with self.assertRaises(ota.OTAError):
            ota.build(self.app, "1.2", self.bundle, self.signer)
        with self.assertRaises(ota.OTAError):
            ota.build(self.app, "1.1", self.app / "vendor/release.zip", self.signer)
        self.assertFalse(self.bundle.exists())

    def test_preflight_limits_and_disk_space(self):
        self.publish()
        for field, value in [("MAX_ARCHIVE", 1), ("MAX_FILES", 1), ("MAX_FILE", 3),
                             ("MAX_MANIFEST", 1), ("MAX_TOTAL", 3)]:
            with self.subTest(field=field), patch.object(ota, field, value), self.assertRaises(ota.OTAError):
                self.device.verify(self.bundle)
        with patch.object(shutil, "disk_usage") as usage, self.assertRaises(ota.OTAError):
            usage.return_value.free = 0
            self.device.apply(self.bundle)
        self.assertEqual(self.service.events, [])

    def test_application_switch_health_and_one_generation_rollback(self):
        self.publish()
        result = self.device.apply(self.bundle)
        self.assertEqual(result, {"active": "1.1", "health": True, "rollback": False})
        self.assertEqual(self.device.status()["previous"], "1.0")
        if os.name == "posix":
            self.assertEqual(os.readlink(self.device.current), "releases/1.1")
            self.assertEqual(self.device.current.resolve(), self.device.releases / "1.1")
            self.assertEqual((self.device.current / "deskpet/web/index.html").read_text(encoding="utf-8"), "모모 1.1")
            self.assertEqual(self.device.journal.stat().st_mode & 0o777, 0o600)
            self.assertEqual((self.device.current / "deskpet").stat().st_mode & 0o777, 0o755)
        self.device.public.unlink()
        self.assertEqual(self.device.rollback()["active"], "1.0")
        self.assertEqual(self.device.status()["highest"], "1.1")
        self.assertEqual(self.service.events, [("1.1", False), ("1.0", False)])
        with self.assertRaises(ota.OTAError):
            self.device.rollback()
        shutil.copyfile(self.verifier, self.device.public)
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.assertEqual(self.device._link(), "1.0")

    def test_newer_version_order_and_prior_target(self):
        self.publish()
        self.device.apply(self.bundle)
        higher = self.work / "newer.zip"
        ota.build(release(self.work / "newer", "1.10"), "1.10", higher, self.signer)
        self.device.apply(higher)
        self.assertEqual(self.device.status()["previous"], "1.1")
        self.assertEqual(self.device.rollback()["active"], "1.1")
        with self.assertRaises(ota.OTAError):
            self.device.apply(higher)
        self.assertEqual(self.device.status()["highest"], "1.10")
        for name in ("01.1", "1", "1.0.0.rc", "1/2", "1.01", "1.0\n", "", False, None):
            with self.assertRaises(ota.OTAError):
                ota._version(name)

    def test_bad_health_rolls_back_and_identical_signed_retry_is_possible(self):
        self.publish()
        self.service.fail.add("1.1")
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.assertEqual(self.service.events, [("1.1", False), ("1.0", True)])
        self.assertEqual(self.device._link(), "1.0")
        self.assertIsNone(self.device.status()["pending"])
        self.assertEqual(self.device.status()["highest"], "1.0")
        self.service.fail.clear()
        self.assertTrue(self.device.apply(self.bundle)["health"])

    def test_restore_failure_keeps_boot_recovery_pending(self):
        self.publish()
        self.service.fail.update(("1.0", "1.1"))
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.assertEqual(self.device.status()["pending"], "1.1")
        self.assertEqual(self.device._link(), "1.0")
        self.assertTrue(self.device.recover()["recovered"])
        self.assertIsNone(self.device.status()["pending"])
        self.assertEqual(len(self.service.events), 2)

    def test_power_interruption_between_link_and_health_is_idempotent(self):
        self.publish()
        self.service.cut = "1.1"
        with self.assertRaises(PowerCut):
            self.device.apply(self.bundle)
        self.assertEqual(self.device._link(), "1.1")
        self.assertEqual(self.device.status()["active"], "1.0")
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        fresh = TestDevice(self.root, service=self.service)
        self.assertEqual(fresh.recover(), {"recovered": True, "active": "1.0"})
        self.assertEqual(fresh.recover(), {"recovered": False})
        self.assertEqual(fresh._link(), "1.0")
        self.assertEqual(self.service.events, [("1.1", False)])
        self.service.cut = None
        self.assertTrue(fresh.apply(self.bundle)["health"])

    def test_power_interruption_before_rename_and_during_rollback(self):
        self.publish()
        with patch.object(self.device, "_switch", side_effect=PowerCut()), self.assertRaises(PowerCut):
            self.device.apply(self.bundle)
        self.assertEqual(self.device._link(), "1.0")
        self.assertTrue(self.device.recover()["recovered"])
        self.device.apply(self.bundle)
        self.service.cut = "1.0"
        with self.assertRaises(PowerCut):
            self.device.rollback()
        self.assertEqual(self.device._link(), "1.0")
        self.assertTrue(self.device.recover()["recovered"])
        self.assertEqual(self.device._link(), "1.1")
        self.assertEqual(self.device.status()["previous"], "1.0")

    def test_interrupted_initial_staging_does_not_require_target_to_exist(self):
        self.publish()
        state = self.device._state()
        candidate = self.device.verify(self.bundle)
        del candidate["valid"]
        self.device._store({**state, "pending": candidate})
        self.assertFalse((self.device.releases / "1.1").exists())
        self.assertTrue(self.device.recover()["recovered"])
        self.assertEqual(self.device._link(), "1.0")
        self.assertEqual(self.service.events, [])

    def test_corrupted_previous_release_or_journal_never_executes(self):
        self.publish()
        self.device.apply(self.bundle)
        (self.a / "deskpet/web/index.html").write_text("changed")
        with self.assertRaises(ota.OTAError):
            self.device.rollback()
        self.assertEqual(self.device._link(), "1.1")
        self.device.journal.write_bytes(b'{"active":"../unexpected","pending":"x"}')
        with self.assertRaises(ota.OTAError):
            self.device.recover()
        with self.assertRaises(ota.OTAError):
            ota._decode(b'{"version":"1.0","version":"1.1"}')
        self.assertEqual(self.service.events, [("1.1", False)])

    def test_preexisting_target_is_not_overwritten(self):
        self.publish()
        target = release(self.device.releases / "1.1", "1.1")
        custom = target / "deskpet/custom.py"
        custom.write_text("preserve")
        with self.assertRaises(ota.OTAError):
            self.device.apply(self.bundle)
        self.assertEqual(custom.read_text(), "preserve")
        self.assertEqual(self.service.events, [])

    def test_rejects_overlapping_process_or_untrusted_permissions(self):
        with self.device._lock(), self.assertRaises(ota.OTAError):
            self.device.status()
        if os.name == "posix":
            self.publish()
            self.device.public.chmod(0o666)
            with self.assertRaises(ota.OTAError):
                self.device.apply(self.bundle)
            self.device.public.chmod(0o644)
            self.device.current.unlink()
            self.device.current.symlink_to("../other/releases/1.0")
            with self.assertRaises(ota.OTAError):
                self.device.status()
        self.assertEqual(self.service.events, [])

    def test_health_requires_exact_version_true_small_json_and_complete_frame(self):
        for body, accepted in [(b'{"ok":true,"version":"1.1"}\n', True),
                               (b'{"ok":1,"version":"1.1"}\n', False),
                               (b'{"ok":true,"version":"1.0"}\n',False),
                               (b'{"ok":true,"version":"1.1"}',False),
                               (b" "*4096+b"\n",False), (b"not JSON\n",False)]:
            with self.subTest(frame=body[:32]), patch.object(ota._Service,"_status_payload",return_value=body):
                self.assertEqual(ota._Service._probe("1.1"),accepted)
        with patch.object(ota._Service,"_status_payload",side_effect=OSError):
            self.assertFalse(ota._Service._probe("1.1"))

    def test_service_commands_are_fixed_and_no_host_access_in_temporary_roots(self):
        with self.assertRaises(ota.OTAError):
            ota.Updater(self.root)
        with self.assertRaises(ota.OTAError):
            ota.Updater(self.root, service=ota._Service())
        with patch.object(subprocess, "run") as run, patch.object(ota._Service, "_probe", return_value=True):
            run.return_value.returncode = 0
            self.assertTrue(ota._Service().restart("1.1", restoring=True))
            self.assertEqual([c.args[0] for c in run.call_args_list], [
                ["/usr/bin/systemctl", "reset-failed", "deskpet.service"],
                ["/usr/bin/systemctl", "restart", "deskpet.service"]])

    def test_build_cli_no_key_material_printed(self):
        out, err = io.StringIO(), io.StringIO()
        argv = ["build", str(self.app), "1.1", str(self.bundle), "--key", str(self.signer)]
        with redirect_stdout(out), redirect_stderr(err):
            self.assertEqual(ota.main(argv), 0)
            self.assertEqual(ota.main(argv), 1)
        self.assertTrue(json.loads(out.getvalue())["signed"])
        self.assertNotIn(str(self.signer), out.getvalue() + err.getvalue())
        self.assertNotIn("PRIVATE KEY", out.getvalue() + err.getvalue())
