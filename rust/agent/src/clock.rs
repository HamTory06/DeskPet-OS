//! KST for source dates and calendar instructions.
use chrono::{DateTime, FixedOffset, Utc};

pub(crate) const MODEL: &str = "gpt-realtime-2.1-mini";
pub(crate) const TRANSCRIBE: &str = "gpt-transcribe";
pub(crate) const MAX_OUTPUT: u64 = 1024;
pub(crate) const VOICE_SECONDS: u64 = 600;
pub(crate) fn zone() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).expect("KST")
}
pub(crate) fn now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&zone())
}
