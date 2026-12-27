//! Linux: X11, and Wayland through XWayland with the kernel's own keyboards (`session`, `devices`).

pub mod clipboard;
pub mod credentials;
mod devices;
mod focus;
pub mod hook;
pub mod mic_use;
mod session;
pub mod sound;
pub mod system;
pub mod target;
pub mod typing;

pub use session::PlatformError;
