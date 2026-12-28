//! Host helper for building ARM64 Linux binaries with a private Windows Zig toolchain.
//! GCC response files must also be translated when rustc exceeds the Win32 argv limit.
use std::{env,fs,ffi::OsString,path::Path,process::{Command,exit}};

fn adapt(s:&str,compiler:bool,skip:&mut bool)->Option<String>{
    if *skip{*skip=false;return None}
    let option=s.trim().trim_matches('"');
    if !compiler{return Some(s.into())}
    if matches!(option,"-target"|"--target"){*skip=true;return None}
    if option.starts_with("--target="){return None}
    if option=="-lgcc_s"{return Some("-lunwind".into())}
    if matches!(option,"-mfix-cortex-a53-843419"|"-lgcc"|"-Wl,-Bdynamic"|"-Wl,-Bstatic"|"-fuse-ld=lld"|"-mno-outline-atomics"|"-fno-plt"){
        return None
    }
    Some(s.into())
}

fn main(){
    let this=env::current_exe().unwrap();
    let stem=this.file_stem().unwrap().to_string_lossy();
    let mode=if stem.ends_with("-ar"){"ar"}else if stem.ends_with("g++"){"c++"}else{"cc"};
    let target=env::var("MOMO_ZIG_TARGET").unwrap_or("aarch64-linux-gnu.2.36".into());
    let zig=env::var_os("DESKPET_ZIG").map(OsString::from).unwrap_or_else(||
       this.parent().unwrap().parent().unwrap().join("ziglang/zig.exe").into_os_string());
    let mut cmd=Command::new(zig);
    cmd.arg(mode);
    if mode!="ar"{cmd.args(["-target",&target]);}
    let mut omit=false;
    let mut files=Vec::new();
    for arg in env::args_os().skip(1){
        let s=arg.to_string_lossy();
        if let Some(path)=s.strip_prefix('@').filter(|p|Path::new(p).is_file()){
            let body=fs::read_to_string(path).expect("GCC response");
            let parts:Vec<String>=body.lines().filter_map(|line|adapt(line,mode!="ar",&mut omit)).collect();
            let response=env::temp_dir().join(format!("momo-link-{}-{}.rsp",std::process::id(),files.len()));
            use std::io::Write;
            let mut out=fs::File::create_new(&response).expect("new response");
            writeln!(out,"{}",parts.join("\n")).unwrap();
            if env::var_os("DESKPET_ZIG_DEBUG").is_some(){
                eprintln!("Response {} arguments, start {:?}",parts.len(),&body[..180.min(body.len())]);
            }
            cmd.arg(format!("@{}",response.display()));
            files.push(response);
        }else if let Some(t)=adapt(&s,mode!="ar",&mut omit){cmd.arg(t);}
    }
    let status=cmd.status();
    for path in files{let _=fs::remove_file(path);}
    exit(status.unwrap().code().unwrap_or(1));
}
