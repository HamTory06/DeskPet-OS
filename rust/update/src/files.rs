//! Bound all input, avoid implicit following of device paths and links,
//! keep the journal and staging area on the same filesystem as releases.
use crate::{ensure, Result, IO};
#[cfg(target_os = "linux")]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::{Builder, NamedTempFile, TempDir};

pub const RESERVE: u64 = 16 * 1024 * 1024;
const TRUST: &str = "업데이트 파일 종류, 소유자 및 쓰기 권한을 확인하세요.";
const SPACE: &str = "업데이트 사본 및 릴리스를 보관할 저장 공간이 부족합니다.";
const LENGTH: &str = "입력 파일의 길이를 확인하세요.";

pub fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(IO),
    }
}

pub fn trusted(path: &Path, dir: bool) -> Result<fs::Metadata> {
    let data = fs::symlink_metadata(path).map_err(|_| TRUST)?;
    ensure(if dir { data.is_dir() } else { data.is_file() }, TRUST)?;
    #[cfg(target_os = "linux")]
    {
        ensure(
            data.uid() == rustix::process::geteuid().as_raw() && data.mode() & 0o022 == 0,
            TRUST,
        )?;
        if !dir {
            ensure(data.nlink() == 1, TRUST)?;
        }
    }
    Ok(data)
}

pub fn exact_mode(path: &Path, dir: bool, mode: u32) -> Result<()> {
    let info = trusted(path, dir)?;
    #[cfg(target_os = "linux")]
    ensure(info.mode() & 0o7777 == mode, TRUST)?;
    #[cfg(not(target_os = "linux"))]
    let _ = (info, mode);
    Ok(())
}

pub fn same_disk(a: &Path, b: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    ensure(
        trusted(a, true)?.dev() == trusted(b, true)?.dev(),
        "앱과 전환 기록은 같은 파일시스템에 두세요.",
    )?;
    #[cfg(not(target_os = "linux"))]
    let _ = (a, b);
    Ok(())
}

pub fn space(free: u64, bytes: u64) -> Result<()> {
    ensure(
        bytes.checked_add(RESERVE).is_some_and(|goal| free >= goal),
        SPACE,
    )
}

pub fn enough(folder: &Path, bytes: u64) -> Result<()> {
    space(fs2::available_space(folder).map_err(|_| IO)?, bytes)
}

fn regular(path: &Path, max: u64) -> Result<(File, u64)> {
    let before = fs::symlink_metadata(path).map_err(|_| IO)?;
    ensure(before.is_file(), TRUST)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    options
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32);
    let f = options.open(path).map_err(|_| IO)?;
    let now = f.metadata().map_err(|_| IO)?;
    ensure(
        now.is_file() && now.len() <= max && now.len() == before.len(),
        LENGTH,
    )?;
    #[cfg(target_os = "linux")]
    ensure(
        now.dev() == before.dev() && now.ino() == before.ino(),
        TRUST,
    )?;
    Ok((f, now.len()))
}

pub fn bounded<R: Read>(input: R, n: u64) -> Result<Vec<u8>> {
    let cap = usize::try_from(n).map_err(|_| LENGTH)?;
    let mut data = Vec::new();
    data.try_reserve_exact(cap).map_err(|_| LENGTH)?;
    input
        .take(n.checked_add(1).ok_or(LENGTH)?)
        .read_to_end(&mut data)
        .map_err(|_| IO)?;
    ensure(data.len() == cap, LENGTH)?;
    Ok(data)
}

pub fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let (input, n) = regular(path, limit)?;
    bounded(input, n)
}

pub fn permission(file: &File, mode: u32) -> Result<()> {
    #[cfg(target_os = "linux")]
    file.set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|_| IO)?;
    #[cfg(not(target_os = "linux"))]
    let _ = (file, mode);
    Ok(())
}

pub fn new_file(path: &Path, mode: u32) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(target_os = "linux")]
    options.mode(mode);
    let f = options
        .open(path)
        .map_err(|_| "기존 파일을 덮어쓰지 않습니다. 저장 경로를 확인하세요.")?;
    permission(&f, mode)?;
    Ok(f)
}

pub fn write_new(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let mut f = new_file(path, mode)?;
    f.write_all(data).map_err(|_| IO)?;
    f.sync_all().map_err(|_| IO)
}

/// Copy a regular input just once. The verifier and decoder use this same snapshot.
pub fn snapshot(from: &Path, to: &Path, max: u64, mode: u32) -> Result<()> {
    let (input, n) = regular(from, max)?;
    enough(to.parent().ok_or(IO)?, n)?;
    let mut dest = new_file(to, mode)?;
    let count = std::io::copy(&mut input.take(n + 1), &mut dest).map_err(|_| IO)?;
    ensure(count == n, LENGTH)?;
    dest.sync_all().map_err(|_| IO)
}

pub fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::NOFOLLOW).bits() as i32,
            )
            .open(path)
            .map_err(|_| IO)?;
        dir.sync_all().map_err(|_| IO)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = path;
    Ok(())
}

pub fn mkdir(path: &Path, mode: u32) -> Result<()> {
    #[cfg(target_os = "linux")]
    DirBuilder::new().mode(mode).create(path).map_err(|_| IO)?;
    #[cfg(not(target_os = "linux"))]
    DirBuilder::new().create(path).map_err(|_| IO)?;
    #[cfg(target_os = "linux")]
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|_| IO)?;
    exact_mode(path, true, mode)
}

pub fn scratch(parent: &Path) -> Result<TempDir> {
    let mut builder = Builder::new();
    builder.prefix(".deskpet-stage-");
    #[cfg(target_os = "linux")]
    builder.permissions(fs::Permissions::from_mode(0o700));
    let d = builder.tempdir_in(parent).map_err(|_| IO)?;
    exact_mode(d.path(), true, 0o700)?;
    Ok(d)
}

pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or(IO)?;
    let mut temp = NamedTempFile::new_in(dir).map_err(|_| IO)?;
    permission(temp.as_file(), 0o600)?;
    temp.write_all(data).map_err(|_| IO)?;
    temp.as_file().sync_all().map_err(|_| IO)?;
    temp.persist(path).map_err(|_| IO)?;
    sync_dir(dir)
}

/// Retain the advisory lock until the operation returns. A concurrently
/// spawned helper can briefly hold a duplicate open file description before
/// exec. Closing only the original descriptor can leave the lock held after
/// the journal is complete. Explicit unlock also covers error returns.
#[must_use]
pub struct UpdateGuard(File);

impl Drop for UpdateGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
#[test]
fn completed_transition_releases_lock_even_with_an_inherited_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let first = lock(dir.path()).unwrap();
    let inherited = first.0.try_clone().unwrap();
    assert!(lock(dir.path()).is_err());
    drop(first);
    let second = lock(dir.path()).unwrap();
    drop(inherited);
    assert!(lock(dir.path()).is_err());
    drop(second);
    assert!(lock(dir.path()).is_ok());
}

pub fn lock(dir: &Path) -> Result<UpdateGuard> {
    let path = dir.join("lock");
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(target_os = "linux")]
    opts.mode(0o600)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32);
    let file = opts.open(&path).map_err(|_| IO)?;
    exact_mode(&path, false, 0o600)?;
    file.try_lock()
        .map_err(|_| "다른 업데이트 작업이 진행 중입니다.")?;
    Ok(UpdateGuard(file))
}

pub fn promote(stage: &Path, dest: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, stage, CWD, dest, RenameFlags::NOREPLACE).map_err(|_| IO)?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        ensure(!exists(dest)?, IO)?;
        fs::rename(stage, dest).map_err(|_| IO)?;
    }
    sync_dir(dest.parent().ok_or(IO)?)?;
    sync_dir(stage.parent().ok_or(IO)?)
}

pub fn detached(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

/// Only called for fixed absolute executable paths. Never inherit secrets, a shell, or a TTY.
pub fn run(cmd: &mut Command, timeout: Duration) -> Result<bool> {
    #[cfg(target_os = "linux")]
    cmd.env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LANG", "C")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        // Keep the Git/MSYS runtime paths available on the signing workstation.
        for key in [
            "OPENSSL_CONF",
            "OPENSSL_MODULES",
            "OPENSSL_ENGINES",
            "RANDFILE",
        ] {
            cmd.env_remove(key);
        }
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| IO)?;
    let until = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(code)) => return Ok(code.success()),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("하위 프로그램의 작업 제한 시간을 초과했습니다.");
            }
        }
    }
}
