//! The coding assistants open on this computer, Claude Code and Codex, and writing to one of them what the
//! person said. A terminal is written to directly and stays where it is (`terminal`); the Claude app has to
//! come to the front for a moment (`window`).
//!
//! What must never happen is that words land in another program, or are taken as the answer to a question
//! the assistant has asked. So both write only where they can see an empty line to write in, look again
//! before pressing Enter, and refuse everything else.

pub mod terminal;
pub mod window;

use std::collections::HashMap;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::BOOL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Claude,
    Codex,
}

/// How what was asked of it goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Finished,
    /// It has asked something and waits for the answer.
    Asks,
}

/// Why nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It has been closed.
    Gone,
    /// It has asked something and waits for the answer.
    Asks,
    /// The person has begun to write there.
    Busy,
    /// What is on its screen is not what it should be.
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Processes of the assistant in one terminal window, the last begun first: a window can have tabs.
    /// `title` is the window's, which is that of the tab in front.
    Terminal { processes: Vec<u32>, window: isize, title: String },
    /// The window of the Claude app.
    App { window: isize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub kind: Kind,
    pub place: Place,
}

/// What the assistants are called as programs.
fn kind_of(name: &str) -> Option<Kind> {
    match name.to_ascii_lowercase().as_str() {
        "claude.exe" => Some(Kind::Claude),
        "codex.exe" => Some(Kind::Codex),
        _ => None,
    }
}

/// The window of an app made with Electron, as Claude's is. No terminal of their own has one.
const APP_CLASS: &str = "Chrome_WidgetWin_1";
/// Everything someone starts from the desktop is a child of these, and their windows are nobody's terminal.
const NOBODYS: [&str; 4] = ["explorer.exe", "svchost.exe", "services.exe", "sihost.exe"];
/// A shell in a shell in an editor is about five.
const MOST_PARENTS: usize = 12;

#[derive(Debug, Clone, Default)]
struct Process {
    parent: u32,
    name: String,
}

#[derive(Debug, Clone, Default)]
struct Window {
    handle: isize,
    process: u32,
    class: String,
    title: String,
}

/// The assistants with a window on the screen, the last used first. Only looks at which programs run and
/// which windows they have, never at what is in them.
pub fn open() -> Vec<Open> {
    assistants(&processes(), &windows(), born)
}

/// `windows` are the front one first, which is the order they were last used in.
fn assistants(processes: &HashMap<u32, Process>, windows: &[Window], born: impl Fn(u32) -> u64) -> Vec<Open> {
    let mut found: Vec<(usize, Open)> = Vec::new();
    for (order, window) in windows.iter().enumerate() {
        let name = processes.get(&window.process).map(|process| process.name.as_str()).unwrap_or_default();
        if window.class == APP_CLASS && kind_of(name) == Some(Kind::Claude) {
            found.push((order, Open { kind: Kind::Claude, place: Place::App { window: window.handle } }));
        }
    }
    let mut running: Vec<(u64, u32, Kind)> =
        processes.iter().filter_map(|(id, process)| Some((born(*id), *id, kind_of(&process.name)?))).collect();
    running.sort_unstable_by(|one, other| other.0.cmp(&one.0).then(other.1.cmp(&one.1)));
    for (_, id, kind) in running {
        let Some(order) = window_of(id, processes, windows, &born) else { continue };
        let window = &windows[order];
        // Begun by the app itself, which is there already, or a part of it.
        let owner = processes.get(&window.process).map(|process| process.name.as_str()).unwrap_or_default();
        if window.class == APP_CLASS && kind_of(owner).is_some() {
            continue;
        }
        let known = found.iter_mut().find(|(at, open)| *at == order && open.kind == kind);
        if let Some((_, Open { place: Place::Terminal { processes, .. }, .. })) = known {
            processes.push(id);
        } else {
            found.push((
                order,
                Open { kind, place: Place::Terminal { processes: vec![id], window: window.handle, title: window.title.clone() } },
            ));
        }
    }
    found.sort_by_key(|(order, _)| *order);
    found.into_iter().map(|(_, open)| open).collect()
}

/// The window a program runs in: its own, or that of whatever it was started from.
fn window_of(id: u32, processes: &HashMap<u32, Process>, windows: &[Window], born: &impl Fn(u32) -> u64) -> Option<usize> {
    let mut at = id;
    for _ in 0..MOST_PARENTS {
        let process = processes.get(&at)?;
        if NOBODYS.contains(&process.name.to_ascii_lowercase().as_str()) {
            return None;
        }
        if let Some(order) = windows.iter().position(|window| window.process == at) {
            return Some(order);
        }
        // Windows gives the number of a program that has ended to another one: a parent is older.
        if process.parent == 0 || born(process.parent) > born(at) {
            return None;
        }
        at = process.parent;
    }
    None
}

fn processes() -> HashMap<u32, Process> {
    let mut all = HashMap::new();
    // SAFETY: the snapshot is closed below, and `entry` says its own size.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            all.insert(entry.th32ProcessID, Process { parent: entry.th32ParentProcessID, name: text(&entry.szExeFile) });
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    all
}

/// When a program was started, or 0 if Windows does not say.
fn born(id: u32) -> u64 {
    // SAFETY: the handle is closed below, and the times are plain numbers.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { return 0 };
        let (mut made, mut ended, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        let known = GetProcessTimes(process, &mut made, &mut ended, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(process);
        if known { u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime) } else { 0 }
    }
}

fn windows() -> Vec<Window> {
    unsafe extern "system" fn each(handle: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the enumeration.
        let list = unsafe { &mut *(list.0 as *mut Vec<Window>) };
        if unsafe { IsWindowVisible(handle) }.as_bool() {
            let mut process = 0;
            unsafe { GetWindowThreadProcessId(handle, Some(&mut process)) };
            let (mut class, mut title) = ([0u16; 128], [0u16; 512]);
            unsafe {
                GetClassNameW(handle, &mut class);
                GetWindowTextW(handle, &mut title);
            }
            let title = text(&title);
            // Without a title it is a shadow or a helper, not something a person uses.
            if !title.is_empty() {
                list.push(Window { handle: handle.0 as isize, process, class: text(&class), title });
            }
        }
        true.into()
    }
    let mut list: Vec<Window> = Vec::new();
    // SAFETY: the callback only runs while this call does.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|unit| *unit == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn processes(list: &[(u32, u32, &str)]) -> HashMap<u32, Process> {
        list.iter().map(|(id, parent, name)| (*id, Process { parent: *parent, name: (*name).into() })).collect()
    }

    fn window(handle: isize, process: u32, class: &str, title: &str) -> Window {
        Window { handle, process, class: class.into(), title: title.into() }
    }

    fn terminal(kind: Kind, processes: &[u32], title: &str) -> Open {
        Open { kind, place: Place::Terminal { processes: processes.to_vec(), window: 5, title: title.into() } }
    }

    /// Later numbers were started later.
    fn by_number(id: u32) -> u64 {
        u64::from(id)
    }

    #[test]
    fn a_terminal_is_found_through_the_shell_it_runs_in() {
        let running =
            processes(&[(1, 0, "explorer.exe"), (10, 1, "WindowsTerminal.exe"), (20, 10, "powershell.exe"), (30, 20, "claude.exe")]);
        let windows = [window(7, 1, "Progman", "Program Manager"), window(5, 10, "CASCADIA_HOSTING_WINDOW_CLASS", "yozma-app")];
        assert_eq!(assistants(&running, &windows, by_number), [terminal(Kind::Claude, &[30], "yozma-app")]);
    }

    #[test]
    fn the_window_used_last_comes_first() {
        let running = processes(&[(10, 0, "cmd.exe"), (11, 10, "claude.exe"), (20, 0, "cmd.exe"), (21, 20, "codex.exe")]);
        let codex_in_front = [window(2, 20, "ConsoleWindowClass", "codex"), window(1, 10, "ConsoleWindowClass", "claude")];
        let found = assistants(&running, &codex_in_front, by_number);
        assert_eq!(found.iter().map(|open| open.kind).collect::<Vec<_>>(), [Kind::Codex, Kind::Claude]);
        let claude_in_front = [codex_in_front[1].clone(), codex_in_front[0].clone()];
        let found = assistants(&running, &claude_in_front, by_number);
        assert_eq!(found.iter().map(|open| open.kind).collect::<Vec<_>>(), [Kind::Claude, Kind::Codex]);
    }

    #[test]
    fn tabs_of_one_window_are_one_place_with_the_newest_first() {
        let running = processes(&[
            (10, 0, "WindowsTerminal.exe"),
            (20, 10, "pwsh.exe"),
            (21, 20, "claude.exe"),
            (30, 10, "pwsh.exe"),
            (31, 30, "claude.exe"),
        ]);
        let windows = [window(5, 10, "CASCADIA_HOSTING_WINDOW_CLASS", "tests")];
        assert_eq!(assistants(&running, &windows, by_number), [terminal(Kind::Claude, &[31, 21], "tests")]);
    }

    #[test]
    fn the_app_is_one_place_whatever_it_has_started() {
        let running = processes(&[(10, 0, "Claude.exe"), (11, 10, "Claude.exe"), (12, 10, "claude.exe")]);
        let windows = [window(5, 10, APP_CLASS, "Yozma - Claude Code")];
        assert_eq!(assistants(&running, &windows, by_number), [Open { kind: Kind::Claude, place: Place::App { window: 5 } }]);
    }

    #[test]
    fn a_terminal_within_an_editor_counts_and_another_app_does_not() {
        let running = processes(&[
            (10, 0, "Code.exe"),
            (11, 10, "Code.exe"),
            (12, 11, "powershell.exe"),
            (13, 12, "codex.exe"),
            (50, 0, "chrome.exe"),
        ]);
        let windows = [window(9, 50, APP_CLASS, "Claude"), window(5, 10, APP_CLASS, "main.rs")];
        assert_eq!(assistants(&running, &windows, by_number), [terminal(Kind::Codex, &[13], "main.rs")]);
    }

    #[test]
    fn one_with_no_window_is_not_open() {
        // Started from the desktop with nothing to see, or by a program that has ended since.
        let running = processes(&[(1, 0, "explorer.exe"), (30, 1, "claude.exe"), (31, 900, "codex.exe"), (900, 0, "cmd.exe")]);
        let windows = [window(7, 1, "Progman", "Program Manager"), window(8, 900, "ConsoleWindowClass", "cmd")];
        assert_eq!(assistants(&running, &windows, by_number), [], "900 is younger than 31, so it is not its parent");
    }
}
