//! All actions use isolated test directories. Test builds never call systemctl.
use super::*;
use crate::{crypto, invoke, service};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::Write,
    panic::{catch_unwind, AssertUnwindSafe},
    process::Command,
};
use tempfile::TempDir;
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Default)]
struct Mock {
    pointer: PathBuf,
    events: Vec<(String, bool)>,
    fail: BTreeSet<String>,
    cut: Option<String>,
}
impl Service for Mock {
    fn restart(&mut self, expected: &str, restoring: bool) -> bool {
        #[cfg(target_os = "linux")]
        let selected = fs::read_link(&self.pointer)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        #[cfg(not(target_os = "linux"))]
        let selected = fs::read_to_string(&self.pointer).unwrap();
        assert_eq!(selected, format!("releases/{expected}"));
        self.events.push((expected.to_string(), restoring));
        if self.cut.as_deref() == Some(expected) {
            panic!("power cut");
        }
        !self.fail.contains(expected)
    }
}

fn openssl() -> Command {
    Command::new(crypto::OPENSSL)
}

fn pair(secret: &Path, public: &Path) {
    crypto::openssl(
        openssl()
            .args(["genpkey", "-algorithm", "ED25519", "-out"])
            .arg(secret),
    )
    .unwrap();
    crypto::openssl(
        openssl()
            .arg("pkey")
            .arg("-in")
            .arg(secret)
            .args(["-pubout", "-out"])
            .arg(public),
    )
    .unwrap();
}

fn elf(version: &str) -> Vec<u8> {
    // Header and inert data only. The test double records a restart; no image is executed.
    let mut data = vec![0u8; 256];
    data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    data[16] = 3;
    data[18] = 183;
    data[20] = 1;
    data[24] = 128;
    data[32] = 64;
    data[52] = 64;
    data[54] = 56;
    data[56] = 1;
    data[64] = 1;
    data[68] = 5;
    data[96..104].copy_from_slice(&256u64.to_le_bytes());
    data[104..112].copy_from_slice(&256u64.to_le_bytes());
    data[180..180 + version.len()].copy_from_slice(version.as_bytes());
    data
}

fn release(path: &Path, version: &str) {
    files::mkdir(path, 0o755).unwrap();
    files::mkdir(&path.join("licenses"), 0o755).unwrap();
    files::mkdir(&path.join("licenses/more"), 0o755).unwrap();
    files::write_new(&path.join("momo"), &elf(version), 0o755).unwrap();
    files::write_new(
        &path.join("VERSION"),
        format!("{version}\n").as_bytes(),
        0o644,
    )
    .unwrap();
    files::write_new(
        &path.join("licenses/NOTICE.md"),
        "모모 시험 자료".as_bytes(),
        0o644,
    )
    .unwrap();
    files::write_new(
        &path.join("licenses/more/THIRD_PARTY.txt"),
        b"test notice",
        0o644,
    )
    .unwrap();
}

struct Fixture {
    device: Updater<Mock>,
    _dir: TempDir,
    workspace: PathBuf,
    secret: PathBuf,
    source: PathBuf,
    zip: PathBuf,
    userdata: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().to_owned();
        let base = workspace.join("app");
        files::mkdir(&base, 0o755).unwrap();
        files::mkdir(&base.join("releases"), 0o755).unwrap();
        let keys = workspace.join("keys");
        files::mkdir(&keys, 0o700).unwrap();
        let secret = keys.join("sign.pem");
        let public = keys.join("update-public.pem");
        pair(&secret, &public);
        let zip = workspace.join("test.zip");
        let source = workspace.join("source");
        release(&source, "1.0.2");
        release(&base.join("releases/1.0.1"), "1.0.1");
        let service = Mock {
            pointer: base.join("current"),
            ..Default::default()
        };
        let device = Updater {
            base,
            public,
            service,
        };
        let userdata = workspace.join("user-data");
        fs::write(&userdata, b"unchanged").unwrap();
        {
            let _bootstrap = device.lock().unwrap();
            device.switch("1.0.1").unwrap();
        }
        Self {
            device,
            _dir: dir,
            workspace,
            secret,
            source,
            zip,
            userdata,
        }
    }
    fn publish(&self) -> Result<Value> {
        archive::build(&self.source, "1.0.2", &self.zip, &self.secret)
    }
    fn apply(&mut self) -> Result<Value> {
        self.device.apply(&self.zip, None)
    }
    fn verify(&self) -> Result<Release> {
        Ok(archive::verify(&self.zip, None, &self.device.public, &self.workspace)?.release)
    }
    fn sign_data(&self, data: &[u8]) {
        // Only for exercising the verified-input parser with adversarial test records.
        fs::write(&self.zip, data).unwrap();
        let tmp = files::scratch(&self.workspace).unwrap();
        let sig = crypto::sign(&self.zip, &self.secret, tmp.path()).unwrap();
        fs::write(files::detached(&self.zip), sig).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert_eq!(fs::read(&self.userdata).unwrap(), b"unchanged");
            assert!(self.device.releases().join("1.0.1/momo").exists());
        }
    }
}

#[test]
fn published_zip_is_deterministic_and_verify_has_no_side_effect() {
    let t = Fixture::new();
    assert_eq!(
        t.publish().unwrap(),
        json!({"version":"1.0.2","files":4,"signed":true})
    );
    let other = t.workspace.join("other.zip");
    archive::build(&t.source, "1.0.2", &other, &t.secret).unwrap();
    assert_eq!(fs::read(&t.zip).unwrap(), fs::read(&other).unwrap());
    let signature = fs::read(files::detached(&t.zip)).unwrap();
    assert_eq!(signature.len(), 64);
    assert_eq!(signature, fs::read(files::detached(&other)).unwrap());
    assert_eq!(t.verify().unwrap().version, "1.0.2");
    assert!(t.device.service.events.is_empty());
    assert!(!t.device.state_file().exists());
    assert!(t.publish().is_err());
}

#[test]
fn apply_and_single_rollback_leave_monotone_high_water_mark() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    assert_eq!(
        t.apply().unwrap(),
        json!({"active":"1.0.2","health":true,"rollback":false})
    );
    assert_eq!(t.device.status().unwrap()["previous"], "1.0.1");
    assert_eq!(t.device.link().unwrap(), "1.0.2");
    let root = t.device.releases().join("1.0.2");
    files::exact_mode(&root.join("momo"), false, 0o755).unwrap();
    files::exact_mode(&root.join("VERSION"), false, 0o644).unwrap();
    files::exact_mode(&t.device.state_file(), false, 0o600).unwrap();
    fs::remove_file(&t.device.public).unwrap();
    assert_eq!(t.device.rollback().unwrap()["active"], "1.0.1");
    assert_eq!(t.device.status().unwrap()["highest"], "1.0.2");
    assert!(t.device.rollback().is_err());
    crypto::openssl(
        openssl()
            .arg("pkey")
            .arg("-in")
            .arg(&t.secret)
            .args(["-pubout", "-out"])
            .arg(&t.device.public),
    )
    .unwrap();
    assert!(t.apply().is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert_eq!(
        t.device.service.events,
        vec![("1.0.2".to_owned(), false), ("1.0.1".to_owned(), false)]
    );
}

#[test]
fn signature_is_checked_before_any_archive_processing() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    let mut raw = fs::read(&t.zip).unwrap();
    raw.extend_from_slice(b"tampered");
    fs::write(&t.zip, raw).unwrap();
    assert!(t.apply().unwrap_err().contains("Ed25519"));
    fs::write(files::detached(&t.zip), [0u8; 64]).unwrap();
    assert!(t.apply().is_err());
    fs::write(files::detached(&t.zip), b"short").unwrap();
    assert!(t.verify().is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(t.device.service.events.is_empty());
}

#[test]
fn health_requires_fresh_ready_native_display_and_correct_single_frame() {
    let valid = json!({"ok":true,"display":true,"native":"rust","rotation":90,"instance":"fresh","version":"1.0.2"});
    let line = format!("{valid}\n");
    assert_eq!(
        service::inspect(line.as_bytes(), Some("1.0.2")),
        Some("fresh".into())
    );
    assert!(service::inspect(line.as_bytes(), Some("1.0.1")).is_none());
    for (field, value) in [
        ("ok", json!(1)),
        ("ok", json!(false)),
        ("display", json!(false)),
        ("instance", json!("")),
        ("native", json!("other")),
        ("version", json!("1.0.1")),
        ("rotation", json!(180)),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        assert!(service::inspect(format!("{bad}\n").as_bytes(), Some("1.0.2")).is_none());
    }
    for bad in [
        valid.to_string(),
        format!("{line}{line}"),
        format!("{}{line}", " ".repeat(4096)),
        String::from("bad\n"),
    ] {
        assert!(service::inspect(bad.as_bytes(), Some("1.0.2")).is_none());
    }
}

#[test]
fn no_key_blocks_apply_and_verify_but_not_normal_startup() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    fs::remove_file(&t.device.public).unwrap();
    assert_eq!(t.device.recover().unwrap(), json!({"recovered":false}));
    assert_eq!(t.device.status().unwrap()["key_present"], false);
    assert!(t.verify().is_err() && t.apply().is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(t.device.service.events.is_empty());
}

#[test]
fn wrong_signer_and_non_ed25519_key_rejected() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    fs::remove_file(&t.device.public).unwrap();
    pair(&t.workspace.join("different.pem"), &t.device.public);
    assert!(t.apply().is_err());
    let other = t.workspace.join("other.pem");
    crypto::openssl(
        openssl()
            .args([
                "genpkey",
                "-algorithm",
                "EC",
                "-pkeyopt",
                "ec_paramgen_curve:P-256",
                "-out",
            ])
            .arg(&other),
    )
    .unwrap();
    crypto::openssl(
        openssl()
            .args(["pkey", "-in"])
            .arg(&other)
            .args(["-pubout", "-out"])
            .arg(&t.device.public),
    )
    .unwrap();
    assert!(t.verify().is_err());
    assert!(archive::build(&t.source, "1.0.2", &t.workspace.join("bad.zip"), &other).is_err());
    assert!(t.device.service.events.is_empty());
}

#[test]
fn malformed_release_tree_and_bad_elf_never_published() {
    let t = Fixture::new();
    for (name, content) in [
        ("licenses/key.pem", b"sensitive".as_slice()),
        ("licenses/notes.sqlite3", b"state"),
        ("licenses/private.txt", b"-----BEGIN PRIVATE KEY-----"),
        ("licenses/.env", b"state"),
        ("unlisted.txt", b"extra"),
        ("licenses/unfinished.json", b"bad\0text"),
    ] {
        let p = t.source.join(name);
        fs::write(&p, content).unwrap();
        assert!(t.publish().is_err());
        assert!(!t.zip.exists());
        fs::remove_file(p).unwrap();
    }
    assert!(archive::build(&t.source, "1.0.2", &t.source.join("bundle.zip"), &t.secret).is_err());
    assert!(archive::build(&t.source, "1.0.3", &t.zip, &t.secret).is_err());
    for (pos, byte) in [
        (0, 0),
        (4, 1),
        (5, 2),
        (16, 1),
        (18, 62),
        (32, 0),
        (56, 0),
        (68, 4),
        (96, 1),
    ] {
        let mut data = elf("1.0.2");
        data[pos] = byte;
        fs::write(t.source.join("momo"), data).unwrap();
        assert!(t.publish().is_err(), "bad ELF offset {pos}");
    }
    assert!(!t.zip.exists());
}

#[test]
fn health_failure_restores_prior_then_accepts_an_identical_signed_retry() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.device.service.fail.insert("1.0.2".into());
    assert!(t.apply().unwrap_err().contains("복귀했습니다"));
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    let j = t.device.status().unwrap();
    assert!(j["pending"].is_null());
    assert_eq!(j["highest"], "1.0.1");
    assert_eq!(
        t.device.service.events,
        vec![("1.0.2".to_owned(), false), ("1.0.1".to_owned(), true)]
    );
    t.device.service.fail.clear();
    assert!(t.apply().is_ok());
}

#[test]
fn both_services_failed_keeps_pending_for_boot_without_invoking_systemctl() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.device
        .service
        .fail
        .extend(["1.0.1".into(), "1.0.2".into()]);
    assert!(t.apply().unwrap_err().contains("부팅 복구"));
    assert_eq!(t.device.status().unwrap()["pending"], "1.0.2");
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    fs::remove_file(&t.device.public).unwrap();
    assert_eq!(t.device.recover().unwrap()["recovered"], true);
    assert_eq!(t.device.recover().unwrap()["recovered"], false);
    assert!(t.device.status().unwrap()["pending"].is_null());
    assert_eq!(t.device.service.events.len(), 2);
}

#[test]
fn power_lost_between_link_and_health_or_during_rollback() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.device.service.cut = Some("1.0.2".into());
    assert!(catch_unwind(AssertUnwindSafe(|| t.apply())).is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.2");
    assert_eq!(t.device.status().unwrap()["active"], "1.0.1");
    assert!(t.apply().is_err());
    assert_eq!(
        t.device.recover().unwrap(),
        json!({"recovered":true,"active":"1.0.1"})
    );
    assert_eq!(t.device.recover().unwrap(), json!({"recovered":false}));
    assert_eq!(t.device.service.events.len(), 1);
    t.device.service.cut = None;
    t.apply().unwrap();
    t.device.service.cut = Some("1.0.1".into());
    assert!(catch_unwind(AssertUnwindSafe(|| t.device.rollback())).is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(t.device.recover().unwrap()["recovered"].as_bool().unwrap());
    let status = t.device.status().unwrap();
    assert_eq!(status["active"], "1.0.2");
    assert_eq!(status["previous"], "1.0.1");
}

#[test]
fn journal_precedes_staging_and_allows_a_missing_link() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    let mut j = t.device.state().unwrap();
    j.pending = Some(t.verify().unwrap());
    t.device.store(&j).unwrap();
    assert!(!t.device.releases().join("1.0.2").exists());
    fs::remove_file(t.device.current()).unwrap();
    assert_eq!(t.device.recover().unwrap()["active"], "1.0.1");
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(t.device.service.events.is_empty());
}

#[test]
fn rollback_targets_must_match_exactly_and_journal_is_strict() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.apply().unwrap();
    fs::write(
        t.device.releases().join("1.0.1/licenses/NOTICE.md"),
        b"changed",
    )
    .unwrap();
    assert!(t.device.rollback().is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.2");
    for raw in [
        r#"{"active":"../wrong","pending":"x"}"#,
        r#"{"version":"1.0","version":"1.0"}"#,
        "{}",
    ] {
        fs::write(t.device.state_file(), raw).unwrap();
        assert!(t.device.recover().is_err());
    }
    assert_eq!(t.device.service.events.len(), 1);
}

#[test]
fn intact_prior_can_repair_changed_active() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.apply().unwrap();
    fs::write(
        t.device.releases().join("1.0.2/licenses/NOTICE.md"),
        b"changed",
    )
    .unwrap();
    assert!(t.device.status().is_err());
    assert_eq!(t.device.rollback().unwrap()["active"], "1.0.1");
}

#[test]
fn preexisting_different_target_is_never_replaced() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    let path = t.device.releases().join("1.0.2");
    release(&path, "1.0.2");
    let extra = path.join("licenses/extra.txt");
    fs::write(&extra, b"keep").unwrap();
    assert!(t.apply().is_err());
    assert_eq!(fs::read(extra).unwrap(), b"keep");
    assert!(t.device.service.events.is_empty());
}

#[test]
fn numeric_version_order_survives_rollback() {
    let mut t = Fixture::new();
    assert_eq!(
        version_number("1.0").unwrap(),
        version_number("1.0.0").unwrap()
    );
    assert!(version_number("1.10").unwrap() > version_number("1.9").unwrap());
    for bad in [
        "1",
        "1/2",
        "1.01",
        "01.1",
        "1.0.1-rc",
        "1.0\n",
        "1..0",
        "1.0.0.1",
        "1.0000000",
        "",
    ] {
        assert!(version_number(bad).is_err());
    }
    t.publish().unwrap();
    t.apply().unwrap();
    let next = t.workspace.join("next");
    release(&next, "1.10.0");
    let package = t.workspace.join("next.zip");
    archive::build(&next, "1.10.0", &package, &t.secret).unwrap();
    t.device.apply(&package, None).unwrap();
    assert_eq!(t.device.status().unwrap()["previous"], "1.0.2");
    assert_eq!(t.device.rollback().unwrap()["active"], "1.0.2");
    assert!(t.device.apply(&package, None).is_err());
    assert_eq!(t.device.status().unwrap()["highest"], "1.10.0");
}

#[test]
fn overlapping_process_and_low_space_are_declined() {
    let t = Fixture::new();
    let guard = t.device.lock().unwrap();
    assert!(t.device.status().is_err());
    drop(guard);
    assert_eq!(t.device.status().unwrap()["active"], "1.0.1");
    assert!(files::space(0, 8).is_err());
    assert!(files::space(0, u64::MAX).is_err());
    assert!(files::space(files::RESERVE + 8, 9).is_err());
    assert!(files::space(files::RESERVE + 9, 9).is_ok());
}

#[cfg(target_os = "linux")]
#[test]
fn public_permissions_and_out_of_tree_symlinks_fail_closed() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let mut t = Fixture::new();
    t.publish().unwrap();
    fs::set_permissions(&t.device.public, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(t.apply().is_err());
    fs::remove_file(t.device.current()).unwrap();
    symlink("../outside/releases/1.0.1", t.device.current()).unwrap();
    assert!(t.device.status().is_err());
    assert!(t.device.service.events.is_empty());
}

#[test]
fn command_line_never_accepts_an_apply_key_override() {
    let t = Fixture::new();
    let args = [
        OsString::from("build"),
        t.source.as_os_str().into(),
        "1.0.2".into(),
        t.zip.as_os_str().into(),
        "--key".into(),
        t.secret.as_os_str().into(),
    ];
    let r = invoke(&args).unwrap();
    assert_eq!(r["signed"], true);
    assert!(invoke(&args).is_err());
    assert!(!r.to_string().contains("sign.pem"));
    let mut verify = [
        OsString::from("verify"),
        t.zip.as_os_str().into(),
        "--public-key".into(),
        t.device.public.as_os_str().into(),
    ];
    assert_eq!(invoke(&verify).unwrap()["valid"], true);
    verify[0] = "apply".into();
    assert_eq!(invoke(&verify).unwrap_err(), crate::USAGE);
}

fn archive_fixture(name: &str, link: bool, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut manifest = json!({"format":FORMAT,"version":"1.0.2","files":{}});
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let entries = [
        ("momo", elf("1.0.2")),
        ("VERSION", b"1.0.2\n".to_vec()),
        ("licenses/B.txt", b"Other".to_vec()),
        (name, b"License".to_vec()),
    ];
    for (path, data) in entries {
        let mode = if path == "momo" { 0o755 } else { 0o644 };
        let options = SimpleFileOptions::default()
            .system(zip::System::Unix)
            .unix_permissions(mode);
        if link && path == name {
            zip.add_symlink(path, "/etc", options).unwrap();
        } else {
            zip.start_file(path, options).unwrap();
            zip.write_all(&data).unwrap();
        }
        manifest["files"][path] =
            json!({"size":data.len(),"sha256":format!("{:x}",Sha256::digest(&data))});
    }
    edit(&mut manifest);
    zip.start_file(
        "manifest.json",
        SimpleFileOptions::default()
            .system(zip::System::Unix)
            .unix_permissions(0o644),
    )
    .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn even_signed_paths_and_case_collisions_cannot_escape_the_stage() {
    let mut t = Fixture::new();
    t.sign_data(&archive_fixture("licenses/A.txt", false, |_| {}));
    assert_eq!(t.verify().unwrap().version, "1.0.2");
    for candidate in [
        "licenses/../escape.txt",
        "/etc/hosts",
        r"licenses\..\outside.txt",
        "private.xlsx",
        "licenses/file.sqlite3",
        "licenses/.env",
        "licenses/b.txt",
        "licenses/AUX.txt",
        "licenses/secret.pem",
    ] {
        t.sign_data(&archive_fixture(candidate, false, |_| {}));
        assert!(t.apply().is_err(), "{candidate}");
    }
    t.sign_data(&archive_fixture("licenses/A.txt", true, |_| {}));
    assert!(t.verify().is_err());
    let mut duplicate = archive_fixture("licenses/A.txt", false, |_| {});
    let search = b"licenses/A.txt";
    for p in 0..duplicate.len() - search.len() {
        if &duplicate[p..p + search.len()] == search {
            duplicate[p + 9] = b'B';
        }
    }
    t.sign_data(&duplicate);
    assert!(t.verify().is_err());
    assert!(t.device.service.events.is_empty());
    assert!(!t.workspace.join("escape.txt").exists());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
}

#[test]
fn invalid_metadata_and_mismatched_release_version_rejected_after_signature() {
    let t = Fixture::new();
    for field in 0..6 {
        let bad = archive_fixture("licenses/A.txt", false, |m| match field {
            0 => m["files"]["momo"]["size"] = json!(1),
            1 => m["files"]["momo"]["sha256"] = json!("f".repeat(64)),
            2 => m["version"] = json!("1.0.3"),
            3 => m["format"] = json!("deskpet-app-1"),
            4 => m["files"]["momo"]["size"] = json!(true),
            _ => m["extra"] = json!(1),
        });
        t.sign_data(&bad);
        assert!(t.verify().is_err());
    }
    assert!(t.device.service.events.is_empty());
}

#[test]
fn approved_revision_cannot_turn_into_a_different_signed_archive_at_the_same_path() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    let original = t.verify().unwrap();
    let approved = original.sha256;
    let candidate_data = fs::read(&t.zip).unwrap();
    let candidate_signature = fs::read(files::detached(&t.zip)).unwrap();
    let changed_zip = t.workspace.join("replaced.zip");
    fs::write(
        t.source.join("licenses/NOTICE.md"),
        b"new, signed, not approved",
    )
    .unwrap();
    archive::build(&t.source, "1.0.2", &changed_zip, &t.secret).unwrap();
    fs::copy(&changed_zip, &t.zip).unwrap();
    fs::copy(files::detached(&changed_zip), files::detached(&t.zip)).unwrap();
    let changed = t.verify().unwrap();
    assert_eq!(changed.version, original.version);
    assert_ne!(changed.sha256, approved);
    assert!(t
        .device
        .apply_expected(&t.zip, &approved)
        .unwrap_err()
        .contains("변경"));
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(!t.device.state_file().exists());
    assert!(!t.device.releases().join("1.0.2").exists());
    assert!(t.device.service.events.is_empty());
    fs::write(&t.zip, candidate_data).unwrap();
    fs::write(files::detached(&t.zip), candidate_signature).unwrap();
    assert_eq!(
        t.device.apply_expected(&t.zip, &approved).unwrap()["active"],
        "1.0.2"
    );
    let journal = fs::read(t.device.state_file()).unwrap();
    assert!(t.device.apply_expected(&t.zip, &approved).is_err());
    assert_eq!(journal, fs::read(t.device.state_file()).unwrap());
    assert_eq!(t.device.service.events.len(), 1);
}

#[test]
fn stale_rollback_cannot_select_a_different_previous_release() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    let verified = t.verify().unwrap();
    t.device.apply_expected(&t.zip, &verified.sha256).unwrap();
    let confirmed = t.device.status().unwrap()["previous"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(confirmed, "1.0.1");
    let next = t.workspace.join("third");
    release(&next, "1.0.3");
    let replacement = t.workspace.join("third.zip");
    archive::build(&next, "1.0.3", &replacement, &t.secret).unwrap();
    t.device.apply(&replacement, None).unwrap();
    let initial = fs::read(t.device.state_file()).unwrap();
    assert!(t
        .device
        .rollback_expected(&confirmed)
        .unwrap_err()
        .contains("변경"));
    assert_eq!(initial, fs::read(t.device.state_file()).unwrap());
    assert_eq!(t.device.link().unwrap(), "1.0.3");
    assert_eq!(t.device.service.events.len(), 2);
    let reply = t.device.rollback_expected("1.0.2").unwrap();
    assert_eq!(reply["active"], "1.0.2");
    assert_eq!(reply["rollback"], true);
    assert_eq!(t.device.status().unwrap()["highest"], "1.0.3");
    assert!(t.device.rollback_expected("1.0.2").is_err());
    assert_eq!(t.device.service.events.len(), 3);
}

#[test]
fn expected_version_is_not_a_substitute_for_the_trusted_previous_hash() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    t.apply().unwrap();
    let prior = t.device.status().unwrap()["previous"]
        .as_str()
        .unwrap()
        .to_owned();
    let journal = fs::read(t.device.state_file()).unwrap();
    let mut altered = elf("1.0.1");
    altered[231] = 43;
    fs::write(t.device.releases().join("1.0.1/momo"), altered).unwrap();
    assert!(t.device.rollback_expected(&prior).is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.2");
    assert_eq!(t.device.service.events.len(), 1);
    assert_eq!(journal, fs::read(t.device.state_file()).unwrap());
}

#[test]
fn malformed_approval_and_key_substitution_are_rejected() {
    let mut t = Fixture::new();
    t.publish().unwrap();
    for bad in [
        "",
        "../outside",
        "0a",
        &"f".repeat(63),
        &"A".repeat(64),
        &"3".repeat(65),
    ] {
        assert_eq!(t.device.apply_expected(&t.zip, bad).unwrap_err(), MALFORMED);
    }
    for bad in ["", "0a", "1.0.1\n", "1.01.2", "-1.0.2", "1.2.3/other"] {
        assert!(t.device.rollback_expected(bad).is_err());
    }
    for extra in ["--signature", "--public-key", "--force"] {
        let arguments = [
            OsString::from("apply-expected"),
            t.zip.as_os_str().into(),
            "f".repeat(64).into(),
            extra.into(),
            t.secret.as_os_str().into(),
        ];
        assert_eq!(invoke(&arguments).unwrap_err(), crate::USAGE);
    }
    let id = t.verify().unwrap().sha256;
    let _lock = t.device.lock().unwrap();
    assert!(t.device.apply_expected(&t.zip, &id).is_err());
    assert!(t.device.rollback_expected("1.0.1").is_err());
    assert_eq!(t.device.link().unwrap(), "1.0.1");
    assert!(!t.device.state_file().exists());
    assert!(t.device.service.events.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn compromised_staging_modes_are_not_accepted_for_approved_jobs() {
    use std::os::unix::fs::PermissionsExt;
    let mut t = Fixture::new();
    t.publish().unwrap();
    let digest = t.verify().unwrap().sha256;
    for path in [t.zip.clone(), files::detached(&t.zip), t.workspace.clone()] {
        let before = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).unwrap();
        let result = t.device.apply_expected(&t.zip, &digest);
        fs::set_permissions(&path, before).unwrap();
        assert!(result.is_err());
    }
    assert!(t.device.service.events.is_empty());
    assert!(!t.device.state_file().exists());
}
