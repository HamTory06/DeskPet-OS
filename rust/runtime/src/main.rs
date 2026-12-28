#![cfg_attr(windows, windows_subsystem = "windows")]
use deskpet_device::settings::profile_lock;
use momo::{app::Assistant, channel::Target, panel::Bridge, Result, VERSION};
#[cfg(target_os = "linux")]
use std::sync::Arc;
use std::{
    env,
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
fn role(account: &str) -> Result<()> {
    let uid = unsafe { libc::geteuid() };
    if uid == 0 || Some(uid) != deskpet_device::control::uid(account) {
        return Err("전용 시스템 계정이 필요합니다.".into());
    }
    Ok(())
}

fn runtime() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let flag = |s: &str| args.iter().any(|a| a == s);
    if args.len() == 1 && flag("--version") {
        println!("{VERSION}");
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        unsafe {
            libc::umask(0o077);
        }
        if args.len() == 1 {
            if flag("--session") {
                return deskpet_device::session::compositor();
            }
            if flag("--present") {
                return deskpet_device::session::present();
            }
            if flag("--panel") {
                role("deskpet-display")?;
                return Bridge::start(Target::Panel, false).into_ui(false);
            }
            if flag("--service") {
                role("deskpet")?;
                let dir = Path::new("/var/lib/deskpet");
                let _lock = profile_lock(dir)?;
                let app = Assistant::open(dir, false)?;
                for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
                    signal_hook::flag::register(signal, Arc::clone(&app.exiting))
                        .map_err(|_| "신호 처리 오류")?;
                }
                app.start();
                let result = momo::channel::unix::serve(&app);
                app.shutdown();
                return result;
            }
            if flag("--health") {
                print!("{}", Target::Panel.call("health", None)?);
                return Ok(());
            }
        }
    }
    if matches!(args.len(), 3 | 4) && args[0] == "--render" {
        let dest = Path::new(&args[2]);
        if dest.exists() || dest.is_symlink() {
            return Err("새 이미지 경로를 지정해 주세요.".into());
        }
        if args.len() == 4 {
            let mode = args[3]
                .to_str()
                .filter(|s| *s != "auto" && deskpet_system::valid_mode(s))
                .ok_or("해상도는 1280x720 형식으로 입력하세요.")?;
            let (w, h) = mode.split_once('x').ok_or("해상도를 확인하세요.")?;
            return deskpet_panel::render_sized(
                args[1].to_str().ok_or("장면 이름을 확인하세요.")?,
                dest,
                true,
                w.parse().map_err(|_| "잘못된 너비")?,
                h.parse().map_err(|_| "잘못된 높이")?,
            );
        }
        return deskpet_panel::render_png(
            args[1].to_str().ok_or("장면 이름을 확인하세요.")?,
            dest,
            true,
        );
    }
    let mut profile = None;
    let mut size = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].to_str() {
            Some("--home") if profile.is_none() && i + 1 < args.len() => {
                i += 1;
                profile = Some(PathBuf::from(&args[i]));
            }
            Some("--size") if size.is_none() && i + 1 < args.len() => {
                i += 1;
                size = Some(
                    args[i]
                        .to_str()
                        .filter(|v| *v != "auto" && deskpet_system::valid_mode(v))
                        .ok_or("해상도는 1280x720 형식으로 입력하세요.")?
                        .to_owned(),
                );
            }
            Some("--mock-audio") => {}
            _ => {
                return Err(
                    "지원하는 옵션은 --home, --size, --mock-audio, --render, --version입니다."
                        .into(),
                )
            }
        }
        i += 1;
    }
    // The simulator's temporary override never changes the host display mode
    // or a stored preference. No worker threads have been created at this point.
    if let Some(size) = size {
        env::set_var("DESKPET_WINDOW_SIZE", size);
    }
    let dir = profile
        .or_else(|| {
            env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| {
                    env::var_os("HOME").map(|base| PathBuf::from(base).join(".local/share"))
                })
                .map(|base| base.join("DeskPet-Simulator"))
        })
        .ok_or("사용자 저장 위치가 없어요.")?;
    let _lock = profile_lock(&dir)?;
    let app = Assistant::open(&dir, true)?;
    app.start();
    let result = Bridge::start(Target::Local(app.clone()), flag("--mock-audio")).into_ui(true);
    app.shutdown();
    result
}

fn main() {
    // Do not write arbitrary user inputs or backtraces to a system log.
    std::panic::set_hook(Box::new(|p| {
        if let Some(location) = p.location() {
            let name = Path::new(location.file())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("momo");
            eprintln!("DeskPet stopped at {name} line {}", location.line());
        }
    }));
    if let Err(problem) = runtime() {
        #[cfg(windows)]
        if env::args_os().len() == 1 {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            let t: Vec<u16> = "DeskPet OS 1.0\0".encode_utf16().collect();
            let m: Vec<u16> = problem.encode_utf16().chain(Some(0)).collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    m.as_ptr(),
                    t.as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        eprintln!("{problem}");
        std::process::exit(1)
    }
}
