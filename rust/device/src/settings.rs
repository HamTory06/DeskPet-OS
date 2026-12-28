//! Local settings, private credentials and a separate non-secret backup.
//! Files remain compatible with DeskPet OS 1.0 on each platform.
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
const WRITE_ERROR: &str = "기기 설정을 저장하지 못했어요. 저장 공간과 권한을 확인해 주세요.";
const INVALID: &str = "설정 값의 범위와 형식을 확인해 주세요.";
const BACKUP: [&str; 7] = [
    "volume",
    "brightness",
    "rotation",
    "alerts",
    "audio",
    "reduceMotion",
    "reduceTransparency",
];
const CREDENTIALS: [&str; 3] = ["openai", "tavily", "exa"];
const LIMIT: u64 = 65536;

pub fn defaults() -> Value {
    json!({"mic":false,"camera":false,"audio":true,"alerts":true,"volume":28,
           "provider":"auto","servers":[],"rotation":90,"brightness":80,"share":false,
           "language":"ko","reduceMotion":false,"reduceTransparency":false})
}

pub fn nonce() -> Result<String> {
    let mut bytes = [0u8; 20];
    getrandom::fill(&mut bytes).map_err(|_| "안전한 확인 번호를 만들 수 없어요.")?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

pub fn private_dir(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Err("데이터 디렉터리를 확인해 주세요.".into());
    }
    fs::create_dir_all(path).map_err(|_| WRITE_ERROR)?;
    let m = fs::symlink_metadata(path).map_err(|_| WRITE_ERROR)?;
    if !m.is_dir() || path.parent().is_none() {
        return Err(WRITE_ERROR.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if m.uid() != unsafe { libc::geteuid() } {
            return Err(WRITE_ERROR.into());
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|_| WRITE_ERROR)?;
    }
    Ok(())
}

fn restricted_file(path: &Path, new: bool) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).create_new(new);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    opts.open(path)
}

/// A second instance cannot use the same notebook and budget at the same time.
pub fn profile_lock(home: &Path) -> Result<File> {
    private_dir(home)?;
    let path = home.join("process.lock");
    if path.is_symlink() {
        return Err(WRITE_ERROR.into());
    }
    let f = restricted_file(&path, false).map_err(|_| WRITE_ERROR)?;
    if !f.metadata().map_err(|_| WRITE_ERROR)?.is_file() {
        return Err(WRITE_ERROR.into());
    }
    f.try_lock()
        .map_err(|_| "같은 수첩으로 실행 중인 모모가 있어요.")?;
    Ok(f)
}

fn read_private(path: &Path) -> Result<Vec<u8>> {
    let original = fs::symlink_metadata(path).map_err(|_| INVALID)?;
    if !original.is_file() || original.len() > LIMIT {
        return Err(INVALID.into());
    }
    let mut opt = OpenOptions::new();
    opt.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opt.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let file = opt.open(path).map_err(|_| INVALID)?;
    let metadata = file.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() {
        return Err(INVALID.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 != 0 {
            return Err(INVALID.into());
        }
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    Ok(bytes)
}

fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 > LIMIT || path.is_symlink() {
        return Err(WRITE_ERROR.into());
    }
    let base = path.parent().ok_or(WRITE_ERROR)?;
    let part = base.join(format!(".save-{}", nonce()?));
    let mut f = restricted_file(&part, true).map_err(|_| WRITE_ERROR)?;
    let result = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&part, path)?;
        #[cfg(unix)]
        File::open(base)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
        return Err(WRITE_ERROR.into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn protect(bytes: &[u8], _: bool) -> Result<Vec<u8>> {
    Ok(bytes.to_vec())
}

#[cfg(windows)]
fn protect(bytes: &[u8], decrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let source = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut result = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI allocates this output with LocalAlloc. No machine-wide flag or UI.
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &source,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        } else {
            CryptProtectData(
                &source,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        };
        if ok == 0 || result.pbData.is_null() {
            return Err("Windows 사용자 인증정보 저장소를 확인해 주세요.".into());
        }
        let data = std::slice::from_raw_parts_mut(result.pbData, result.cbData as usize);
        let out = data.to_vec();
        for i in data {
            std::ptr::write_volatile(i, 0)
        }
        LocalFree(result.pbData.cast());
        Ok(out)
    }
}

pub fn validate_key(name: &str, val: &str) -> Result<()> {
    if !CREDENTIALS.contains(&name)
        || (!val.is_empty()
            && (!(12..=512).contains(&val.len())
                || !val.bytes().all(|c| c.is_ascii_graphic())
                || (name == "openai") != val.starts_with("sk-")
                || (name == "exa" && val.starts_with("tvly-"))))
    {
        return Err("키 형식과 선택한 제공처를 확인해 주세요.".into());
    }
    Ok(())
}

pub type ServerCheck = fn(&Value) -> Result<()>;
pub struct Settings {
    home: PathBuf,
    config: Value,
    private: Value,
    pub setup: bool,
    pub warning: String,
    damaged: bool,
    servers: ServerCheck,
}

impl Settings {
    pub fn open(home: &Path, servers: ServerCheck) -> Result<Self> {
        private_dir(home)?;
        let mut s = Self {
            home: home.to_owned(),
            config: defaults(),
            private: json!({}),
            setup: false,
            warning: String::new(),
            damaged: false,
            servers,
        };
        let path = home.join("settings.json");
        if path.exists() || path.is_symlink() {
            let res = (|| -> Result<(Value, bool)> {
                let data: Value =
                    serde_json::from_slice(&read_private(&path)?).map_err(|_| INVALID)?;
                Ok((
                    s.merge(&data["config"], true)?,
                    data["setup"].as_bool().ok_or(INVALID)?,
                ))
            })();
            match res {
                Ok((v, b)) => {
                    s.config = v;
                    s.setup = b;
                }
                Err(_) => {
                    s.warning =
                        "설정을 읽지 못해 안전한 기본값으로 시작했어요. 백업을 확인하세요.".into()
                }
            }
        }
        let path = home.join("device.keys");
        if path.exists() || path.is_symlink() {
            let res = (|| -> Result<Value> {
                let p: Value = serde_json::from_slice(&protect(&read_private(&path)?, true)?)
                    .map_err(|_| INVALID)?;
                for (k, v) in p.as_object().ok_or(INVALID)? {
                    let t = v.as_str().ok_or(INVALID)?;
                    if t.is_empty() {
                        return Err(INVALID.into());
                    }
                    validate_key(k, t)?;
                }
                Ok(p)
            })();
            match res {
                Ok(v) => s.private = v,
                Err(_) => {
                    s.damaged = true;
                    s.warning
                        .push_str(" 키 저장소를 읽지 못해 외부 연결을 중지했어요.");
                }
            }
        }
        Ok(s)
    }
    pub fn readback(&self, key: &str, expected: &Value) -> bool {
        read_private(&self.home.join("settings.json"))
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .is_some_and(|saved| saved["config"].get(key) == Some(expected))
    }
    pub fn public(&self) -> Value {
        let mut result = self.config.clone();
        for k in CREDENTIALS {
            result[k] = json!(self.private[k].is_string())
        }
        result
    }
    pub fn credentials(&self) -> Value {
        self.private.clone()
    }
    pub fn set_key(&mut self, name: &str, value: &str) -> Result<()> {
        if self.damaged {
            return Err("손상된 키 저장소를 먼저 별도로 보관해 주세요.".into());
        }
        validate_key(name, value)?;
        let mut all = self.private.clone();
        let map = all.as_object_mut().ok_or(INVALID)?;
        map.remove(name);
        if !value.is_empty() {
            if map.values().any(|v| v == value) {
                return Err("제공처별로 서로 다른 키를 입력해 주세요.".into());
            }
            map.insert(name.to_owned(), json!(value));
        }
        atomic(
            &self.home.join("device.keys"),
            &protect(all.to_string().as_bytes(), false)?,
        )?;
        self.private = all;
        Ok(())
    }

    pub fn merge(&self, opts: &Value, internal: bool) -> Result<Value> {
        let mut out = self.config.clone();
        let obj = opts.as_object().ok_or(INVALID)?;
        for (key, value) in obj {
            let valid = match key.as_str() {
                "audio" | "alerts" | "mic" | "camera" | "share" | "reduceMotion"
                | "reduceTransparency" => value.is_boolean(),
                "volume" => value.as_u64().is_some_and(|v| v <= 100),
                "brightness" => value.as_u64().is_some_and(|v| (10..=100).contains(&v)),
                "rotation" => matches!(value.as_u64(), Some(90 | 270)),
                "provider" => value.is_string(),
                "language" => matches!(value.as_str(), Some("ko" | "en" | "ja" | "zh-CN")),
                "servers" => internal && value.as_array().is_some_and(|v| v.len() <= 5),
                _ => false,
            };
            if !valid {
                return Err(INVALID.into());
            }
            out[key] = value.clone();
        }
        if obj.contains_key("servers") {
            (self.servers)(&out["servers"])?
        }
        let provider = out["provider"].as_str().ok_or(INVALID)?;
        if !matches!(provider, "auto" | "tavily" | "exa" | "firecrawl")
            && !out["servers"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .any(|v| v["name"] == provider)
        {
            return Err("검색을 허용할 서버를 선택해 주세요.".into());
        }
        Ok(out)
    }
    pub fn change(&mut self, opts: &Value, setup: bool, internal: bool) -> Result<()> {
        let out = self.merge(opts, internal)?;
        let initial = setup || self.setup;
        let fields = json!({"setup":initial,"config":out});
        atomic(
            &self.home.join("settings.json"),
            fields.to_string().as_bytes(),
        )?;
        self.config = out;
        self.setup = initial;
        Ok(())
    }
    pub fn backup(&self) -> Result<Value> {
        let fields: Map<_, _> = BACKUP
            .iter()
            .map(|k| (String::from(*k), self.config[*k].clone()))
            .collect();
        let data = json!({"format":"deskpet-prefs-1","config":fields});
        atomic(
            &self.home.join("preferences.backup"),
            data.to_string().as_bytes(),
        )?;
        Ok(data)
    }
    pub fn load_backup(&self, backup: &Value) -> Result<Value> {
        let data: Value = if backup.is_null() {
            serde_json::from_slice(&read_private(&self.home.join("preferences.backup"))?)
                .map_err(|_| "저장한 설정 백업을 읽을 수 없어요.")?
        } else {
            backup.clone()
        };
        let m = data["config"].as_object().ok_or(INVALID)?;
        if data["format"] != "deskpet-prefs-1"
            || !matches!(m.len(), 5 | 7)
            || !BACKUP[..m.len()].iter().all(|k| m.contains_key(*k))
        {
            return Err(INVALID.into());
        }
        self.merge(&data["config"], false)?;
        let mut out = data["config"].clone();
        for k in ["mic", "camera", "share"] {
            out[k] = json!(false)
        }
        Ok(out)
    }
}

/// Additional connections share the same per-user protection as the 1.0 key file.
pub fn load_connections(home: &Path) -> Result<Option<Value>> {
    let path = home.join("connections.bin");
    if !path.exists() && !path.is_symlink() {
        return Ok(None);
    }
    let bytes = read_private(&path)?;
    serde_json::from_slice(&protect(&bytes, true)?)
        .map(Some)
        .map_err(|_| INVALID.into())
}

pub fn save_connections(home: &Path, profiles: &Value) -> Result<()> {
    atomic(
        &home.join("connections.bin"),
        &protect(profiles.to_string().as_bytes(), false)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn checker(v: &Value) -> Result<()> {
        if v.as_array().is_some_and(|a| a.is_empty()) {
            Ok(())
        } else {
            Err("불가".into())
        }
    }
    #[test]
    fn private_settings_and_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Settings::open(tmp.path(), checker).unwrap();
        assert_eq!(s.public()["mic"], false);
        let key = format!("sk-{}", nonce().unwrap());
        s.set_key("openai", &key).unwrap();
        s.change(
            &json!({"mic":true,"camera":true,"share":true,"volume":34,"reduceMotion":true}),
            true,
            false,
        )
        .unwrap();
        assert!(s.set_key("exa", &key).is_err());
        let public = s.public().to_string();
        assert!(!public.contains(&key));
        let b = s.backup().unwrap();
        assert!(!b.to_string().contains(&key));
        #[cfg(windows)]
        assert!(!fs::read(tmp.path().join("device.keys"))
            .unwrap()
            .windows(key.len())
            .any(|b| b == key.as_bytes()));
        drop(s);
        let reopened = Settings::open(tmp.path(), checker).unwrap();
        assert!(reopened.setup);
        assert_eq!(reopened.credentials()["openai"], key);
        let restore = reopened.load_backup(&Value::Null).unwrap();
        for name in ["camera", "mic", "share"] {
            assert_eq!(restore[name], false);
        }
        assert_eq!(restore["reduceMotion"], true);
        let mut poisoned = b;
        poisoned["config"]["share"] = json!(true);
        assert!(reopened.load_backup(&poisoned).is_err());
    }
    #[test]
    fn invalid_configs_and_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = profile_lock(tmp.path()).unwrap();
        assert!(profile_lock(tmp.path()).is_err());
        drop(lock);
        drop(profile_lock(tmp.path()).unwrap());
        let mut s = Settings::open(tmp.path(), checker).unwrap();
        for bad in [
            json!({"volume":true}),
            json!({"volume":101}),
            json!({"rotation":180}),
            json!({"brightness":0}),
            json!({"color":1}),
            json!({"reduceMotion":"yes"}),
            json!({"provider":"x"}),
            json!({"servers":[]}),
        ] {
            assert!(s.change(&bad, false, false).is_err());
        }
        fs::write(tmp.path().join("device.keys"), b"test-invalid-data").unwrap();
        let mut s = Settings::open(tmp.path(), checker).unwrap();
        assert!(!s.warning.is_empty());
        assert!(s.set_key("openai", "").is_err());
        assert_eq!(
            fs::read(tmp.path().join("device.keys")).unwrap(),
            b"test-invalid-data"
        );
    }
}
