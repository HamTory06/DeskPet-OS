//! Device and operating system interfaces shared by the Pi service and Windows application.
pub mod audio;
#[cfg(target_os = "linux")]
pub mod control;
pub mod hardware;
#[cfg(target_os = "linux")]
pub mod session;
pub mod settings;
