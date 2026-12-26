//! Keys sent to whatever window has the focus: through the X server, or a virtual keyboard on Wayland.
//!
//! Text goes in with Shift+Insert. It is the same key on every layout, where Ctrl+V is another one on a
//! Cyrillic or Dvorak layout, and terminals, which keep Ctrl+V for themselves, take it as well.

use super::devices;
use super::hook;
use super::session::{PlatformError, X, failed, is_wayland, x};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;

/// The kernel's names of the keys, which the settings use too. An X key code is 8 more.
const KEY_BACKSPACE: u16 = 14;
const KEY_LEFTCTRL: u16 = 29;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_Z: u16 = 44;
const KEY_INSERT: u16 = 110;
pub(crate) const X_OFFSET: u16 = 8;

const SYM_BACKSPACE: u32 = 0xFF08;
const SYM_SHIFT: u32 = 0xFFE1;
const SYM_CONTROL: u32 = 0xFFE3;
const SYM_INSERT: u32 = 0xFF63;
const SYM_Z: u32 = 0x7A;

/// A modifier still held from the shortcut that asked for this would make another shortcut of it.
const LET_GO_PATIENCE: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseSide {
    X1,
    X2,
}

/// Which key of this keyboard writes the symbol, on whichever of its layouts.
fn key_writing(symbol: u32, usual: u16) -> u8 {
    let usual = (usual + X_OFFSET) as u8;
    let Some(x) = x() else { return usual };
    let (first, last) = (x.conn.setup().min_keycode, x.conn.setup().max_keycode);
    let mapping = x.conn.get_keyboard_mapping(first, last - first + 1).ok().and_then(|cookie| cookie.reply().ok());
    let Some(mapping) = mapping else { return usual };
    let per_key = usize::from(mapping.keysyms_per_keycode).max(1);
    let writes = |key: u8| {
        let start = usize::from(key.saturating_sub(first)) * per_key;
        mapping.keysyms.get(start..start + per_key).is_some_and(|symbols| symbols.contains(&symbol))
    };
    if writes(usual) {
        return usual;
    }
    (first..=last).find(|key| writes(*key)).unwrap_or(usual)
}

fn send_step(x: &X, code: u8, is_press: bool) -> Result<(), PlatformError> {
    hook::expect(u16::from(code) - X_OFFSET, is_press);
    let kind = if is_press { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT };
    x.conn.xtest_fake_input(kind, code, 0, x.root, 0, 0, 0).map_err(failed)?.check().map_err(failed)
}

fn send_through_x(keys: &[(u32, u16)]) -> Result<(), PlatformError> {
    let x = x().ok_or_else(|| PlatformError("no X server".into()))?;
    let codes: Vec<u8> = keys.iter().map(|(symbol, usual)| key_writing(*symbol, *usual)).collect();
    let steps = codes.iter().map(|code| (*code, true)).chain(codes.iter().rev().map(|code| (*code, false)));
    for (code, is_press) in steps {
        send_step(x, code, is_press)?;
    }
    Ok(())
}

/// Takes back so many characters before the cursor and puts others in their place. Only on X11: on
/// Wayland nobody tells of a click or of another app coming to the front (`HookControl::sees_touches`).
///
/// The dictation key may be held down all the while, and Right Ctrl with Backspace is a whole word. The
/// server is told it is up; the person's hand is told nothing.
pub fn revise(remove: usize, add: &str) -> Result<(), PlatformError> {
    let x = x().ok_or_else(|| PlatformError("no X server".into()))?;
    for code in hook::held_modifiers() {
        send_step(x, (code + X_OFFSET) as u8, false)?;
    }
    if remove > 0 {
        let backspace = key_writing(SYM_BACKSPACE, KEY_BACKSPACE);
        for _ in 0..remove {
            send_step(x, backspace, true)?;
            send_step(x, backspace, false)?;
        }
    }
    if add.is_empty() {
        return Ok(());
    }
    super::clipboard::paste_piece(add, || send_through_x(&PASTE))
}

/// What was on the clipboard before the first piece may come back.
pub fn revising_over() {
    super::clipboard::pieces_over();
}

fn chord(keys: &[(u32, u16)]) -> Result<(), PlatformError> {
    let asked = Instant::now();
    while !hook::held_modifiers().is_empty() && asked.elapsed() < LET_GO_PATIENCE {
        std::thread::sleep(Duration::from_millis(5));
    }
    if is_wayland() {
        let codes: Vec<u16> = keys.iter().map(|(_, code)| *code).collect();
        devices::press(&codes)
    } else {
        send_through_x(keys)
    }
}

const PASTE: [(u32, u16); 2] = [(SYM_SHIFT, KEY_LEFTSHIFT), (SYM_INSERT, KEY_INSERT)];

pub fn send_paste() -> Result<(), PlatformError> {
    chord(&PASTE)
}

pub fn send_undo() -> Result<(), PlatformError> {
    chord(&[(SYM_CONTROL, KEY_LEFTCTRL), (SYM_Z, KEY_Z)])
}

pub fn send_copy() -> Result<(), PlatformError> {
    chord(&[(SYM_CONTROL, KEY_LEFTCTRL), (SYM_INSERT, KEY_INSERT)])
}

/// For terminals. There is no typing of letters a layout does not have, so it is pasted too, but
/// without line breaks, which would run whatever came before them (`insert::for_typing`).
pub fn type_unicode(text: &str) -> Result<(), PlatformError> {
    super::clipboard::paste_into_terminal(&crate::insert::for_typing(text))
}
