//! Which app has the focus, and what kind of thing inside it.

use crate::insert::FocusKind;
use crate::mac_ffi::{
    AXUIElementCopyAttributeValue, AXUIElementCreateSystemWide, AXUIElementSetMessagingTimeout, CFRelease, CFTypeRef, CfString,
    IsSecureEventInputEnabled, read_cf_string,
};
use objc2_app_kit::NSWorkspace;
use std::ffi::c_void;
use std::time::Duration;

pub struct ForegroundWindow {
    /// The app's process: on a Mac, focus is checked per app.
    pub hwnd: isize,
    pub process_name: String,
    pub minimized: bool,
    pub elevated: bool,
}

/// The core groups apps by their Windows file names, and the same names serve here.
fn known_name(app: &str) -> String {
    match app {
        "Microsoft Word" => "winword.exe".into(),
        "Microsoft Excel" => "excel.exe".into(),
        "Microsoft PowerPoint" => "powerpnt.exe".into(),
        "Microsoft Outlook" | "Mail" => "outlook.exe".into(),
        "Microsoft Teams" => "teams.exe".into(),
        "Google Chrome" => "chrome.exe".into(),
        "Microsoft Edge" => "msedge.exe".into(),
        "Safari" => "chrome.exe".into(),
        "Visual Studio Code" | "Code" => "code.exe".into(),
        other => format!("{}.exe", other.to_lowercase().replace(' ', "")),
    }
}

pub fn foreground_window() -> Option<ForegroundWindow> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let name = app.localizedName().map(|name| name.to_string()).unwrap_or_default();
    Some(ForegroundWindow { hwnd: app.processIdentifier() as isize, process_name: known_name(&name), minimized: false, elevated: false })
}

#[derive(Default)]
pub struct FocusInspector(());

fn copy_attribute(element: *mut c_void, name: &str) -> Option<CFTypeRef> {
    let name = CfString::new(name);
    let mut value: CFTypeRef = std::ptr::null();
    let status = unsafe { AXUIElementCopyAttributeValue(element, name.0, &mut value) };
    (status == 0 && !value.is_null()).then_some(value)
}

fn string_attribute(element: *mut c_void, name: &str) -> Option<String> {
    let value = copy_attribute(element, name)?;
    let text = read_cf_string(value);
    unsafe { CFRelease(value) };
    text
}

impl FocusInspector {
    /// Nothing on a Mac has to be woken up ahead of time.
    pub fn prewarm(&self) {}

    pub fn query(&mut self, deadline: Duration) -> FocusKind {
        if unsafe { IsSecureEventInputEnabled() } {
            return FocusKind::Password;
        }
        unsafe {
            let system = AXUIElementCreateSystemWide();
            if system.is_null() {
                return FocusKind::Unknown;
            }
            AXUIElementSetMessagingTimeout(system, deadline.as_secs_f32());
            let kind = match copy_attribute(system, "AXFocusedUIElement") {
                Some(focused) => {
                    let element = focused.cast_mut();
                    let role = string_attribute(element, "AXRole").unwrap_or_default();
                    let subrole = string_attribute(element, "AXSubrole").unwrap_or_default();
                    CFRelease(focused);
                    classify(&role, &subrole)
                }
                None => FocusKind::Unknown,
            };
            CFRelease(system.cast_const());
            kind
        }
    }
}

fn classify(role: &str, subrole: &str) -> FocusKind {
    if subrole == "AXSecureTextField" || role == "AXSecureTextField" {
        return FocusKind::Password;
    }
    match role {
        "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" => FocusKind::Editable,
        _ => FocusKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_field_is_known_by_either_name() {
        assert_eq!(classify("AXTextField", "AXSecureTextField"), FocusKind::Password);
        assert_eq!(classify("AXSecureTextField", ""), FocusKind::Password);
        assert_eq!(classify("AXTextArea", ""), FocusKind::Editable);
        assert_eq!(classify("AXButton", ""), FocusKind::Unknown);
    }

    #[test]
    fn apps_get_the_names_the_core_groups_them_by() {
        assert_eq!(known_name("Telegram"), "telegram.exe");
        assert_eq!(known_name("Microsoft Word"), "winword.exe");
        assert_eq!(known_name("Google Chrome"), "chrome.exe");
    }
}
