//! Links, starting at login, one running copy.

use crate::access::{Typing, gives_app_by_app, typing_state};
use crate::mac_ffi::{PlatformError, ask_for_accessibility, controls_every_app, is_accessible};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const MIC_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
pub const SOUND_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.sound";
pub const TYPING_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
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

const BUNDLE_ID: &str = "app.yozma.desktop";

/// Whether macOS lets Yozma type the text into other apps: its Accessibility permission, which macOS
/// 27.3 renamed "System & App Protection Override". Hearing the dictation key does not need it.
pub fn typing() -> Typing {
    typing_state(is_accessible(), gives_typing_app_by_app(), controls_every_app)
}

/// Whether this macOS gives that permission app by app, through a list instead of one switch.
/// `sw_vers` is asked because macOS may tell an app built for an older one an older version.
pub fn gives_typing_app_by_app() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let output = Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok().filter(|output| output.status.success());
        let version = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
        let answer = gives_app_by_app(version.as_deref());
        log::info!("macOS {}, typing allowed app by app: {answer}", version.as_deref().unwrap_or("of an unknown version"));
        answer
    })
}

/// Has macOS show its question, which also puts Yozma on the list, and opens the list itself: the
/// question comes only once, and whoever has seen it needs the switch. macOS 27.3 asks nothing, and
/// there Yozma has to be added to the list by hand. What was allowed is never taken away here: macOS
/// may be late in telling of it.
pub fn ask_for_typing() {
    log::info!("typing: asked macOS for Accessibility, allowed: {}", ask_for_accessibility());
    open_uri(TYPING_SETTINGS);
}

/// Tells one build from another. Without Apple's signature a permission belongs to one build alone.
pub fn build_mark() -> Option<String> {
    let file = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
    let changed = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", file.len(), changed.as_secs()))
}

/// Once, as a new build is first opened: the list may still show an older Yozma switched on, which
/// counts for nothing and would keep the new one off the list.
pub fn forget_older_build() {
    let done = Command::new("tccutil").args(["reset", "Accessibility", BUNDLE_ID]).output();
    log::info!("typing: an older build's answer taken away: {}", done.is_ok_and(|output| output.status.success()));
}

/// "macOS 26.1", for a message to us.
pub fn name_and_version() -> String {
    let told = Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
    let version = told.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()).unwrap_or_default();
    format!("macOS {version} {}", std::env::consts::ARCH)
}

/// Whether an update can be put in this app's place without macOS asking for an administrator: the app
/// and the folder it lies in are this person's to write to, and it is not run from the disk image.
pub fn may_replace_itself() -> bool {
    unsafe extern "C" {
        fn access(path: *const std::ffi::c_char, mode: std::ffi::c_int) -> std::ffi::c_int;
    }
    const WRITE: std::ffi::c_int = 2;
    let writable = |path: &Path| {
        use std::os::unix::ffi::OsStrExt;
        // SAFETY: a string that ends in a zero, only read.
        std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|path| unsafe { access(path.as_ptr(), WRITE) } == 0)
    };
    let Some(bundle) = std::env::current_exe().ok().and_then(|exe| exe.ancestors().nth(3).map(Path::to_path_buf)) else { return false };
    !is_misplaced() && keeps_its_permissions(&bundle) && writable(&bundle) && bundle.parent().is_some_and(writable)
}

/// macOS remembers a permission for the certificate a program is signed with. Without one it remembers
/// this very build: the next version would type nothing until the person gives it anew, and that must
/// not happen behind their back.
fn keeps_its_permissions(bundle: &Path) -> bool {
    static KEEPS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KEEPS.get_or_init(|| {
        let told = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(bundle).output();
        told.is_ok_and(|output| names_a_certificate(&String::from_utf8_lossy(&output.stdout)))
    })
}

/// `designated => identifier "app.yozma.desktop" and certificate leaf = H"..."`, or a `cdhash` alone.
fn names_a_certificate(requirement: &str) -> bool {
    requirement.contains("certificate ") || requirement.contains("anchor ")
}

/// Opens this app again once it has quit, which the caller does next, with its window or quietly. macOS may tell a running app of a
/// new permission late; one just opened always knows. Through `open`, so that macOS sees Yozma itself
/// asking and not a shell. False when this is no app bundle.
pub fn open_again_after_quit(hub: bool) -> bool {
    let Some(bundle) = std::env::current_exe().ok().and_then(|exe| exe.ancestors().nth(3).map(Path::to_path_buf)) else { return false };
    if bundle.extension().is_none_or(|extension| extension != "app") {
        return false;
    }
    let wait_and_open = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; open "$2" --args "$3""#;
    let opened = Command::new("/bin/sh")
        .args(["-c", wait_and_open, "sh"])
        .arg(std::process::id().to_string())
        .arg(&bundle)
        .arg(if hub { "--hub" } else { "--quiet" })
        .spawn();
    opened.inspect_err(|error| log::warn!("could not open Yozma again: {error}")).is_ok()
}

/// Opened from the disk image, or from Downloads, where macOS runs a copy from a hidden place that
/// changes every time: permissions and updates do not hold there.
pub fn is_misplaced() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_passing_place(&exe))
}

fn is_passing_place(exe: &Path) -> bool {
    exe.starts_with("/Volumes") || exe.components().any(|part| part.as_os_str() == "AppTranslocation")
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

#[cfg(test)]
mod tests {
    use super::{is_passing_place, names_a_certificate};
    use std::path::Path;

    #[test]
    fn permissions_are_kept_only_for_a_certificate() {
        assert!(names_a_certificate("designated => identifier \"app.yozma.desktop\" and certificate leaf = H\"0651f431\""));
        assert!(names_a_certificate("designated => anchor apple generic and identifier \"app.yozma.desktop\""));
        assert!(!names_a_certificate("# designated => cdhash H\"5553a06a174ad52287b92b053f920ebeb25ecd84\""));
        assert!(!names_a_certificate(""));
    }

    #[test]
    fn an_app_opened_before_it_was_installed_is_told_apart() {
        let place = |exe: &str| is_passing_place(Path::new(exe));
        assert!(place("/Volumes/Yozma/Yozma.app/Contents/MacOS/Yozma"));
        assert!(place("/private/var/folders/x/T/AppTranslocation/1-2/d/Yozma.app/Contents/MacOS/Yozma"));
        assert!(!place("/Applications/Yozma.app/Contents/MacOS/Yozma"));
        assert!(!place("/Users/a/Applications/Yozma.app/Contents/MacOS/Yozma"));
    }
}
