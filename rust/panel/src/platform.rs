//! Explicit desktop actions only. The Pi never uses the clipboard or a desktop dialog.
use serde_json::Value;

#[cfg(all(windows, not(test)))]
pub fn clipboard_read() -> Option<String> {
    clipboard_win::get_clipboard_string().ok()
}
#[cfg(all(windows, not(test)))]
pub fn clipboard_write(value: &str) -> bool {
    clipboard_win::set_clipboard_string(value).is_ok()
}
#[cfg(any(not(windows), test))]
pub fn clipboard_read() -> Option<String> {
    None
}
#[cfg(any(not(windows), test))]
pub fn clipboard_write(_value: &str) -> bool {
    false
}

#[cfg(all(windows, not(test)))]
fn select_path(save: bool) -> Result<Option<std::path::PathBuf>, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut name = vec![0u16; 32768];
    if save {
        let default: Vec<u16> = "DeskPet-settings.json".encode_utf16().collect();
        name[..default.len()].copy_from_slice(&default);
    }
    let filter = "JSON (*.json)\0*.json\0\0"
        .encode_utf16()
        .collect::<Vec<_>>();
    let suffix = "json\0".encode_utf16().collect::<Vec<_>>();
    let mut config = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrDefExt: suffix.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        nFilterIndex: 1,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_HIDEREADONLY
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: dialog buffers live throughout this synchronous Win32 call.
    let selected = unsafe {
        if save {
            GetSaveFileNameW(&mut config)
        } else {
            GetOpenFileNameW(&mut config)
        }
    };
    if selected == 0 {
        // SAFETY: reads the calling thread's error after the common dialog.
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err("파일 선택 창을 열 수 없어요.".into())
        };
    }
    let n = name
        .iter()
        .position(|&unit| unit == 0)
        .ok_or("파일 이름이 너무 길어요.")?;
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&name[..n]));
    if !path
        .extension()
        .is_some_and(|part| part.eq_ignore_ascii_case("json"))
        || path.is_symlink()
    {
        return Err("일반 JSON 파일을 선택하세요.".into());
    }
    Ok(Some(path))
}
#[cfg(any(not(windows), test))]
fn select_path(_save: bool) -> Result<Option<std::path::PathBuf>, String> {
    Ok(None)
}

pub fn valid_preferences(v: &Value) -> bool {
    let Some(config) = v["config"].as_object() else {
        return false;
    };
    let permitted = [
        "volume",
        "brightness",
        "rotation",
        "alerts",
        "audio",
        "reduceMotion",
        "reduceTransparency",
        "language",
    ];
    v.as_object().is_some_and(|o| o.len() == 2)
        && v["format"] == "deskpet-prefs-1"
        && permitted[..5].iter().all(|k| config.contains_key(*k))
        && config.iter().all(|(k, v)| {
            permitted.contains(&k.as_str())
                && match k.as_str() {
                    "volume" | "brightness" | "rotation" => v.is_i64(),
                    "language" => v
                        .as_str()
                        .is_some_and(|s| matches!(s, "ko" | "en" | "ja" | "zh-CN")),
                    _ => v.is_boolean(),
                }
        })
}
pub fn save_backup(data: &Value) -> Result<bool, String> {
    if !valid_preferences(data) {
        return Err("화면과 소리 설정만 백업할 수 있어요.".into());
    }
    let Some(path) = select_path(true)? else {
        return Ok(false);
    };
    use std::io::Write;
    let temp = path.with_file_name(format!(".deskpet-{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(data).map_err(|_| "설정 정보를 인코딩할 수 없어요.")?;
    let mut file = std::fs::File::create_new(&temp).map_err(|_| "저장할 폴더를 확인해 주세요.")?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if result.is_err() || std::fs::rename(&temp, &path).is_err() {
        let _ = std::fs::remove_file(temp);
        return Err("설정 파일을 저장할 수 없어요.".into());
    }
    Ok(true)
}
pub fn load_backup() -> Result<Option<Value>, String> {
    use std::io::Read;
    let Some(path) = select_path(false)? else {
        return Ok(None);
    };
    if !path.is_file() {
        return Err("일반 JSON 파일을 선택하세요.".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(64001).read_to_end(&mut data))
        .map_err(|_| "파일을 읽을 수 없어요.")?;
    if data.len() > 64000 {
        return Err("설정 파일이 너무 커요.".into());
    }
    let value = serde_json::from_slice(&data).map_err(|_| "설정 파일 형식을 확인해 주세요.")?;
    if !valid_preferences(&value) {
        return Err("설정 백업 형식을 확인해 주세요.".into());
    }
    Ok(Some(value))
}
