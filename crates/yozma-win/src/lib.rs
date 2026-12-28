//! Platform layer: Windows here, a Mac in `mac`, Linux in `linux`. The gesture and insertion decisions
//! are plain logic so they can be tested anywhere; only the thin wrappers need a real desktop.

pub mod access;
pub mod alphabet;
pub mod gesture;
pub mod insert;
#[cfg(any(target_os = "macos", target_os = "linux", test))]
mod remembered;
#[cfg(any(windows, target_os = "linux"))]
mod tones;

#[cfg(windows)]
pub mod assistants;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod credentials;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod mic_use;
#[cfg(windows)]
pub mod sound;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod target;
#[cfg(windows)]
pub mod typing;

#[cfg(target_os = "macos")]
#[path = "mac/ffi.rs"]
mod mac_ffi;
#[cfg(target_os = "macos")]
pub use mac_ffi::PlatformError;
#[cfg(target_os = "macos")]
#[path = "mac/clipboard.rs"]
pub mod clipboard;
#[cfg(target_os = "macos")]
#[path = "mac/credentials.rs"]
pub mod credentials;
#[cfg(target_os = "macos")]
#[path = "mac/hook.rs"]
pub mod hook;
#[cfg(target_os = "macos")]
#[path = "mac/mic_use.rs"]
pub mod mic_use;
#[cfg(target_os = "macos")]
#[path = "mac/sound.rs"]
pub mod sound;
#[cfg(target_os = "macos")]
#[path = "mac/system.rs"]
pub mod system;
#[cfg(target_os = "macos")]
#[path = "mac/target.rs"]
pub mod target;
#[cfg(target_os = "macos")]
#[path = "mac/typing.rs"]
pub mod typing;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{PlatformError, clipboard, credentials, hook, mic_use, sound, system, target, typing};
