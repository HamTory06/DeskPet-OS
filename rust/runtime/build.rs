use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=momo.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=momo=/Brepro");
    }
    let base = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Windows Kits/10/bin");
    let mut choices = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .collect::<Vec<_>>();
    choices.sort();
    let Some(tool) = choices.pop() else {
        println!(
            "cargo:warning=Windows SDK resource compiler not installed. Building without icon."
        );
        return;
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = out.join("momo.rc");
    let target = out.join("momo.res");
    fs::write(
        &source,
        r#"1 ICON "momo.ico"
1 VERSIONINFO
FILEVERSION 1,0,2,0
PRODUCTVERSION 1,0,2,0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "ProductName", "DeskPet OS 1.0\0"
   VALUE "FileDescription", "Momo - DeskPet Simulator\0"
   VALUE "FileVersion", "1.0.2\0"
   VALUE "ProductVersion", "1.0.2\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END"#,
    )
    .unwrap();
    let ok = Command::new(tool)
        .arg("/nologo")
        .arg("/fo")
        .arg(&target)
        .arg(source)
        .status()
        .unwrap();
    assert!(ok.success());
    println!("cargo:rustc-link-arg-bin=momo={}", target.display());
}
