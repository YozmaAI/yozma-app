//! Test driver: holds Caps Lock for a set time the way a finger would, so a dictation can be
//! exercised without anyone touching the keyboard.
//!
//!     caps_press <expected process> hold <ms>
//!     caps_press <expected process> tap
//!     caps_press <expected process> double
//!     caps_press <expected process> esc-after <ms>     hold, press Esc, then release
//!     caps_press <expected process> insert-last        Alt+Shift+Z
//!     caps_press <expected process> copy-last          Alt+Shift+X
//!     caps_press <expected process> none               presses nothing
//!     caps_press <expected process> select-all         Ctrl+A
//!     caps_press <expected process> transform <digit>  Win+Alt+digit
//!     caps_press <expected process> read               prints the text of its Edit box
//!
//! Refuses to do anything unless the expected process has focus, because whatever is focused
//! is where the dictated text will land.

use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_A, VK_CAPITAL, VK_CONTROL,
    VK_ESCAPE, VK_LWIN, VK_MENU, VK_SHIFT, VK_X, VK_Z,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetForegroundWindow, SendMessageW, WM_GETTEXT, WM_GETTEXTLENGTH};
use windows::core::w;
use yozma_win::target::foreground_window;

/// The text of the foreground window's Edit box, which is all of Notepad's text on Windows 10.
fn edit_text() -> String {
    let window = unsafe { GetForegroundWindow() };
    let edit = unsafe { FindWindowExW(Some(window), None, w!("Edit"), None) }.expect("an Edit box in the foreground window");
    let length = unsafe { SendMessageW(edit, WM_GETTEXTLENGTH, None, None) }.0 as usize;
    let mut text = vec![0u16; length + 1];
    let copied = unsafe { SendMessageW(edit, WM_GETTEXT, Some(WPARAM(text.len())), Some(LPARAM(text.as_mut_ptr() as isize))) }.0 as usize;
    String::from_utf16_lossy(&text[..copied])
}

fn key(vk: VIRTUAL_KEY, up: bool) {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    // No Yozma marker on these: the hook has to treat them as real presses.
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    if sent != 1 {
        eprintln!("SendInput refused the key: {}", windows::core::Error::from_thread());
    }
}

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn main() {
    let mut args = std::env::args().skip(1);
    let expected = args.next().expect("expected process name");
    let action = args.next().expect("hold, tap, double or esc-after");
    let ms: u64 = args.next().and_then(|value| value.parse().ok()).unwrap_or(0);

    let actual = foreground_window().map(|window| window.process_name).unwrap_or_default();
    if !actual.eq_ignore_ascii_case(&expected) {
        eprintln!("refusing: foreground is {actual:?}, expected {expected:?}");
        std::process::exit(3);
    }

    match action.as_str() {
        // Only the check above, for whoever just needs that window in front.
        "none" => {}
        "read" => {
            print!("{}", edit_text());
            return;
        }
        "select-all" => {
            key(VK_CONTROL, false);
            key(VK_A, false);
            key(VK_A, true);
            key(VK_CONTROL, true);
        }
        "transform" => {
            let digit = VIRTUAL_KEY(0x30 + ms as u16);
            key(VK_LWIN, false);
            key(VK_MENU, false);
            wait(40);
            key(digit, false);
            key(digit, true);
            wait(40);
            key(VK_MENU, true);
            key(VK_LWIN, true);
        }
        "hold" => {
            key(VK_CAPITAL, false);
            wait(ms);
            key(VK_CAPITAL, true);
        }
        "tap" => {
            key(VK_CAPITAL, false);
            wait(60);
            key(VK_CAPITAL, true);
        }
        "double" => {
            for _ in 0..2 {
                key(VK_CAPITAL, false);
                wait(60);
                key(VK_CAPITAL, true);
                wait(100);
            }
        }
        "esc-after" => {
            key(VK_CAPITAL, false);
            wait(ms);
            key(VK_ESCAPE, false);
            key(VK_ESCAPE, true);
            wait(100);
            key(VK_CAPITAL, true);
        }
        "insert-last" | "copy-last" => {
            let letter = if action == "insert-last" { VK_Z } else { VK_X };
            key(VK_MENU, false);
            key(VK_SHIFT, false);
            wait(40);
            key(letter, false);
            key(letter, true);
            wait(40);
            key(VK_SHIFT, true);
            key(VK_MENU, true);
        }
        other => {
            eprintln!("unknown action {other}");
            std::process::exit(2);
        }
    }
    println!("ok: {action} on {actual}");
}
