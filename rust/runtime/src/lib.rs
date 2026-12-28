pub mod app;
pub mod channel;
pub mod panel;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_IN: usize = 65536;
pub const MAX_OUT: usize = 12 << 20;
pub const MAX_EVENT: usize = 3 << 20;
pub type Result<T> = std::result::Result<T, String>;

pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
