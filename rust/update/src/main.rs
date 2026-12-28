//! DeskPet application release management. No host mounts and no network client.
#![forbid(unsafe_code)]

mod archive;
mod crypto;
mod files;
mod service;
mod update;

use serde_json::{json, Value};
use std::{env, ffi::OsString, path::Path, process::ExitCode};

type Result<T> = std::result::Result<T, &'static str>;
const MALFORMED: &str = "업데이트 형식이 올바르지 않습니다.";
const IO: &str = "업데이트 파일, 권한 또는 저장 공간을 확인하세요.";
const FORMAT: &str = "deskpet-rust-app-1";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PUBLIC: &str = "/etc/deskpet/update-public.pem";

fn ensure(condition: bool, message: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message)
    }
}

const USAGE: &str = "deskpet-update build DIR VERSION BUNDLE --key KEY\n\
deskpet-update verify BUNDLE [--signature SIG] [--public-key PUBLIC]\n\
deskpet-update apply BUNDLE [--signature SIG]\n\
deskpet-update apply-expected BUNDLE RELEASE_SHA256\n\
deskpet-update rollback-expected PREVIOUS_VERSION\n\
deskpet-update status | rollback | recover";

fn invoke(args: &[OsString]) -> Result<Value> {
    let action = args.first().and_then(|s| s.to_str()).ok_or(USAGE)?;
    match action {
        "build" if args.len() == 6 && args[4] == "--key" => archive::build(
            Path::new(&args[1]),
            args[2].to_str().ok_or(MALFORMED)?,
            Path::new(&args[3]),
            Path::new(&args[5]),
        ),
        "verify" | "apply" if args.len() >= 2 => {
            let bundle = Path::new(&args[1]);
            let mut signature = None;
            let mut public = None;
            for pair in args[2..].chunks(2) {
                let path = Path::new(pair.get(1).ok_or(USAGE)?);
                match pair[0].to_str() {
                    Some("--signature") if signature.is_none() => signature = Some(path),
                    Some("--public-key") if action == "verify" && public.is_none() => {
                        public = Some(path)
                    }
                    _ => return Err(USAGE),
                }
            }
            if action == "apply" {
                return update::Updater::device()?.apply(bundle, signature);
            }
            let key = public.unwrap_or_else(|| Path::new(PUBLIC));
            if public.is_none() {
                files::trusted(key.parent().ok_or(IO)?, true)?;
            }
            let candidate = archive::verify(bundle, signature, key, &env::temp_dir())?;
            Ok(
                json!({"valid":true,"version":candidate.release.version,"sha256":candidate.release.sha256}),
            )
        }
        "apply-expected" if args.len() == 3 => {
            let expected = args[2].to_str().ok_or(MALFORMED)?;
            update::Updater::device()?.apply_expected(Path::new(&args[1]), expected)
        }
        "rollback-expected" if args.len() == 2 => {
            let expected = args[1].to_str().ok_or(MALFORMED)?;
            update::Updater::device()?.rollback_expected(expected)
        }
        "status" if args.len() == 1 => update::Updater::device()?.status(),
        "recover" if args.len() == 1 => update::Updater::device()?.recover(),
        "rollback" if args.len() == 1 => update::Updater::device()?.rollback(),
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match invoke(&args) {
        Ok(mut response) => {
            response["ok"] = Value::Bool(true);
            println!("{response}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
