//! Writes to Claude Code in the Claude app. The app has no way in for other programs, so its window comes
//! to the front, the words are pasted into its one field and sent, and the window that was in front before
//! comes back.

use super::Refusal;
use crate::typing::tap_key;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern, TreeScope_Subtree,
    UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_NamePropertyId, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindow, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::Interface;

/// The app describes itself to others only once it is asked, and that takes a moment the first time.
const DESCRIBED_WITHIN: Duration = Duration::from_millis(1_500);
/// While the person has begun to speak: the bar waits for the answer to say who listens.
const TOLD_WITHIN: Duration = Duration::from_millis(400);
const IN_FRONT_WITHIN: Duration = Duration::from_millis(600);
const FOCUSED_WITHIN: Duration = Duration::from_millis(600);
const PASTED_WITHIN: Duration = Duration::from_millis(1_500);
const SENT_WITHIN: Duration = Duration::from_millis(2_000);
const LOOK_EVERY: Duration = Duration::from_millis(25);
/// More than anyone says at once.
const MAX_FIELD_CHARS: i32 = 50_000;

const ENTER: u32 = 13;
/// Unassigned, so nothing reacts to it. Windows lets a program bring a window forward right after it has
/// pressed a key.
const NO_KEY: u32 = 0xE8;

/// Claude Code's own pages, not a chat, which is not what is being talked to.
fn is_code_address(address: &str) -> bool {
    let Some(path) = address.strip_prefix("https://claude.ai/") else { return false };
    ["epitaxy", "code"].iter().any(|page| path.strip_prefix(page).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#'])))
}

/// The buttons of a question whether something is allowed.
fn is_answer(button: &str) -> bool {
    let button = button.trim().to_lowercase();
    [
        "allow once",
        "allow for",
        "allow always",
        "always allow",
        "deny",
        "don't allow",
        "разрешить",
        "всегда разрешать",
        "запретить",
        "отклонить",
    ]
    .iter()
    .any(|answer| button.starts_with(answer))
        || ["allow", "reject", "approve"].contains(&button.as_str())
}

/// As it is compared: an empty field has an invisible sign in it, and lines may be broken anywhere.
fn plain(text: &str) -> String {
    text.replace(['\u{feff}', '\u{200b}'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Page {
    automation: IUIAutomation,
    root: IUIAutomationElement,
}

struct Seen {
    is_code: bool,
    asks: bool,
    fields: Vec<IUIAutomationElement>,
}

impl Page {
    fn of(window: HWND) -> windows::core::Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root = automation.ElementFromHandle(window)?;
            Ok(Self { automation, root })
        }
    }

    fn all(&self, kind: UIA_CONTROLTYPE_ID) -> windows::core::Result<Vec<IUIAutomationElement>> {
        unsafe {
            let wanted = self.automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?;
            let request = self.automation.CreateCacheRequest()?;
            request.AddProperty(UIA_NamePropertyId)?;
            let found = self.root.FindAllBuildCache(TreeScope_Subtree, &wanted, &request)?;
            (0..found.Length()?).map(|index| found.GetElement(index)).collect()
        }
    }

    fn addresses(&self) -> windows::core::Result<Vec<String>> {
        let address = |page: &IUIAutomationElement| unsafe {
            page.GetCurrentPattern(UIA_ValuePatternId)?.cast::<IUIAutomationValuePattern>()?.CurrentValue().map(|value| value.to_string())
        };
        Ok(self.all(UIA_DocumentControlTypeId)?.iter().filter_map(|page| address(page).ok()).collect())
    }

    fn look(&self, is_ours: impl Fn(&str) -> bool) -> windows::core::Result<Seen> {
        let is_code = self.addresses()?.iter().any(|address| is_ours(address));
        let asks = self
            .all(UIA_ButtonControlTypeId)?
            .iter()
            .any(|button| unsafe { button.CachedName() }.is_ok_and(|name| is_answer(&name.to_string())));
        let fields = self
            .all(UIA_EditControlTypeId)?
            .into_iter()
            .filter(|field| unsafe {
                field.CurrentClassName().is_ok_and(|class| class.to_string().contains("ProseMirror"))
                    && field.CurrentIsEnabled().is_ok_and(|enabled| enabled.as_bool())
            })
            .collect();
        Ok(Seen { is_code, asks, fields })
    }
}

fn text_of(field: &IUIAutomationElement) -> windows::core::Result<String> {
    unsafe {
        let text = field.GetCurrentPattern(UIA_TextPatternId)?.cast::<IUIAutomationTextPattern>()?;
        Ok(plain(&text.DocumentRange()?.GetText(MAX_FIELD_CHARS)?.to_string()))
    }
}

fn is_focused(field: &IUIAutomationElement) -> bool {
    unsafe { field.CurrentHasKeyboardFocus() }.is_ok_and(|focused| focused.as_bool())
}

fn wait(within: Duration, mut until: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if until() {
            return true;
        }
        if started.elapsed() >= within {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

fn is_in_front(window: HWND) -> bool {
    unsafe { GetForegroundWindow() == window }
}

fn bring_forward(window: HWND) -> bool {
    if is_in_front(window) {
        return true;
    }
    for _ in 0..3 {
        let _ = tap_key(NO_KEY);
        let _ = unsafe { SetForegroundWindow(window) };
        if wait(IN_FRONT_WITHIN / 3, || is_in_front(window)) {
            return true;
        }
    }
    false
}

/// Whether the person is looking at it now.
pub fn is_looked_at(window: isize) -> bool {
    is_in_front(HWND(window as *mut _))
}

/// Brings an assistant's window to the front, whichever kind it is.
pub fn show(window: isize) {
    let window = HWND(window as *mut _);
    if unsafe { IsIconic(window) }.as_bool() {
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
    }
    bring_forward(window);
}

/// Has the app begin to describe itself, so that it is ready once the person has finished speaking. Says
/// whether it shows Claude Code now: a chat is not to be written to. `None` if it does not tell, as when its
/// window is all covered by others; it is asked again once it is in front.
pub fn shows_code(window: isize) -> Option<bool> {
    let window = HWND(window as *mut _);
    let page = Page::of(window).ok()?;
    let mut shown = None;
    wait(TOLD_WITHIN, || {
        let addresses = page.addresses().unwrap_or_default();
        // The frame around the page has an address of its own.
        shown = addresses.iter().any(|address| address.starts_with("https://")).then(|| addresses.iter().any(|one| is_code_address(one)));
        shown.is_some()
    });
    shown
}

/// What a trial wants to know of the app without touching it. None of anyone's words.
#[doc(hidden)]
pub fn describe(window: isize) -> String {
    let look = Page::of(HWND(window as *mut _)).and_then(|page| page.look(is_code_address));
    match look {
        Ok(seen) => {
            let fields: Vec<_> =
                seen.fields.iter().map(|field| (text_of(field).map(|text| text.is_empty()).ok(), is_focused(field))).collect();
            format!("code page {}, asks {}, fields (empty, focused) {fields:?}", seen.is_code, seen.asks)
        }
        Err(error) => format!("does not tell: {error}"),
    }
}

/// Writes to Claude Code in the app and sends it.
pub fn tell(window: isize, text: &str) -> Result<(), Refusal> {
    tell_page(window, text, is_code_address)
}

/// The same for whichever page `is_ours` knows by its address: only a trial has another one.
#[doc(hidden)]
pub fn tell_page(window: isize, text: &str, is_ours: fn(&str) -> bool) -> Result<(), Refusal> {
    let window = HWND(window as *mut _);
    if text.trim().is_empty() {
        return Err(Refusal::Unsure);
    }
    if !unsafe { IsWindow(Some(window)) }.as_bool() {
        return Err(Refusal::Gone);
    }
    let page = Page::of(window).map_err(|_| Refusal::Unsure)?;
    let before = unsafe { GetForegroundWindow() };
    let was_minimized = unsafe { IsIconic(window) }.as_bool();
    // Nothing is touched while it asks something.
    if page.look(is_ours).is_ok_and(|seen| seen.asks) {
        return Err(Refusal::Asks);
    }
    if was_minimized {
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
    }
    let told = if bring_forward(window) { write(&page, window, text, is_ours) } else { Err(Refusal::Unsure) };
    if was_minimized {
        let _ = unsafe { ShowWindow(window, SW_MINIMIZE) };
    }
    // Unless the person has gone elsewhere by themselves.
    if before != window && !before.is_invalid() && (was_minimized || is_in_front(window)) {
        bring_forward(before);
    }
    told
}

fn write(page: &Page, window: HWND, text: &str, is_ours: fn(&str) -> bool) -> Result<(), Refusal> {
    let mut seen = None;
    wait(DESCRIBED_WITHIN, || {
        seen = page.look(is_ours).ok().filter(|seen| seen.is_code && !seen.fields.is_empty());
        seen.is_some()
    });
    let seen = seen.ok_or(Refusal::Unsure)?;
    if seen.asks {
        return Err(Refusal::Asks);
    }
    // With two conversations side by side, the one the person was in last has the focus again.
    let field = match seen.fields.as_slice() {
        [only] => only,
        several => several.iter().find(|field| is_focused(field)).ok_or(Refusal::Unsure)?,
    };
    if !text_of(field).map_err(|_| Refusal::Unsure)?.is_empty() {
        return Err(Refusal::Busy);
    }
    let _ = unsafe { field.SetFocus() };
    let ready = || is_in_front(window) && is_focused(field);
    if !wait(FOCUSED_WITHIN, ready) {
        return Err(Refusal::Unsure);
    }
    crate::clipboard::paste_text(text).map_err(|_| Refusal::Unsure)?;
    let wanted = plain(text);
    let has_it = || text_of(field).is_ok_and(|there| there == wanted);
    if !wait(PASTED_WITHIN, has_it) {
        return Err(Refusal::Unsure);
    }
    // Looked at once more: a question that came up meanwhile must not be answered by Enter.
    if !page.look(is_ours).is_ok_and(|seen| seen.is_code && !seen.asks) {
        return Err(Refusal::Asks);
    }
    if !(ready() && has_it()) {
        return Err(Refusal::Unsure);
    }
    tap_key(ENTER).map_err(|_| Refusal::Unsure)?;
    if wait(SENT_WITHIN, || !has_it()) { Ok(()) } else { Err(Refusal::Busy) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_claude_code_is_written_to_and_never_a_chat() {
        assert!(is_code_address("https://claude.ai/epitaxy/local_1f0c"));
        assert!(is_code_address("https://claude.ai/code/session_01"));
        assert!(is_code_address("https://claude.ai/epitaxy?new"));
        for other in [
            "https://claude.ai/chat/1f0c",
            "https://claude.ai/new",
            "https://claude.ai/codex",
            "https://claude.ai.example.com/code/1",
            "claude-ui://bundle/main_window/index.html",
            "",
        ] {
            assert!(!is_code_address(other), "{other}");
        }
    }

    #[test]
    fn a_question_is_known_by_its_buttons() {
        for answer in ["Allow once", "Always allow for this project", "Deny", "Allow", "Разрешить один раз"] {
            assert!(is_answer(answer), "{answer}");
        }
        for other in ["Approve apps from phone", "Copy", "Fork from here", "Allowlist fix", "Stop", ""] {
            assert!(!is_answer(other), "{other}");
        }
    }

    #[test]
    fn an_empty_field_is_empty_whatever_sign_it_has() {
        assert_eq!(plain("\u{feff}\n"), "");
        assert_eq!(plain("Testlarni\nyurit \u{200b}"), "Testlarni yurit");
    }
}
