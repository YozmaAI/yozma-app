//! The few system calls the Mac layer needs, declared by hand: there is nothing to build for them,
//! and a wrapper crate for each framework would be more to keep up with than these lines.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt;

/// What a Mac call can fail with. The Windows layer has its own error type from its own bindings.
#[derive(Debug, Clone)]
pub struct PlatformError(pub String);

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlatformError {}

pub type CFTypeRef = *const c_void;
pub type CFMachPortRef = *mut c_void;
pub type CFRunLoopSourceRef = *mut c_void;
pub type CFRunLoopRef = *mut c_void;
pub type CGEventRef = *mut c_void;
pub type CGEventSourceRef = *mut c_void;
pub type AXUIElementRef = *mut c_void;

pub const K_CG_SESSION_EVENT_TAP: u32 = 1;
pub const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
pub const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;
pub const K_CG_HID_EVENT_TAP: u32 = 0;
pub const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
pub const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
pub const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
pub const K_CG_EVENT_KEY_DOWN: u32 = 10;
pub const K_CG_EVENT_KEY_UP: u32 = 11;
pub const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
pub const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
pub const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
pub const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
pub const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
pub const K_CG_EVENT_SOURCE_STATE_HID: i32 = 1;

pub const FLAG_SHIFT: u64 = 0x2_0000;
pub const FLAG_OPTION: u64 = 0x8_0000;
pub const FLAG_COMMAND: u64 = 0x10_0000;
pub const FLAG_CONTROL: u64 = 0x4_0000;
pub const FLAG_CAPS_LOCK: u64 = 0x1_0000;
/// The device bit of the right Option key, beside the shared `FLAG_OPTION`.
pub const FLAG_RIGHT_OPTION: u64 = 0x40;

pub type EventTapCallback = unsafe extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        mask: u64,
        callback: EventTapCallback,
        refcon: *mut c_void,
    ) -> CFMachPortRef;
    pub fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    pub fn CGEventTapIsEnabled(tap: CFMachPortRef) -> bool;
    pub fn CGEventGetFlags(event: CGEventRef) -> u64;
    pub fn CGEventSetFlags(event: CGEventRef, flags: u64);
    pub fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    pub fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    pub fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    pub fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    pub fn CGEventSourceCreate(state: i32) -> CGEventSourceRef;
    pub fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, down: bool) -> CGEventRef;
    pub fn CGEventKeyboardSetUnicodeString(event: CGEventRef, length: usize, text: *const u16);
    pub fn CGEventKeyboardGetUnicodeString(event: CGEventRef, max: usize, length: *mut usize, text: *mut u16);
    pub fn CGEventPost(tap: u32, event: CGEventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub static kCFRunLoopDefaultMode: CFTypeRef;
    pub static kCFAllocatorDefault: CFTypeRef;
    pub fn CFMachPortCreateRunLoopSource(allocator: CFTypeRef, port: CFMachPortRef, order: isize) -> CFRunLoopSourceRef;
    pub fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    pub fn CFRunLoopAddSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFTypeRef);
    pub fn CFRunLoopRemoveSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFTypeRef);
    pub fn CFMachPortInvalidate(port: CFMachPortRef);
    pub fn CFRunLoopRunInMode(mode: CFTypeRef, seconds: f64, return_after_source: bool) -> i32;
    pub fn CFRelease(object: CFTypeRef);
    pub fn CFStringCreateWithCString(allocator: CFTypeRef, text: *const c_char, encoding: u32) -> CFTypeRef;
    pub fn CFStringGetCString(text: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32) -> bool;
    pub fn CFStringGetLength(text: CFTypeRef) -> isize;
    pub fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    pub fn CFStringGetTypeID() -> usize;
    pub fn CFGetTypeID(object: CFTypeRef) -> usize;
    pub fn CFHash(object: CFTypeRef) -> usize;
    pub fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFTypeRef;
    pub static kCFTypeDictionaryKeyCallBacks: c_void;
    pub static kCFTypeDictionaryValueCallBacks: c_void;
    pub static kCFBooleanTrue: CFTypeRef;
    pub static kCFBooleanFalse: CFTypeRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub static kAXTrustedCheckOptionPrompt: CFTypeRef;
    pub fn AXIsProcessTrusted() -> bool;
    pub fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
    pub fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    pub fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
    pub fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
    pub fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> i32;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    pub fn IsSecureEventInputEnabled() -> bool;
}

const UTF8: u32 = 0x0800_0100;

/// A CoreFoundation string for the length of one call.
pub struct CfString(pub CFTypeRef);

impl CfString {
    pub fn new(text: &str) -> Self {
        let text = CString::new(text).unwrap_or_default();
        Self(unsafe { CFStringCreateWithCString(kCFAllocatorDefault, text.as_ptr(), UTF8) })
    }
}

impl Drop for CfString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

pub fn read_cf_string(text: CFTypeRef) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let mut buffer = [0 as c_char; 256];
    let done = unsafe { CFStringGetCString(text, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) };
    done.then(|| unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())
}

/// A string of any length, up to `max_chars` UTF-16 units; `None` for anything longer, or for a
/// value that is not a string at all (a field's value can be a number or a date).
pub fn read_long_cf_string(text: CFTypeRef, max_chars: isize) -> Option<String> {
    if text.is_null() || unsafe { CFGetTypeID(text) != CFStringGetTypeID() } {
        return None;
    }
    let length = unsafe { CFStringGetLength(text) };
    if !(0..=max_chars).contains(&length) {
        return None;
    }
    let size = unsafe { CFStringGetMaximumSizeForEncoding(length, UTF8) }.max(0) + 1;
    let mut buffer = vec![0 as c_char; usize::try_from(size).ok()?];
    let done = unsafe { CFStringGetCString(text, buffer.as_mut_ptr(), size, UTF8) };
    done.then(|| unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())
}

/// Whether macOS lets Yozma watch and send keys now. Asks nobody.
pub fn is_accessible() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Whether that holds for every app and not only for some chosen in the settings. For macOS 27.3 and
/// newer; an older one knows nothing of the question and answers as `is_accessible` does.
pub fn controls_every_app() -> bool {
    // The constants for these came with the 27.3 SDK; their values are what macOS reads.
    let (option, every_app) = (CfString::new("AXTrustedCheckOptionTargetBundleIdentifier"), CfString::new("*"));
    // Without a word on the prompt, macOS 15 and 26 crash the app that has no permission.
    unsafe { is_trusted_with([option.0, kAXTrustedCheckOptionPrompt], [every_app.0, kCFBooleanFalse]) }
}

/// Asks macOS for permission to watch and send keys: it shows its own dialog when it has no answer yet.
pub fn ask_for_accessibility() -> bool {
    unsafe { is_trusted_with([kAXTrustedCheckOptionPrompt], [kCFBooleanTrue]) }
}

/// # Safety
/// The options and their values have to be live CoreFoundation objects of the kinds macOS expects.
unsafe fn is_trusted_with<const N: usize>(options: [CFTypeRef; N], values: [CFTypeRef; N]) -> bool {
    unsafe {
        let options = CFDictionaryCreate(
            kCFAllocatorDefault,
            options.as_ptr(),
            values.as_ptr(),
            N as isize,
            std::ptr::from_ref(&kCFTypeDictionaryKeyCallBacks),
            std::ptr::from_ref(&kCFTypeDictionaryValueCallBacks),
        );
        let trusted = AXIsProcessTrustedWithOptions(options);
        if !options.is_null() {
            CFRelease(options);
        }
        trusted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_about_every_app_is_safe_with_and_without_the_permission() {
        if !is_accessible() {
            assert!(!controls_every_app());
        }
    }
}
