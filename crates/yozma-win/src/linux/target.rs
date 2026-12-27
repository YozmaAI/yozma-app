//! Which app has the focus, and what kind of thing inside it (`focus`).

pub use super::focus::{FieldText, read_focused_field};

use super::focus;
use super::session::{X, is_wayland, x};
use crate::insert::FocusKind;
use std::time::Duration;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

pub struct ForegroundWindow {
    /// The window's number on the X server. Yozma's own is known by its process instead, as on a Mac.
    pub hwnd: isize,
    pub process_name: String,
    pub minimized: bool,
    pub elevated: bool,
}

/// The core groups apps by their Windows file names, and the same names serve here. `class` is what a
/// window says of itself, which outlives snaps, flatpaks and everything started by `python3`.
fn known_name(class: &str) -> String {
    let class = class.to_lowercase();
    let last = class.rsplit('.').next().unwrap_or(&class);
    let known = match class.as_str() {
        "libreoffice-writer" | "onlyoffice" => "winword",
        "libreoffice-calc" => "excel",
        "libreoffice-impress" => "powerpnt",
        "evolution" | "org.gnome.evolution" | "geary" | "org.gnome.geary" | "org.kde.kmail2" | "kmail" => "mail",
        "telegram-desktop" | "telegramdesktop" | "org.telegram.desktop" => "telegram",
        "chromium" | "chromium-browser" | "google-chrome" | "vivaldi-stable" | "org.gnome.epiphany" | "epiphany" => "chrome",
        "microsoft-edge" => "msedge",
        "brave-browser" => "brave",
        "yandex-browser" => "browser",
        "firefox_firefox" | "librewolf" | "org.mozilla.firefox" | "firefox-esr" => "firefox",
        "code" | "code-oss" | "vscodium" => "code",
        "jetbrains-idea" | "jetbrains-idea-ce" => "idea64",
        "jetbrains-pycharm" | "jetbrains-pycharm-ce" => "pycharm64",
        "jetbrains-webstorm" => "webstorm64",
        "dev.zed.zed" => "zed",
        _ if is_terminal(&class, last) => "terminal",
        _ => last,
    };
    format!("{}.exe", known.replace(' ', ""))
}

fn is_terminal(class: &str, last: &str) -> bool {
    const NAMES: [&str; 17] = [
        "xterm",
        "uxterm",
        "kgx",
        "console",
        "ptyxis",
        "konsole",
        "yakuake",
        "alacritty",
        "kitty",
        "foot",
        "footclient",
        "ghostty",
        "tilix",
        "terminator",
        "st-256color",
        "urxvt",
        "wezterm",
    ];
    class.contains("terminal") || NAMES.contains(&last) || NAMES.contains(&class)
}

fn number(x: &X, window: u32, property: u32, kind: AtomEnum) -> Option<u32> {
    let reply = x.conn.get_property(false, window, property, kind, 0, 1).ok()?.reply().ok()?;
    reply.value32()?.next()
}

/// The two names a window gives itself, the more general one last.
fn class_of(x: &X, window: u32) -> Option<String> {
    let reply = x.conn.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
    let names: Vec<String> = reply
        .value
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    // LibreOffice tells its parts apart only here, all of them "soffice" otherwise.
    names.last().or(names.first()).cloned()
}

/// Without a window manager nobody keeps the active window, and the focus itself has to do.
fn active_window(x: &X) -> Option<u32> {
    if let Some(window) = number(x, x.root, x.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW) {
        return (window != 0).then_some(window);
    }
    // 0 is nothing and 1 is whatever the pointer is over.
    x.conn.get_input_focus().ok()?.reply().ok().map(|reply| reply.focus).filter(|window| *window > 1)
}

pub fn foreground_window() -> Option<ForegroundWindow> {
    let window = x().and_then(|x| {
        let window = active_window(x)?;
        let own = number(x, window, x.atoms._NET_WM_PID, AtomEnum::CARDINAL) == Some(std::process::id());
        let process_name = class_of(x, window).map(|class| known_name(&class)).unwrap_or_default();
        let hwnd = if own { std::process::id() as isize } else { window as isize };
        Some(ForegroundWindow { hwnd, process_name, minimized: false, elevated: false })
    });
    if !is_wayland() || window.as_ref().is_some_and(|window| window.hwnd == std::process::id() as isize) {
        return window;
    }
    // Wayland does not say which app is in front, only that it is none of the X server's. One number for
    // all of them: the text goes to whichever has the focus once it is ready.
    Some(ForegroundWindow { hwnd: 0, process_name: String::new(), minimized: false, elevated: false })
}

#[derive(Default)]
pub struct FocusInspector(());

impl FocusInspector {
    pub fn prewarm(&self) {
        focus::start();
    }

    /// Never waits longer than `focus` itself does.
    pub fn query(&mut self, _deadline: Duration) -> FocusKind {
        focus::kind()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_get_the_names_the_core_groups_them_by() {
        for (class, name) in [
            ("Google-chrome", "chrome.exe"),
            ("firefox_firefox", "firefox.exe"),
            ("TelegramDesktop", "telegram.exe"),
            ("org.telegram.desktop", "telegram.exe"),
            ("libreoffice-writer", "winword.exe"),
            ("Code", "code.exe"),
            ("Slack", "slack.exe"),
            ("thunderbird", "thunderbird.exe"),
        ] {
            assert_eq!(known_name(class), name, "{class}");
        }
    }

    #[test]
    fn terminals_are_known_so_that_nothing_is_run_in_them() {
        for class in ["Gnome-terminal", "org.gnome.Ptyxis", "org.gnome.Console", "org.kde.konsole", "XTerm", "Alacritty", "kitty"] {
            assert_eq!(known_name(class), "terminal.exe", "{class}");
            assert!(crate::insert::prefers_typing(&known_name(class)), "{class}");
        }
        assert!(!crate::insert::prefers_typing(&known_name("gedit")));
    }
}
