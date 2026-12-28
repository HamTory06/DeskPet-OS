//! Installed outside signed app versions. Socket input is never a command line.
#[cfg(target_os = "linux")]
fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    if std::env::args_os().len() != 1 || deskpet_device::control::main_control().is_err() {
        std::process::exit(1)
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(2)
}
