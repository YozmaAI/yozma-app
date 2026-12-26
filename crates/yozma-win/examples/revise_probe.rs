//! Writes into Notepad the way a dictation does while it is being said: some words, then the end of them
//! taken back and written again. Then plays a person's key and click, which must both be noticed. It takes
//! the screen for a few seconds, so it is for a machine nobody is sitting at (the test build).
//!
//!     revise_probe

#[cfg(windows)]
fn main() {
    use std::process::Command;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEINPUT,
        SendInput, VK_END,
    };
    use yozma_win::hook::KeyboardHook;
    use yozma_win::target::{foreground_window, read_focused_field};
    use yozma_win::typing::revise;

    fn wait_for(what: &str, mut good: impl FnMut() -> bool) {
        let started = Instant::now();
        while !good() {
            assert!(started.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn send(input: INPUT) {
        assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
    }

    let field = || read_focused_field().map(|field| field.text.trim_end_matches(['\r', '\n']).to_string()).unwrap_or_default();
    let hook = KeyboardHook::start(|_| {}).expect("the hook");
    let control = hook.control();
    let mut notepad = Command::new("notepad.exe").spawn().expect("Notepad");
    wait_for("Notepad in front", || foreground_window().is_some_and(|window| window.process_name.eq_ignore_ascii_case("notepad.exe")));
    std::thread::sleep(Duration::from_secs(1));

    control.watch_clicks(true);
    std::thread::sleep(Duration::from_millis(200));
    let before = control.touches();
    revise(0, "Bugun hayo").expect("writing");
    wait_for("the first words", || field() == "Bugun hayo");
    revise(2, "vo juda yaxşi, ўзбекча").expect("rewriting");
    wait_for("the words put right", || field() == "Bugun havo juda yaxşi, ўзбекча");
    assert_eq!(control.touches(), before, "what Yozma writes is not the person's");

    // Without the mark Yozma puts on its own, these are anybody's.
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_END, dwFlags: flags, ..Default::default() } },
    };
    send(key(Default::default()));
    send(key(KEYEVENTF_KEYUP));
    wait_for("the person's key to be noticed", || control.touches().0 == before.0 + 1);
    let button = |flags| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
    send(button(MOUSEEVENTF_MIDDLEDOWN));
    send(button(MOUSEEVENTF_MIDDLEUP));
    wait_for("the click to be noticed", || control.touches().1 == before.1 + 1);
    control.watch_clicks(false);

    let _ = notepad.kill().and_then(|()| notepad.wait());
    println!("written, put right, and the person's own key and click noticed");
}

#[cfg(not(windows))]
fn main() {
    println!("this is for Windows");
}
