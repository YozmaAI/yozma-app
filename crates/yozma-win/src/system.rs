//! Small things the app asks of Windows.

use crate::access::Typing;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

/// Opens a settings page such as `ms-settings:privacy-microphone`, or the default browser.
pub const MIC_SETTINGS: &str = "ms-settings:privacy-microphone";
pub const SOUND_SETTINGS: &str = "ms-settings:sound";
pub const KEYBOARD_SETTINGS: &str = "ms-settings:typing";

/// Only a Mac asks before an app may type into others.
pub const TYPING_SETTINGS: &str = KEYBOARD_SETTINGS;

/// Ends the other processes of this same program. An assistant may have one open to read the meetings
/// (`--mcp`), and Windows writes over no file that a process runs from: no update could be installed.
pub fn end_other_copies() {
    let Ok(own) = std::env::current_exe() else { return };
    let mine = own.to_string_lossy().to_lowercase();
    // SAFETY: the snapshot and each process handle are closed below, and `entry` says its own size.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let id = entry.th32ProcessID;
            if id != std::process::id()
                && let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, id)
            {
                if crate::target::process_path(process).to_lowercase() == mine {
                    let ended = TerminateProcess(process, 0);
                    log::info!("another copy of this program was closed: {}", ended.is_ok());
                }
                let _ = CloseHandle(process);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
}

pub fn typing() -> Typing {
    Typing::All
}

/// Only a Mac, and a new one, allows it app by app.
pub fn gives_typing_app_by_app() -> bool {
    false
}

pub fn ask_for_typing() {}

pub fn build_mark() -> Option<String> {
    None
}

pub fn forget_older_build() {}

/// Nothing here needs it.
pub fn open_again_after_quit(_hub: bool) -> bool {
    false
}

/// Only a Mac app can be run from the image it came in.
pub fn is_misplaced() -> bool {
    false
}

/// Only a Mac has a key that does something of its own when let go.
pub fn fn_key_is_free() -> bool {
    true
}

pub fn open_uri(uri: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(uri), None, None, SW_SHOWNORMAL);
    }
}

/// "Windows 11 25H2 (26200)", for a message to us.
pub fn name_and_version() -> String {
    let build = read_machine_value("CurrentBuildNumber").unwrap_or_default();
    // Windows 11 still calls itself 10 there.
    let name = if build.parse::<u32>().is_ok_and(|build| build >= 22_000) { "Windows 11" } else { "Windows 10" };
    format!("{name} {} ({build})", read_machine_value("DisplayVersion").unwrap_or_default())
}

fn read_machine_value(name: &str) -> Option<String> {
    let mut text = [0u16; 128];
    let mut size = size_of_val(&text) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let text = &text[..(size as usize / 2).min(text.len())];
    Some(String::from_utf16_lossy(text).trim_end_matches('\0').to_string())
}

fn set_registry_value(subkey: &str, name: Option<&str>, value: &str) -> windows::core::Result<()> {
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()?;
    }
    let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let name = name.map(HSTRING::from);
    let name = name.as_ref().map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()));
    let result = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(&data)) };
    let _ = unsafe { RegCloseKey(key) };
    result.ok()
}

/// Makes Windows hand `scheme://...` links to this program. Per user, so no administrator rights.
pub fn register_url_scheme(scheme: &str, description: &str, exe: &Path) -> windows::core::Result<()> {
    let root = format!(r"Software\Classes\{scheme}");
    set_registry_value(&root, None, &format!("URL:{description}"))?;
    set_registry_value(&root, Some("URL Protocol"), "")?;
    set_registry_value(&format!(r"{root}\shell\open\command"), None, &format!("\"{}\" \"%1\"", exe.display()))
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Starts this program when this person signs in to Windows. Per user, as with the link above.
pub fn set_run_at_login(name: &str, exe: Option<&Path>) -> windows::core::Result<()> {
    match exe {
        Some(exe) => set_registry_value(RUN_KEY, Some(name), &format!("\"{}\"", exe.display())),
        // Already gone counts as done: the setting asked for it to be gone.
        None => {
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(name)) };
            Ok(())
        }
    }
}

/// For failures before any of our own UI exists.
pub fn show_error(title: &str, text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR);
    }
}

/// Held for the life of the app. Two hooks fighting over Caps Lock would break both.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// `None` when another instance already holds the name.
    pub fn acquire(name: &str) -> Option<Self> {
        let handle = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.ok()?;
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self(handle))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: a mutex handle may be held and closed from any thread.
unsafe impl Send for SingleInstance {}
unsafe impl Sync for SingleInstance {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn query(key: &str) -> String {
        let output = Command::new("reg").args(["query", key]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).to_string()
    }

    #[test]
    fn a_url_scheme_is_registered_for_this_user_with_the_program_quoted() {
        // Its own scheme, removed again: the real `yozma` entry is not touched.
        let scheme = format!("yozma-test-{}", std::process::id());
        let root = format!(r"HKCU\Software\Classes\{scheme}");
        let exe = Path::new(r"C:\Program Files\Yozma Test\yozma.exe");
        register_url_scheme(&scheme, "Yozma test", exe).unwrap();

        let top = query(&root);
        let command = query(&format!(r"{root}\shell\open\command"));
        let _ = Command::new("reg").args(["delete", &root, "/f"]).output();

        assert!(top.contains("URL:Yozma test"), "{top}");
        assert!(top.contains("URL Protocol"), "{top}");
        assert!(command.contains(r#""C:\Program Files\Yozma Test\yozma.exe" "%1""#), "{command}");
        assert!(query(&root).is_empty(), "cleaned up");
    }

    #[test]
    #[ignore = "only stands there, for the test below to end"]
    fn another_copy() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn other_copies_of_this_program_are_ended_and_nothing_else_is() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        let quiet = |command: &mut Command| command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut copy = quiet(Command::new(std::env::current_exe().unwrap()).args(["system::tests::another_copy", "--exact", "--ignored"]));
        let mut other = quiet(Command::new("ping").args(["-n", "30", "127.0.0.1"]));
        std::thread::sleep(Duration::from_millis(500));
        assert!(copy.try_wait().unwrap().is_none());
        end_other_copies();
        let began = Instant::now();
        while copy.try_wait().unwrap().is_none() {
            assert!(began.elapsed() < Duration::from_secs(5), "it still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(other.try_wait().unwrap().is_none(), "another program goes on");
        let _ = other.kill();
    }
}
