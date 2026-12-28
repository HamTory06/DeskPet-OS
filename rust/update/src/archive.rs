//! Canonical signed ZIPs, limited to a native executable, its VERSION file
//! and plain license notices. No script or candidate process is ever launched here.
use crate::{crypto, ensure, files, Result, FORMAT, IO, MALFORMED};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const ARCHIVE: u64 = 160 * 1024 * 1024;
const MEMBER: u64 = 128 * 1024 * 1024;
const TOTAL: u64 = 192 * 1024 * 1024;
const MANIFEST: u64 = 1024 * 1024;
const MAX_FILES: usize = 4096;
const LIMIT: &str = "릴리스의 파일 수 또는 크기 제한을 초과했습니다.";
const PATH: &str = "허용되지 않는 릴리스 경로입니다.";
const ELF: &str = "momo 파일은 실행 가능한 AArch64 ELF64 형식이어야 합니다.";
const BAD_ZIP: &str = "서명된 압축 파일을 안전하게 풀 수 없습니다.";
const VERSION_ERROR: &str = "버전 번호를 확인하세요. 1.0.1 형식으로 입력하세요.";
const MISMATCH: &str = "릴리스 원문과 배포 명세가 일치하지 않습니다.";

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub sha256: String,
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Record {
    sha256: String,
    size: u64,
}
type Inventory = BTreeMap<String, Record>;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    files: Inventory,
    format: String,
    version: String,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn release_id(version: &str, inventory: &Inventory) -> Result<Release> {
    let data = serde_json::to_vec(inventory).map_err(|_| MALFORMED)?;
    Ok(Release {
        version: version.into(),
        sha256: digest(&data),
    })
}
pub fn version_number(v: &str) -> Result<[u32; 3]> {
    let mut result = [0; 3];
    let fields = v.split('.').collect::<Vec<_>>();
    ensure(matches!(fields.len(), 2 | 3), VERSION_ERROR)?;
    for (component, number) in fields.into_iter().zip(&mut result) {
        ensure(
            (1..=6).contains(&component.len())
                && component.bytes().all(|c| c.is_ascii_digit())
                && (component.len() == 1 || !component.starts_with('0')),
            VERSION_ERROR,
        )?;
        *number = component.parse().map_err(|_| VERSION_ERROR)?;
    }
    Ok(result)
}

fn safe_part(s: &str) -> bool {
    if !(1..=96).contains(&s.len())
        || s.ends_with('.')
        || !(s.as_bytes()[0].is_ascii_alphanumeric() || s.starts_with('_'))
    {
        return false;
    }
    let base = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
    {
        return false;
    }
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_.-+".contains(&b))
}

fn validate_name(name: &str) -> Result<()> {
    if matches!(name, "VERSION" | "momo") {
        return Ok(());
    }
    let path = name.strip_prefix("licenses/").ok_or(PATH)?;
    ensure(
        name.len() <= 220 && path.split('/').count() <= 11 && path.split('/').all(safe_part),
        PATH,
    )?;
    let ext = path.rsplit_once('.').ok_or(PATH)?.1.to_ascii_lowercase();
    ensure(matches!(ext.as_str(), "txt" | "md" | "json"), PATH)
}

fn mode(name: &str) -> u32 {
    if name == "momo" {
        0o755
    } else {
        0o644
    }
}

fn u16_at(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(pos..pos.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32_at(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(pos..pos.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn u64_at(data: &[u8], pos: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(pos..pos.checked_add(8)?)?.try_into().ok()?,
    ))
}

// Check the image without running it. Accept ET_EXEC or PIE with an entry point
// backed by bytes of an executable PT_LOAD segment. All offsets are bounded.
fn native_arm64(data: &[u8]) -> Option<()> {
    if data.get(..7)? != b"\x7fELF\x02\x01\x01"
        || !matches!(u16_at(data, 16)?, 2 | 3)
        || u16_at(data, 18)? != 183
        || u32_at(data, 20)? != 1
        || u16_at(data, 52)? != 64
        || u16_at(data, 54)? != 56
    {
        return None;
    }
    let entry = u64_at(data, 24)?;
    let start = usize::try_from(u64_at(data, 32)?).ok()?;
    let count = usize::from(u16_at(data, 56)?);
    if entry == 0 || start < 64 || !(1..=1024).contains(&count) {
        return None;
    }
    let headers = data.get(start..start.checked_add(count * 56)?)?;
    let mut executable = false;
    for ph in headers.as_chunks::<56>().0 {
        if u32_at(ph, 0)? != 1 {
            continue;
        }
        let offset = u64_at(ph, 8)?;
        let address = u64_at(ph, 16)?;
        let filesz = u64_at(ph, 32)?;
        let memsz = u64_at(ph, 40)?;
        if filesz > memsz || offset.checked_add(filesz)? > data.len() as u64 {
            return None;
        }
        if u32_at(ph, 4)? & 1 != 0 && (address..address.checked_add(filesz)?).contains(&entry) {
            executable = true;
        }
    }
    executable.then_some(())
}

fn validate_payload(name: &str, data: &[u8], version: &str) -> Result<Record> {
    validate_name(name)?;
    ensure(data.len() as u64 <= MEMBER, LIMIT)?;
    match name {
        "momo" => native_arm64(data).ok_or(ELF)?,
        "VERSION" => ensure(
            data == format!("{version}\n").as_bytes(),
            "VERSION과 배포 버전이 일치하지 않습니다.",
        )?,
        _ => {
            let text = std::str::from_utf8(data).map_err(|_| PATH)?;
            ensure(!text.contains('\0'), PATH)?;
        }
    }
    // A PEM private key must not be packaged, even inside a permitted notice.
    for offset in data
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'-')
        .map(|(i, _)| i)
    {
        if data[offset..].starts_with(b"-----BEGIN ") {
            let header = &data[offset..(offset + 64).min(data.len())];
            ensure(
                !header.windows(16).any(|chunk| chunk == b"PRIVATE KEY-----"),
                "개인키를 배포할 수 없습니다.",
            )?;
        }
    }
    Ok(Record {
        size: data.len() as u64,
        sha256: digest(data),
    })
}

fn shape(names: &[String]) -> Result<()> {
    ensure((3..=MAX_FILES).contains(&names.len()), LIMIT)?;
    let mut files = BTreeSet::new();
    let mut dirs = BTreeMap::new();
    for name in names {
        validate_name(name)?;
        let folded = name.to_ascii_lowercase();
        ensure(!dirs.contains_key(&folded) && files.insert(folded), PATH)?;
        for (n, _) in name.match_indices('/') {
            let dir = &name[..n];
            let key = dir.to_ascii_lowercase();
            ensure(
                !files.contains(&key) && *dirs.entry(key).or_insert(dir) == dir,
                PATH,
            )?;
        }
    }
    ensure(
        names.iter().any(|x| x == "momo") && names.iter().any(|x| x == "VERSION"),
        PATH,
    )
}

fn gather(
    root: &Path,
    relative: &str,
    installed: bool,
    names: &mut Vec<String>,
    total: &mut u64,
) -> Result<()> {
    let directory = root.join(relative);
    let info = fs::symlink_metadata(&directory).map_err(|_| IO)?;
    ensure(info.is_dir(), PATH)?;
    if installed {
        files::exact_mode(&directory, true, 0o755)?;
    }
    let initial = names.len();
    for row in fs::read_dir(&directory).map_err(|_| IO)? {
        let row = row.map_err(|_| IO)?;
        let leaf = row.file_name().into_string().map_err(|_| PATH)?;
        ensure(safe_part(&leaf), PATH)?;
        let name = if relative.is_empty() {
            leaf
        } else {
            format!("{relative}/{leaf}")
        };
        let filetype = row.file_type().map_err(|_| IO)?;
        if filetype.is_dir() {
            ensure(
                (name == "licenses" || name.starts_with("licenses/"))
                    && name.len() <= 216
                    && name.split('/').count() < 12,
                PATH,
            )?;
            gather(root, &name, installed, names, total)?;
        } else {
            ensure(filetype.is_file(), PATH)?;
            validate_name(&name)?;
            if installed {
                files::exact_mode(&row.path(), false, mode(&name))?;
            }
            let size = row.metadata().map_err(|_| IO)?.len();
            ensure(
                names.len() < MAX_FILES && size <= MEMBER && *total + size <= TOTAL,
                LIMIT,
            )?;
            *total += size;
            names.push(name);
        }
    }
    ensure(names.len() > initial, PATH)
}

fn tree(root: &Path, version: &str, mut writer: Option<&mut ZipWriter<File>>) -> Result<Inventory> {
    version_number(version)?;
    let mut names = Vec::new();
    let mut total = 0;
    gather(root, "", writer.is_none(), &mut names, &mut total)?;
    shape(&names)?;
    names.sort();
    let mut records = Inventory::new();
    let mut actual = 0u64;
    for name in names {
        let data = files::read(&root.join(&name), MEMBER)?;
        actual += data.len() as u64;
        ensure(actual <= TOTAL, LIMIT)?;
        let record = validate_payload(&name, &data, version)?;
        if let Some(w) = writer.as_mut() {
            add(w, &name, &data)?;
        }
        records.insert(name, record);
    }
    ensure(actual == total, MISMATCH)?;
    Ok(records)
}

pub fn installed(root: &Path, version: &str) -> Result<Release> {
    version_number(version)?;
    release_id(version, &tree(&root.join(version), version, None)?)
}

fn add(w: &mut ZipWriter<File>, name: &str, data: &[u8]) -> Result<()> {
    let opts = SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(
            zip::DateTime::from_date_and_time(2026, 1, 1, 0, 0, 0).map_err(|_| MALFORMED)?,
        )
        .unix_permissions(mode(name));
    w.start_file(name, opts).map_err(|_| BAD_ZIP)?;
    w.write_all(data).map_err(|_| IO)
}

pub fn build(root: &Path, version: &str, out: &Path, key: &Path) -> Result<Value> {
    version_number(version)?;
    ensure(fs::symlink_metadata(root).map_err(|_| IO)?.is_dir(), PATH)?;
    let root = fs::canonicalize(root).map_err(|_| IO)?;
    let absolute = std::path::absolute(out).map_err(|_| IO)?;
    // Compare fully resolved paths but do not pass Windows' verbatim path prefix
    // to Git for Windows OpenSSL, which accepts regular drive paths.
    let parent = absolute.parent().ok_or(PATH)?.to_owned();
    let parent_real = fs::canonicalize(&parent).map_err(|_| IO)?;
    let out = parent.join(absolute.file_name().ok_or(PATH)?);
    let sign = files::detached(&out);
    let key_real = fs::canonicalize(key).map_err(|_| IO)?;
    ensure(
        !parent_real.starts_with(&root) && !key_real.starts_with(&root),
        PATH,
    )?;
    ensure(
        !files::exists(&out)? && !files::exists(&sign)?,
        "기존 배포 파일은 덮어쓰지 않습니다.",
    )?;
    let temp = files::scratch(&parent)?;
    let archive = temp.path().join("release.zip");
    let mut writer = ZipWriter::new(files::new_file(&archive, 0o600)?);
    let records = tree(&root, version, Some(&mut writer))?;
    let n = records.len();
    let manifest = Manifest {
        files: records,
        format: FORMAT.into(),
        version: version.into(),
    };
    let description = serde_json::to_vec(&manifest).map_err(|_| MALFORMED)?;
    ensure(description.len() as u64 <= MANIFEST, LIMIT)?;
    add(&mut writer, "manifest.json", &description)?;
    let file = writer.finish().map_err(|_| BAD_ZIP)?;
    file.sync_all().map_err(|_| IO)?;
    ensure(file.metadata().map_err(|_| IO)?.len() <= ARCHIVE, LIMIT)?;
    drop(file);
    let signature = crypto::sign(&archive, key, temp.path())?;
    files::snapshot(&archive, &out, ARCHIVE, 0o644)?;
    files::write_new(&sign, &signature, 0o644)?;
    files::sync_dir(&parent)?;
    Ok(json!({"version":version,"files":n,"signed":true}))
}

// Bound the central directory before constructing the ZIP reader. The publisher
// deliberately emits a single ordinary ZIP without comments, ZIP64 or split parts.
fn directory(file: &mut File) -> Result<usize> {
    let len = file.metadata().map_err(|_| IO)?.len();
    ensure((22..=ARCHIVE).contains(&len), BAD_ZIP)?;
    file.seek(SeekFrom::End(-22)).map_err(|_| BAD_ZIP)?;
    let mut end = [0u8; 22];
    file.read_exact(&mut end).map_err(|_| BAD_ZIP)?;
    let count = usize::from(u16_at(&end, 10).ok_or(BAD_ZIP)?);
    let length = u64::from(u32_at(&end, 12).ok_or(BAD_ZIP)?);
    let offset = u64::from(u32_at(&end, 16).ok_or(BAD_ZIP)?);
    ensure(
        &end[..8] == b"PK\x05\x06\0\0\0\0"
            && end[20..] == [0, 0]
            && end[8..10] == end[10..12]
            && (4..=MAX_FILES + 1).contains(&count)
            && length <= 2 * 1024 * 1024
            && offset + length == len - 22,
        BAD_ZIP,
    )?;
    file.seek(SeekFrom::Start(0)).map_err(|_| IO)?;
    Ok(count)
}

fn read_member(archive: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let file = archive.by_name(name).map_err(|_| BAD_ZIP)?;
    let size = file.size();
    ensure(size <= limit, LIMIT)?;
    files::bounded(file, size).map_err(|_| BAD_ZIP)
}

fn unpack(snapshot: &Path, stage: &Path) -> Result<Release> {
    let mut f = File::open(snapshot).map_err(|_| IO)?;
    let count = directory(&mut f)?;
    let mut archive = ZipArchive::new(f).map_err(|_| BAD_ZIP)?;
    ensure(
        archive.len() == count
            && archive.offset() == 0
            && !archive.has_overlapping_entries().map_err(|_| BAD_ZIP)?,
        BAD_ZIP,
    )?;
    let mut names = Vec::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let item = archive.by_index(index).map_err(|_| BAD_ZIP)?;
        let name = std::str::from_utf8(item.name_raw()).map_err(|_| PATH)?;
        ensure(
            !item.is_dir()
                && !item.is_symlink()
                && !item.encrypted()
                && matches!(
                    item.compression(),
                    CompressionMethod::Stored | CompressionMethod::Deflated
                )
                && item
                    .unix_mode()
                    .is_some_and(|x| (x & 0o177777) == (0o100000 | mode(name))),
            BAD_ZIP,
        )?;
        if name == "manifest.json" {
            ensure(item.size() <= MANIFEST, LIMIT)?;
        } else {
            validate_name(name)?;
            ensure(item.size() <= MEMBER && total + item.size() <= TOTAL, LIMIT)?;
            total += item.size();
            names.push(name.to_owned());
        }
    }
    ensure(names.len() + 1 == count, BAD_ZIP)?;
    shape(&names)?;
    files::enough(stage.parent().ok_or(IO)?, total)?;
    let raw = read_member(&mut archive, "manifest.json", MANIFEST)?;
    let m: Manifest = serde_json::from_slice(&raw).map_err(|_| MALFORMED)?;
    // Canonical bytes prevent even duplicate JSON map entries from being discarded.
    ensure(
        m.format == FORMAT
            && serde_json::to_vec(&m).map_err(|_| MALFORMED)? == raw
            && m.files.len() == names.len()
            && names.iter().all(|name| m.files.contains_key(name)),
        MALFORMED,
    )?;
    version_number(&m.version)?;
    files::mkdir(stage, 0o755)?;
    let mut dirs = BTreeSet::new();
    for (name, want) in &m.files {
        let data = read_member(&mut archive, name, MEMBER)?;
        ensure(
            *want == validate_payload(name, &data, &m.version)?,
            MISMATCH,
        )?;
        // All parent directories originate here, inside the private staging area.
        for (offset, _) in name.match_indices('/') {
            let dir = stage.join(&name[..offset]);
            if dirs.insert(dir.clone()) {
                files::mkdir(&dir, 0o755)?;
            }
        }
        files::write_new(&stage.join(name), &data, mode(name))?;
    }
    for dir in dirs.iter().rev() {
        files::sync_dir(dir)?;
    }
    files::sync_dir(stage)?;
    release_id(&m.version, &m.files)
}

pub struct Candidate {
    pub release: Release,
    pub stage: PathBuf,
    _scratch: TempDir,
}

pub fn verify(
    bundle: &Path,
    signature: Option<&Path>,
    key: &Path,
    parent: &Path,
) -> Result<Candidate> {
    ensure(
        files::exists(key)?,
        "업데이트 공개키가 등록되지 않았습니다.",
    )?;
    files::trusted(key, false)?;
    let scratch = files::scratch(parent)?;
    let snapshot = scratch.path().join("release.zip");
    let stage = scratch.path().join("release");
    files::snapshot(bundle, &snapshot, ARCHIVE, 0o600)?;
    let default_signature = files::detached(bundle);
    crypto::verify(
        &snapshot,
        signature.unwrap_or(&default_signature),
        key,
        scratch.path(),
    )?;
    // No ZIP metadata, candidate code, or version is touched until this check passes.
    let release = unpack(&snapshot, &stage)?;
    Ok(Candidate {
        release,
        stage,
        _scratch: scratch,
    })
}
