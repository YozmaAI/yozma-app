//! What kind of desktop this is, and the connection to its X server.
//!
//! Yozma is an X11 program on Wayland desktops too, through XWayland: only there may a window choose
//! where it stands, which the bar and its cards need. What X11 cannot do on Wayland is hear keys pressed
//! in other apps and send keys to them, and that goes through the kernel (`devices`).

use std::fmt;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformError(pub String);

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlatformError {}

/// For the many errors of the libraries here, of which only the words matter.
pub(crate) fn failed(error: impl fmt::Display) -> PlatformError {
    PlatformError(error.to_string())
}

pub fn is_wayland() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        match std::env::var("XDG_SESSION_TYPE").as_deref() {
            Ok("wayland") => true,
            Ok("x11") => false,
            _ => set("WAYLAND_DISPLAY"),
        }
    })
}

x11rb::atom_manager! {
    pub(crate) Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_WM_PID,
        CLIPBOARD,
        TARGETS,
        MULTIPLE,
        TIMESTAMP,
        SAVE_TARGETS,
        INCR,
        UTF8_STRING,
        TEXT,
        YOZMA_DATA,
    }
}

pub(crate) struct X {
    pub conn: RustConnection,
    pub root: u32,
    pub atoms: Atoms,
}

impl X {
    pub fn open() -> Result<Self, PlatformError> {
        let (conn, screen) = x11rb::connect(None).map_err(failed)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn).map_err(failed)?.reply().map_err(failed)?;
        Ok(Self { conn, root, atoms })
    }

    /// The next event, or nothing once the time is up. For the short waits of a reader.
    pub fn next_event(&self, until: Instant) -> Option<Event> {
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(event)) => return Some(event),
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(1)),
                _ => return None,
            }
        }
    }
}

/// Shared by everything that only asks and sends. Whoever listens for events opens its own.
pub(crate) fn x() -> Option<&'static X> {
    static SHARED: OnceLock<Option<X>> = OnceLock::new();
    SHARED.get_or_init(|| X::open().inspect_err(|error| log::error!("no X server: {error}")).ok()).as_ref()
}
