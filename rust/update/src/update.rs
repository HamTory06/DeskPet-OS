//! A/B release switch. The last verified working release remains authoritative
//! until the new service, exact build and graphical panel have reported health.
use crate::{
    archive::{self, version_number, Release},
    ensure, files,
    service::{Host, Service},
    Result, FORMAT, IO, MALFORMED, PUBLIC,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

const LINK: &str = "현재 릴리스 링크와 전환 기록을 확인하세요.";
const STATE: &str = "업데이트 전환 기록이 일치하지 않습니다.";
const PENDING: &str = "전환을 완료하지 못했습니다. 먼저 부팅 복구가 필요합니다.";
const RESTRICTED: &str = "장치 작업은 Linux에서 로컬 관리자로만 실행할 수 있습니다.";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    format: String,
    active: Release,
    highest: String,
    previous: Option<Release>,
    pending: Option<Release>,
}
impl Journal {
    fn check(&self) -> Result<()> {
        ensure(self.format == FORMAT, STATE)?;
        let active = version_number(&self.active.version)?;
        let highest = version_number(&self.highest)?;
        ensure(active <= highest, STATE)?;
        for entry in [
            Some(&self.active),
            self.previous.as_ref(),
            self.pending.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            ensure(
                entry.sha256.len() == 64
                    && entry
                        .sha256
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
                STATE,
            )?;
        }
        if let Some(previous) = &self.previous {
            ensure(version_number(&previous.version)? < active, STATE)?;
        }
        if let Some(next) = &self.pending {
            ensure(
                self.previous.as_ref() == Some(next) || version_number(&next.version)? > highest,
                STATE,
            )?;
        }
        Ok(())
    }
}

pub struct Updater<S> {
    base: PathBuf,
    public: PathBuf,
    service: S,
}

impl Updater<Host> {
    pub fn device() -> Result<Self> {
        #[cfg(target_os = "linux")]
        ensure(rustix::process::geteuid().is_root(), RESTRICTED)?;
        #[cfg(not(target_os = "linux"))]
        ensure(false, RESTRICTED)?;
        Ok(Self {
            base: "/opt/deskpet".into(),
            public: PUBLIC.into(),
            service: Host,
        })
    }
}

impl<S: Service> Updater<S> {
    fn releases(&self) -> PathBuf {
        self.base.join("releases")
    }
    fn current(&self) -> PathBuf {
        self.base.join("current")
    }
    fn meta(&self) -> PathBuf {
        self.base.join(".ota")
    }
    fn state_file(&self) -> PathBuf {
        self.meta().join("state.json")
    }

    fn lock(&self) -> Result<files::UpdateGuard> {
        files::trusted(&self.base, true)?;
        files::trusted(&self.releases(), true)?;
        let meta = self.meta();
        if !files::exists(&meta)? {
            files::mkdir(&meta, 0o700)?;
            files::sync_dir(&self.base)?;
        }
        files::exact_mode(&meta, true, 0o700)?;
        files::same_disk(&self.base, &self.releases())?;
        files::same_disk(&self.base, &meta)?;
        files::lock(&meta)
    }

    fn link(&self) -> Result<String> {
        let path = self.current();
        #[cfg(target_os = "linux")]
        let target = {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(&path).map_err(|_| LINK)?;
            ensure(
                metadata.is_symlink() && metadata.uid() == rustix::process::geteuid().as_raw(),
                LINK,
            )?;
            fs::read_link(path).map_err(|_| LINK)?
        };
        #[cfg(not(target_os = "linux"))]
        let target = PathBuf::from(String::from_utf8(files::read(&path, 96)?).map_err(|_| LINK)?);
        let v = target.file_name().and_then(|x| x.to_str()).ok_or(LINK)?;
        version_number(v)?;
        ensure(
            target.as_os_str() == Path::new(&format!("releases/{v}")).as_os_str(),
            LINK,
        )?;
        Ok(v.to_string())
    }

    fn switch(&self, version: &str) -> Result<()> {
        version_number(version)?;
        let pointer = self.current();
        if files::exists(&pointer)? {
            self.link()?;
        }
        let target = format!("releases/{version}");
        #[cfg(target_os = "linux")]
        {
            let temp = files::scratch(&self.meta())?;
            let prepared = temp.path().join("current");
            std::os::unix::fs::symlink(target, &prepared).map_err(|_| IO)?;
            fs::rename(prepared, pointer).map_err(|_| IO)?;
            files::sync_dir(&self.base)?;
            files::sync_dir(temp.path())?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            // Test-only pointer emulation. device() rejects non-Linux hosts.
            files::atomic(&pointer, target.as_bytes())?;
        }
        ensure(self.link()? == version, LINK)
    }

    fn check_installed(&self, target: &Release) -> Result<()> {
        ensure(
            archive::installed(&self.releases(), &target.version)? == *target,
            "설치된 릴리스가 신뢰된 기록과 일치하지 않습니다.",
        )
    }

    fn state(&self) -> Result<Journal> {
        let path = self.state_file();
        if !files::exists(&path)? {
            let version = self.link()?;
            let active = archive::installed(&self.releases(), &version)?;
            return Ok(Journal {
                format: FORMAT.into(),
                active,
                highest: version,
                previous: None,
                pending: None,
            });
        }
        files::exact_mode(&path, false, 0o600)?;
        let bytes = files::read(&path, 4096)?;
        let journal: Journal = serde_json::from_slice(&bytes).map_err(|_| STATE)?;
        ensure(
            serde_json::to_vec(&journal).map_err(|_| STATE)? == bytes,
            STATE,
        )?;
        journal.check()?;
        if journal.pending.is_none() || files::exists(&self.current())? {
            let link = self.link()?;
            ensure(
                journal.active.version == link
                    || journal.pending.as_ref().is_some_and(|p| p.version == link),
                LINK,
            )?;
        }
        Ok(journal)
    }

    fn store(&self, j: &Journal) -> Result<()> {
        j.check()?;
        files::atomic(
            &self.state_file(),
            &serde_json::to_vec(j).map_err(|_| MALFORMED)?,
        )
    }

    pub fn status(&self) -> Result<Value> {
        let _guard = self.lock()?;
        let j = self.state()?;
        self.check_installed(&j.active)?;
        Ok(
            json!({"active":j.active.version,"highest":j.highest,"link":self.link()?,
            "previous":j.previous.map(|r|r.version),"pending":j.pending.map(|r|r.version),
            "key_present":fs::symlink_metadata(&self.public).is_ok_and(|x|x.is_file())}),
        )
    }

    fn restore(&mut self, j: &Journal, restart: bool) -> Result<()> {
        self.check_installed(&j.active)?;
        self.switch(&j.active.version)?;
        if restart {
            ensure(
                self.service.restart(&j.active.version, true),
                "이전 정상 버전 재확인에 실패했습니다. 부팅 복구 기록을 유지합니다.",
            )?;
        }
        self.store(&Journal {
            pending: None,
            ..j.clone()
        })
    }

    /// Boot hook. Never call systemctl here: this unit precedes deskpet.service.
    /// A missing key does not prevent recovery to an already trusted local release.
    pub fn recover(&mut self) -> Result<Value> {
        if !files::exists(&self.meta())? {
            return Ok(json!({"recovered":false}));
        }
        let _guard = self.lock()?;
        if !files::exists(&self.state_file())? {
            return Ok(json!({"recovered":false}));
        }
        let j = self.state()?;
        if j.pending.is_none() {
            self.check_installed(&j.active)?;
            return Ok(json!({"recovered":false}));
        }
        self.restore(&j, false)?;
        Ok(json!({"recovered":true,"active":j.active.version}))
    }

    pub fn apply(&mut self, bundle: &Path, signature: Option<&Path>) -> Result<Value> {
        self.apply_locked(bundle, signature, None)
    }

    /// The administrator's service template carries the digest in its instance
    /// name, never via a shared mutable token file. The hash is the inventory
    /// digest from verify(), including the exact bytes of VERSION and momo.
    pub fn apply_expected(&mut self, bundle: &Path, expected: &str) -> Result<Value> {
        ensure(
            expected.len() == 64
                && expected
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f')),
            MALFORMED,
        )?;
        self.apply_locked(bundle, None, Some(expected))
    }

    fn apply_locked(
        &mut self,
        bundle: &Path,
        signature: Option<&Path>,
        expected: Option<&str>,
    ) -> Result<Value> {
        let _guard = self.lock()?;
        let j = self.state()?;
        ensure(j.pending.is_none(), PENDING)?;
        self.check_installed(&j.active)?;
        files::trusted(self.public.parent().ok_or(IO)?, true)?;
        if expected.is_some() {
            let absolute = std::path::absolute(bundle).map_err(|_| IO)?;
            files::trusted(absolute.parent().ok_or(IO)?, true)?;
            files::trusted(bundle, false)?;
            files::trusted(&files::detached(bundle), false)?;
        }
        let candidate = archive::verify(bundle, signature, &self.public, &self.meta())?;
        // No second read by path: activation receives the same private staged
        // directory whose contents were verified while holding this lock.
        if let Some(approved) = expected {
            ensure(
                candidate.release.sha256 == approved,
                "승인한 업데이트 내용이 변경됐습니다. 다시 확인하세요.",
            )?;
        }
        ensure(
            version_number(&candidate.release.version)? > version_number(&j.highest)?,
            "이미 적용했거나 더 오래된 버전입니다.",
        )?;
        self.activate(j, &candidate.release, Some(&candidate.stage))
    }

    pub fn rollback(&mut self) -> Result<Value> {
        self.rollback_locked(None)
    }

    pub fn rollback_expected(&mut self, expected: &str) -> Result<Value> {
        version_number(expected)?;
        self.rollback_locked(Some(expected))
    }

    fn rollback_locked(&mut self, expected: Option<&str>) -> Result<Value> {
        let _guard = self.lock()?;
        let j = self.state()?;
        ensure(j.pending.is_none(), PENDING)?;
        let target = j
            .previous
            .clone()
            .ok_or("복귀할 직전 정상 버전이 없습니다.")?;
        if let Some(approved) = expected {
            ensure(
                target.version == approved,
                "승인한 복귀 대상이 변경됐습니다. 다시 확인하세요.",
            )?;
        }
        // activate verifies the journal's expected digest of this exact version
        // before storing pending, switching the symlink or requesting restart.
        // A damaged active copy must not prevent returning to an intact previous
        // release. A failed rollback will never execute an unchecked copy.
        self.activate(j, &target, None)
    }

    fn activate(
        &mut self,
        mut j: Journal,
        target: &Release,
        stage: Option<&Path>,
    ) -> Result<Value> {
        let dest = self.releases().join(&target.version);
        let installing = stage.is_some();
        let move_from = if files::exists(&dest)? {
            // Reuse only an exact copy left by an interrupted, verified installation.
            self.check_installed(target)?;
            None
        } else {
            Some(stage.ok_or("복귀할 이전 버전이 없습니다.")?)
        };
        j.pending = Some(target.clone());
        self.store(&j)?;
        let mut switch_attempted = false;
        let result = (|| -> Result<()> {
            if let Some(stage) = move_from {
                files::promote(stage, &dest)?;
            }
            self.check_installed(target)?;
            switch_attempted = true;
            self.switch(&target.version)?;
            ensure(
                self.service.restart(&target.version, false),
                "업데이트한 화면과 서비스를 확인하지 못했습니다.",
            )?;
            let next = Journal {
                format: FORMAT.into(),
                active: target.clone(),
                pending: None,
                previous: installing.then_some(j.active.clone()),
                highest: if installing {
                    target.version.clone()
                } else {
                    j.highest.clone()
                },
            };
            self.store(&next)
        })();
        if result.is_err() {
            if self.restore(&j, switch_attempted).is_err() {
                return Err(
                    "전환과 자동 복귀를 모두 확인할 수 없습니다. 부팅 복구 기록을 확인하세요.",
                );
            }
            return Err("전환에 실패해 직전 정상 버전으로 복귀했습니다.");
        }
        Ok(json!({"active":target.version,"health":true,"rollback":!installing}))
    }
}

#[cfg(test)]
mod tests;
