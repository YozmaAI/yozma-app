//! Keys sent to whatever window has the focus.

use crate::mac_ffi::{
    CFRelease, CGEventCreateKeyboardEvent, CGEventKeyboardSetUnicodeString, CGEventPost, CGEventSetFlags, CGEventSetIntegerValueField,
    CGEventSourceCreate, FLAG_COMMAND, K_CG_EVENT_SOURCE_STATE_HID, K_CG_EVENT_SOURCE_USER_DATA, K_CG_HID_EVENT_TAP, PlatformError,
};
use std::ffi::c_void;

/// Set on everything sent from here, so that the hook does not take it for the person's own keys.
pub const INJECTED_MARKER: i64 = 0x594F_5A4D;

const KEY_V: u16 = 9;
const KEY_Z: u16 = 6;
const KEY_C: u16 = 8;
const KEY_BACKSPACE: u16 = 51;
/// macOS drops longer strings from one event.
const UNITS_PER_EVENT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseSide {
    X1,
    X2,
}

fn post_key(key: u16, down: bool, flags: u64) -> Result<(), PlatformError> {
    unsafe {
        let source = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID);
        let event = CGEventCreateKeyboardEvent(source, key, down);
        if event.is_null() {
            if !source.is_null() {
                CFRelease(source.cast_const().cast::<c_void>());
            }
            return Err(PlatformError("could not make a key event".into()));
        }
        CGEventSetFlags(event, flags);
        CGEventSetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA, INJECTED_MARKER);
        CGEventPost(K_CG_HID_EVENT_TAP, event);
        CFRelease(event.cast_const().cast::<c_void>());
        if !source.is_null() {
            CFRelease(source.cast_const().cast::<c_void>());
        }
    }
    Ok(())
}

fn command_chord(key: u16) -> Result<(), PlatformError> {
    post_key(key, true, FLAG_COMMAND)?;
    post_key(key, false, FLAG_COMMAND)
}

pub fn send_paste() -> Result<(), PlatformError> {
    command_chord(KEY_V)
}

pub fn send_undo() -> Result<(), PlatformError> {
    command_chord(KEY_Z)
}

pub fn send_copy() -> Result<(), PlatformError> {
    command_chord(KEY_C)
}

pub fn tap_key(code: u32) -> Result<(), PlatformError> {
    post_key(code as u16, true, 0)?;
    post_key(code as u16, false, 0)
}

/// Side buttons are not offered as a dictation key on a Mac, so nothing ever has to be replayed.
pub fn tap_mouse(_side: MouseSide) -> Result<(), PlatformError> {
    Ok(())
}

/// Takes back so many characters before the cursor and types others in their place.
pub fn revise(remove: usize, add: &str) -> Result<(), PlatformError> {
    for _ in 0..remove {
        tap_key(KEY_BACKSPACE.into())?;
    }
    if add.is_empty() { Ok(()) } else { type_unicode(add) }
}

/// Nothing is held between one `revise` and the next here.
pub fn revising_over() {}

/// Never a line break: where text is typed, that would be Return (`insert::for_typing`).
pub fn type_unicode(text: &str) -> Result<(), PlatformError> {
    let units: Vec<u16> = crate::insert::for_typing(text).encode_utf16().collect();
    for chunk in units.chunks(UNITS_PER_EVENT) {
        for down in [true, false] {
            unsafe {
                let source = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID);
                let event = CGEventCreateKeyboardEvent(source, 0, down);
                if event.is_null() {
                    return Err(PlatformError("could not make a key event".into()));
                }
                CGEventSetFlags(event, 0);
                CGEventKeyboardSetUnicodeString(event, chunk.len(), chunk.as_ptr());
                CGEventSetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA, INJECTED_MARKER);
                CGEventPost(K_CG_HID_EVENT_TAP, event);
                CFRelease(event.cast_const().cast::<c_void>());
                if !source.is_null() {
                    CFRelease(source.cast_const().cast::<c_void>());
                }
            }
        }
    }
    Ok(())
}
