//! Yozma Bar: the small capsule that shows what a dictation is doing.
//!
//! Drawn natively because the WebView2 version cost 309 MB and 3.7 s to appear. It never takes
//! focus: the dictated text has to land in the window the user was already in.

pub mod layout;

#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use window::{Bar, MeetingSign, Preview, render_preview};

#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
pub use mac::{Bar, MeetingSign};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::{Bar, MeetingSign};
