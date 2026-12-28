//! Tries talking to an open assistant by hand:
//! `assistants open`, `assistants look <process> claude|codex`, `assistants tell <process> claude|codex <words>`,
//! `assistants page <window> <start of its address> <words>`, `assistants app` (looks, writes nothing).
//!
//! `assistants press <steps>` works the keys as fingers would, once nobody has touched the computer for
//! three seconds: `ctrl+`, `ctrl-`, `caps+`, `caps-`, `esc`, and numbers for milliseconds between them.

/// Without Yozma's mark: the hook has to take them for real presses.
#[cfg(windows)]
fn press(steps: &[String]) {
    use std::time::Duration;
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        LASTINPUTINFO, SendInput, VIRTUAL_KEY, VK_CAPITAL, VK_ESCAPE, VK_RCONTROL,
    };
    let quiet = || {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = unsafe { GetLastInputInfo(&mut last) };
        unsafe { GetTickCount() }.wrapping_sub(last.dwTime) >= 3_000
    };
    while !quiet() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let key = |key: VIRTUAL_KEY, up: bool| {
        let extended = if key == VK_RCONTROL { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        let flags = extended | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        let input =
            INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } } };
        assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
    };
    for step in steps {
        match step.as_str() {
            "ctrl+" => key(VK_RCONTROL, false),
            "ctrl-" => key(VK_RCONTROL, true),
            "caps+" => key(VK_CAPITAL, false),
            "caps-" => key(VK_CAPITAL, true),
            "esc" => {
                key(VK_ESCAPE, false);
                key(VK_ESCAPE, true);
            }
            pause => std::thread::sleep(Duration::from_millis(pause.parse().expect("a key or a number"))),
        }
    }
}

#[cfg(windows)]
fn main() {
    use std::time::Instant;
    use yozma_win::assistants::{Kind, Place, open, terminal, window};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |index: usize| args.get(index).map_or("", String::as_str);
    let kind = if word(2) == "codex" { Kind::Codex } else { Kind::Claude };
    let number = || word(1).parse::<i64>().expect("a number");
    let started = Instant::now();
    match word(0) {
        "open" => {
            for one in open() {
                println!("{one:?}");
            }
        }
        "look" => println!("{:?}", terminal::look(number() as u32, kind)),
        "tell" => println!("{:?}", terminal::tell(number() as u32, kind, word(3))),
        "page" => {
            static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            PAGE.get_or_init(|| word(2).to_string());
            println!("{:?}", window::tell_page(number() as isize, word(3), |address| address.starts_with(PAGE.get().unwrap())));
        }
        "press" => press(&args[1..]),
        "app" => {
            for one in open() {
                if let Place::App { window } = one.place {
                    println!("window {window}: shows code {:?}, {}", window::shows_code(window), window::describe(window));
                }
            }
        }
        _ => println!("open, look, tell, page, app or press"),
    }
    println!("{} ms", started.elapsed().as_millis());
}

#[cfg(not(windows))]
fn main() {}
