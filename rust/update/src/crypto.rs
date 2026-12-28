//! OpenSSL performs all signature operations on a fixed, private input file.
use crate::{ensure, files, Result};
use std::{path::Path, process::Command, time::Duration};

#[cfg(windows)]
pub(crate) const OPENSSL: &str = r"C:\Program Files\Git\usr\bin\openssl.exe";
#[cfg(not(windows))]
pub(crate) const OPENSSL: &str = "/usr/bin/openssl";
const CRYPTO_ERROR: &str = "Ed25519 키 또는 서명을 검증할 수 없습니다.";
const KEY_NEEDED: &str = "업데이트 공개키가 등록되지 않았습니다.";
const MAX_KEY: u64 = 8192;

pub(crate) fn openssl(cmd: &mut Command) -> Result<()> {
    ensure(
        files::run(cmd, Duration::from_secs(40)).map_err(|_| "OpenSSL 실행을 확인하세요.")?,
        CRYPTO_ERROR,
    )
}

fn check_key(key: &Path, public: bool, work: &Path) -> Result<()> {
    ensure(
        files::exists(key)?,
        if public {
            KEY_NEEDED
        } else {
            "서명 키가 없습니다."
        },
    )?;
    let metadata = files::trusted(key, false)?;
    ensure((1..=MAX_KEY).contains(&metadata.len()), CRYPTO_ERROR)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        ensure(
            public || metadata.mode() & 0o077 == 0,
            "개인키는 소유자만 읽을 수 있어야 합니다.",
        )?;
    }
    let report = work.join("algorithm.txt");
    let mut inspect = Command::new(OPENSSL);
    inspect.arg("pkey");
    if public {
        inspect.arg("-pubin");
    }
    openssl(
        inspect
            .arg("-in")
            .arg(key)
            .args(["-text_pub", "-noout", "-out"])
            .arg(&report),
    )?;
    ensure(
        files::read(&report, MAX_KEY)?.starts_with(b"ED25519 Public-Key:"),
        "Ed25519 키가 필요합니다.",
    )
}

pub fn sign(snapshot: &Path, key: &Path, work: &Path) -> Result<Vec<u8>> {
    check_key(key, false, work)?;
    let signature = work.join("signed");
    openssl(
        Command::new(OPENSSL)
            .args(["pkeyutl", "-sign", "-rawin", "-inkey"])
            .arg(key)
            .arg("-in")
            .arg(snapshot)
            .arg("-out")
            .arg(&signature),
    )?;
    let bytes = files::read(&signature, 64)?;
    ensure(bytes.len() == 64, CRYPTO_ERROR)?;
    Ok(bytes)
}

pub fn verify(snapshot: &Path, signature: &Path, key: &Path, work: &Path) -> Result<()> {
    ensure(files::exists(key)?, KEY_NEEDED)?;
    files::trusted(key, false)?;
    // The exact public key selected for type checking must also verify the snapshot.
    let trusted = work.join("trusted.pem");
    files::write_new(&trusted, &files::read(key, MAX_KEY)?, 0o600)?;
    check_key(&trusted, true, work)?;
    let detached = work.join("detached");
    let data = files::read(signature, 64)?;
    ensure(data.len() == 64, "전자 서명의 길이가 올바르지 않습니다.")?;
    files::write_new(&detached, &data, 0o600)?;
    openssl(
        Command::new(OPENSSL)
            .args(["pkeyutl", "-verify", "-pubin", "-rawin", "-inkey"])
            .arg(&trusted)
            .arg("-in")
            .arg(snapshot)
            .arg("-sigfile")
            .arg(detached),
    )
}
