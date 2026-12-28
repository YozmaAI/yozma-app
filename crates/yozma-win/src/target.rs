//! Inspects the window text would be inserted into: who owns it, at what privilege level,
//! and what kind of control has focus. Only `read_focused_field` reads a control's contents, for
//! learning from corrections, and never a password box.

use crate::insert::FocusKind;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic,
};
use windows::core::{Interface, PWSTR};

/// Windows style bit marking a classic edit control as a password box.
const ES_PASSWORD: isize = 0x0020;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub hwnd: isize,
    /// Executable file name, or empty when the process cannot be opened.
    pub process_name: String,
    /// True when Windows would block our input to this window.
    pub elevated: bool,
    /// A minimized window can be foreground yet has no field to type into.
    pub minimized: bool,
}

fn integrity_level(process: HANDLE) -> windows::core::Result<u32> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token)? };
    let result = (|| {
        let mut needed = 0;
        let _ = unsafe { GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut needed) };
        let mut buffer = vec![0u8; needed as usize];
        unsafe {
            GetTokenInformation(token, TokenIntegrityLevel, Some(buffer.as_mut_ptr().cast()), needed, &mut needed)?;
        }
        // SAFETY: the call above filled the buffer with a TOKEN_MANDATORY_LABEL and its SID.
        let label = unsafe { &*(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL) };
        let sid = label.Label.Sid;
        // SAFETY: a mandatory label SID always has at least one sub-authority.
        let level = unsafe {
            let count = *GetSidSubAuthorityCount(sid);
            *GetSidSubAuthority(sid, u32::from(count) - 1)
        };
        Ok(level)
    })();
    let _ = unsafe { CloseHandle(token) };
    result
}

/// Empty when Windows does not say.
pub(crate) fn process_path(process: HANDLE) -> String {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_FORMAT(0), PWSTR(buffer.as_mut_ptr()), &mut length) };
    if ok.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..length as usize])
}

fn process_file_name(process: HANDLE) -> String {
    process_path(process).rsplit('\\').next().unwrap_or_default().to_string()
}

pub fn foreground_window() -> Option<ForegroundWindow> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    Some(describe_window(hwnd))
}

fn describe_window(hwnd: HWND) -> ForegroundWindow {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let own = integrity_level(unsafe { GetCurrentProcess() }).unwrap_or(0);

    let (process_name, elevated) = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(process) => {
            let name = process_file_name(process);
            // An unreadable token means it outranks us: treat it as blocked rather than fail silently.
            let elevated = integrity_level(process).map_or(true, |level| level > own);
            let _ = unsafe { CloseHandle(process) };
            (name, elevated)
        }
        // Denied outright: only higher-integrity processes refuse this query.
        Err(_) => (String::new(), true),
    };
    let minimized = unsafe { IsIconic(hwnd) }.as_bool();
    ForegroundWindow { hwnd: hwnd.0 as isize, process_name, elevated, minimized }
}

/// The text of the focused field, and what identifies the field, so a later read can tell it is
/// still the same one. Reads at most this many characters: a dictation's field, not a book.
const MAX_FIELD_CHARS: i32 = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldText {
    /// The foreground window, the field's own window and its control type.
    pub identity: (isize, isize, i32),
    pub text: String,
}

/// `None` for a password box, a field that cannot be read, or nothing focused. Call it from a
/// background thread: an app that is slow to answer UI Automation makes it slow.
pub fn read_focused_field() -> Option<FieldText> {
    if focused_win32_password_box() {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = automation.GetFocusedElement().ok()?;
        if element.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let identity = (
            GetForegroundWindow().0 as isize,
            element.CurrentNativeWindowHandle().ok().map_or(0, |hwnd| hwnd.0 as isize),
            element.CurrentControlType().ok()?.0,
        );
        let text = if let Ok(pattern) = element.GetCurrentPattern(UIA_TextPatternId)
            && let Ok(pattern) = pattern.cast::<IUIAutomationTextPattern>()
        {
            pattern.DocumentRange().ok()?.GetText(MAX_FIELD_CHARS).ok()?.to_string()
        } else {
            let pattern = element.GetCurrentPattern(UIA_ValuePatternId).ok()?.cast::<IUIAutomationValuePattern>().ok()?;
            pattern.CurrentValue().ok()?.to_string()
        };
        Some(FieldText { identity, text })
    }
}

/// Classic Win32 password boxes reveal themselves in the window style, with no COM
/// and no delay. This catches them even when an app is too busy to answer UI Automation.
fn focused_win32_password_box() -> bool {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_invalid() {
        return false;
    }
    let thread = unsafe { GetWindowThreadProcessId(foreground, None) };
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    if unsafe { GetGUIThreadInfo(thread, &mut info) }.is_err() || info.hwndFocus.is_invalid() {
        return false;
    }
    let mut class = [0u16; 128];
    let length = unsafe { GetClassNameW(info.hwndFocus, &mut class) };
    let class = String::from_utf16_lossy(&class[..length.max(0) as usize]).to_ascii_uppercase();
    // Style bits mean different things per class, so only trust them on edit controls.
    if !class.contains("EDIT") {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(info.hwndFocus, GWL_STYLE) };
    style & ES_PASSWORD != 0
}

fn classify_focus(automation: &IUIAutomation) -> windows::core::Result<FocusKind> {
    unsafe {
        let element = automation.GetFocusedElement()?;
        if element.CurrentIsPassword()?.as_bool() {
            return Ok(FocusKind::Password);
        }
        if let Ok(pattern) = element.GetCurrentPattern(UIA_ValuePatternId)
            && let Ok(value) = pattern.cast::<IUIAutomationValuePattern>()
            && value.CurrentIsReadOnly()?.as_bool()
        {
            return Ok(FocusKind::NotEditable);
        }
        let control_type = element.CurrentControlType()?;
        if control_type == UIA_EditControlTypeId || control_type == UIA_DocumentControlTypeId {
            return Ok(FocusKind::Editable);
        }
        // Panes and custom controls are how many real editors present themselves: stay unsure.
        Ok(FocusKind::Unknown)
    }
}

type Reply = Sender<FocusKind>;

fn spawn_worker() -> Sender<Reply> {
    let (requests, incoming) = mpsc::channel::<Reply>();
    std::thread::Builder::new()
        .name("yozma-uia".into())
        .spawn(move || {
            // Creating the automation object is the slow part, so it happens once, ahead of time.
            let automation = unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED)
                    .ok()
                    .and_then(|()| CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                    .ok()
            };
            while let Ok(reply) = incoming.recv() {
                let kind = automation.as_ref().map_or(FocusKind::Unknown, |automation| {
                    // An app that exposes no accessibility data answers with an error, not silence.
                    classify_focus(automation).unwrap_or(FocusKind::Unknown)
                });
                let _ = reply.send(kind);
            }
        })
        .expect("spawning the UI Automation thread");
    requests
}

/// Answers "what kind of control has focus?" within a deadline.
///
/// Create one at startup. UI Automation can hang on an unresponsive app, so a query that
/// misses its deadline abandons that worker and the next query starts a fresh one.
pub struct FocusInspector {
    worker: Sender<Reply>,
}

impl Default for FocusInspector {
    fn default() -> Self {
        Self { worker: spawn_worker() }
    }
}

impl FocusInspector {
    /// Asks without waiting. Calling this when a session starts lets browsers build their
    /// accessibility tree during the dictation instead of at the moment of insertion.
    pub fn prewarm(&self) {
        let (reply, _ignored) = mpsc::channel();
        let _ = self.worker.send(reply);
    }

    /// `FocusKind::Undetermined` means no answer arrived in time. Callers must not treat
    /// silence as permission: it could be a password field in a busy app.
    pub fn query(&mut self, deadline: Duration) -> FocusKind {
        if focused_win32_password_box() {
            return FocusKind::Password;
        }
        let (reply, answer) = mpsc::channel();
        if self.worker.send(reply).is_err() {
            self.worker = spawn_worker();
            return FocusKind::Undetermined;
        }
        match answer.recv_timeout(deadline) {
            Ok(kind) => kind,
            Err(_) => {
                self.worker = spawn_worker();
                FocusKind::Undetermined
            }
        }
    }
}
