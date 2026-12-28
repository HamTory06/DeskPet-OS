//! Native DeskPet display for ARM64 Wayland and the Windows simulator.
mod draw;
mod icons;

mod art;
mod book;
mod chat;
mod demo;
mod input;
mod layers;
mod model;
mod navigation;
mod offscreen;
pub use offscreen::Offscreen;
mod controls;
mod settings;
mod view;

pub use demo::{render_png, render_sized};
mod controller;
mod engine;
mod platform;
mod state;
mod viewport;
mod window;

pub use window::run;
mod bench;
mod connection;
mod ime;
mod locale;
#[cfg(test)]
mod tests;
pub use bench::benchmark_idle_face;

/// Translate one exact application label. Dynamic values and unknown messages are left intact.
pub fn service_text<'a>(lang: &str, text: &'a str) -> &'a str {
    locale::Locale::from_tag(lang).text(text)
}
