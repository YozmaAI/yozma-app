//! Synthesised keyboard input. Every event carries `INJECTED_MARKER` so our own hook can
//! tell it apart from the user's real key presses.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_BACK, VK_C, VK_CONTROL, VK_LCONTROL,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V, VK_Z,
};

/// Value of `dwExtraInfo` on everything we inject. "YOZM" in ASCII.
pub const INJECTED_MARKER: usize = 0x594F_5A4D;

const MODIFIERS: [VIRTUAL_KEY; 11] =
    [VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];

fn key_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: INJECTED_MARKER } },
    }
}

fn send(inputs: &[INPUT]) -> windows::core::Result<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        // UIPI blocks injection into higher-integrity windows and SendInput reports it only this way.
        Err(windows::core::Error::from_thread())
    }
}

/// Keys the user is still holding, which would turn our Ctrl+V into something else.
pub fn held_modifiers() -> Vec<VIRTUAL_KEY> {
    MODIFIERS.into_iter().filter(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0).collect()
}

/// Releases any held modifier so a chord we send next arrives clean.
pub fn release_modifiers() -> windows::core::Result<()> {
    let inputs: Vec<INPUT> = held_modifiers().into_iter().map(|key| key_input(key, 0, KEYEVENTF_KEYUP)).collect();
    if inputs.is_empty() { Ok(()) } else { send(&inputs) }
}

fn ctrl_chord(key: VIRTUAL_KEY) -> windows::core::Result<()> {
    release_modifiers()?;
    send(&[
        key_input(VK_CONTROL, 0, KEYBD_EVENT_FLAGS(0)),
        key_input(key, 0, KEYBD_EVENT_FLAGS(0)),
        key_input(key, 0, KEYEVENTF_KEYUP),
        key_input(VK_CONTROL, 0, KEYEVENTF_KEYUP),
    ])
}

pub fn send_paste() -> windows::core::Result<()> {
    ctrl_chord(VK_V)
}

pub fn send_undo() -> windows::core::Result<()> {
    ctrl_chord(VK_Z)
}

pub fn send_copy() -> windows::core::Result<()> {
    ctrl_chord(VK_C)
}

/// Replays the dictation key's own job after the gesture decided it was only a tap.
pub fn tap_key(code: u32) -> windows::core::Result<()> {
    let vk = VIRTUAL_KEY(code as u16);
    send(&[key_input(vk, 0, KEYBD_EVENT_FLAGS(0)), key_input(vk, 0, KEYEVENTF_KEYUP)])
}

/// One key press as the keyboard sent it, so it can be sent again exactly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stroke {
    pub vk: u32,
    pub scan: u32,
    pub extended: bool,
}

/// Sends key presses the hook held back, in the order they happened. Their releases come from the
/// keyboard itself.
pub fn press_keys(strokes: &[Stroke]) -> windows::core::Result<()> {
    let inputs: Vec<INPUT> = strokes
        .iter()
        .map(|stroke| {
            let flags = if stroke.extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            key_input(VIRTUAL_KEY(stroke.vk as u16), stroke.scan as u16, flags)
        })
        .collect();
    send(&inputs)
}

/// The mouse's side buttons, as Windows numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseSide {
    X1,
    X2,
}

/// The same for a side button, which most browsers read as Back or Forward.
pub fn tap_mouse(side: MouseSide) -> windows::core::Result<()> {
    let data = match side {
        MouseSide::X1 => 1,
        MouseSide::X2 => 2,
    };
    let button = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: INJECTED_MARKER } },
    };
    send(&[button(MOUSEEVENTF_XDOWN), button(MOUSEEVENTF_XUP)])
}

/// One letter as Unicode key events, for a key the new alphabet took. Unlike `type_unicode` it lets
/// the person's Shift be: they are still typing, and the next letter needs it.
pub fn type_char(letter: char) -> windows::core::Result<()> {
    let mut units = [0u16; 2];
    let inputs: Vec<INPUT> = letter
        .encode_utf16(&mut units)
        .iter()
        .flat_map(|&unit| {
            [key_input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE), key_input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
        })
        .collect();
    send(&inputs)
}

/// Takes back so many characters before the cursor and types others in their place.
pub fn revise(remove: usize, add: &str) -> windows::core::Result<()> {
    release_modifiers()?;
    let backspace = [key_input(VK_BACK, 0, KEYBD_EVENT_FLAGS(0)), key_input(VK_BACK, 0, KEYEVENTF_KEYUP)];
    let inputs: Vec<INPUT> = std::iter::repeat_n(backspace, remove).flatten().collect();
    for batch in inputs.chunks(512) {
        send(batch)?;
    }
    if add.is_empty() { Ok(()) } else { type_unicode(add) }
}

/// Nothing is held between one `revise` and the next here.
pub fn revising_over() {}

/// Types text as Unicode key events, independent of the keyboard layout. Never a line break: in
/// the terminals that get typed text, that would be Enter (`insert::for_typing`).
pub fn type_unicode(text: &str) -> windows::core::Result<()> {
    release_modifiers()?;
    let inputs: Vec<INPUT> = crate::insert::for_typing(text)
        .encode_utf16()
        .flat_map(|unit| {
            [key_input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE), key_input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
        })
        .collect();
    // Large single batches can overflow some apps' input queues.
    for batch in inputs.chunks(512) {
        send(batch)?;
    }
    Ok(())
}
