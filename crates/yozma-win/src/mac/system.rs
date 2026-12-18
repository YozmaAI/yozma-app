//! Links, starting at login, one running copy.

use crate::mac_ffi::PlatformError;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MIC_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
pub const SOUND_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.sound";
/// Where "Press 🌐 key to" is chosen.
pub const KEYBOARD_SETTINGS: &str = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

/// Whether macOS leaves Fn alone ("Press 🌐 key to: Do Nothing"). Otherwise letting go of it also
/// switches the input source, opens emoji or starts Apple's dictation. Only read, never changed:
/// that setting is the user's.
pub fn fn_key_is_free() -> bool {
    Command::new("defaults")
        .args(["read", "com.apple.HIToolbox", "AppleFnUsageType"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .is_some_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "0")
}

pub fn open_uri(uri: &str) {
    if let Err(error) = Command::new("open").arg(uri).spawn() {
        log::warn!("could not open a link: {error}");
    }
}

/// The app bundle declares its link scheme itself, in Info.plist.
pub fn register_url_scheme(_scheme: &str, _description: &str, _exe: &Path) -> Result<(), PlatformError> {
    Ok(())
}

fn launch_agent(name: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/LaunchAgents").join(format!("app.yozma.{}.plist", name.to_lowercase()))
}

fn xml_escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `None` takes it away again.
pub fn set_run_at_login(name: &str, exe: Option<&Path>) -> Result<(), PlatformError> {
    let path = launch_agent(name);
    let Some(exe) = exe else {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(PlatformError(error.to_string())),
            _ => Ok(()),
        };
    };
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>app.yozma.{label}</string>
  <key>ProgramArguments</key><array><string>{exe}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
        label = name.to_lowercase(),
        exe = xml_escaped(&exe.to_string_lossy()),
    );
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| PlatformError(error.to_string()))?;
    }
    std::fs::write(&path, plist).map_err(|error| PlatformError(error.to_string()))
}

pub fn show_error(title: &str, text: &str) {
    let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("display alert \"{}\" message \"{}\" as critical", quoted(title), quoted(text));
    let _ = Command::new("osascript").args(["-e", &script]).status();
}

unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

/// Held for as long as the app runs. The system lets go of it however the app ends.
pub struct SingleInstance(#[allow(dead_code)] File);

impl SingleInstance {
    pub fn acquire(name: &str) -> Option<Self> {
        let safe: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let path = std::env::temp_dir().join(format!("{safe}.lock"));
        let file = File::create(path).ok()?;
        (unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0).then_some(Self(file))
    }
}
