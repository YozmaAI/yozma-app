//! Spike: does the hook see Caps Lock, swallow it and tell a hold from a tap?
//!
//!     cargo run -p yozma-win --example gesture_probe            # press Caps Lock yourself
//!     cargo run -p yozma-win --example gesture_probe -- --self  # scripted key presses

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CAPITAL,
};
use yozma_win::hook::KeyboardHook;

fn press(down: bool) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_CAPITAL,
                wScan: 0,
                dwFlags: if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP },
                time: 0,
                // Not our marker, so the hook treats this exactly like a physical key press.
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

fn caps_on() -> bool {
    unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 == 1 }
}

fn scripted() {
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    println!("-- hold 600 ms: expect StartPushToTalk, StopPushToTalk, caps unchanged");
    press(true);
    wait(600);
    press(false);
    wait(600);
    println!("-- tap: expect caps toggled, no action");
    press(true);
    wait(40);
    press(false);
    wait(600);
    println!("caps after tap: {}", caps_on());
    println!("-- second tap: restores the original caps state");
    press(true);
    wait(40);
    press(false);
    wait(600);
    println!("caps after second tap: {}", caps_on());
    println!("-- double tap: expect StartHandsFree");
    press(true);
    wait(40);
    press(false);
    wait(120);
    press(true);
    wait(40);
    press(false);
    wait(600);
    println!("-- tap again: expect StopHandsFree");
    press(true);
    wait(40);
    press(false);
    wait(600);
}

fn main() {
    let scripted_run = std::env::args().any(|arg| arg == "--self");
    println!("caps at start: {}", caps_on());

    let (sender, receiver) = channel();
    let _hook = KeyboardHook::start(move |event| {
        let _ = sender.send(event);
    })
    .expect("installing the keyboard hook");
    println!("hook installed in {}", if scripted_run { "scripted mode" } else { "manual mode, 20 s" });

    let printer = std::thread::spawn(move || {
        let started = Instant::now();
        while let Ok(action) = receiver.recv() {
            println!("[{:>6} ms] {action:?}", started.elapsed().as_millis());
        }
    });

    if scripted_run {
        scripted();
    } else {
        std::thread::sleep(Duration::from_secs(20));
    }
    println!("caps at end: {}", caps_on());
    drop(_hook);
    let _ = printer.join();
}
