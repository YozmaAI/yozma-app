//! Decides whether text may be inserted into the current target, and how.
//! The rule that matters most: a refusal never loses the text, it only changes where it goes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusKind {
    /// A control that clearly accepts text.
    Editable,
    /// A password field. Dictated text must never go here.
    Password,
    /// The desktop, a read-only control, or nothing focused.
    NotEditable,
    /// The app answered but exposes no useful accessibility data, which is common.
    /// Paste is still the best guess.
    Unknown,
    /// No answer in time. It could be a password field in a busy app, so this is not `Unknown`.
    Undetermined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsertContext {
    /// The foreground window is still the one the session started in.
    pub same_window: bool,
    /// The target runs at a higher integrity level, so Windows would silently block input.
    pub target_elevated: bool,
    pub focus: FocusKind,
    /// The target is known to mishandle Ctrl+V, for example some terminals.
    pub prefers_typing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalReason {
    FocusChanged,
    TargetElevated,
    PasswordField,
    NotEditable,
    /// The target could not be checked, so inserting would not be provably safe.
    Uncertain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertDecision {
    Paste,
    Type,
    Refuse(RefusalReason),
}

pub fn decide(context: InsertContext) -> InsertDecision {
    // Order matters: a password field in a different window must report the focus change,
    // since the window the user was speaking to is the one they will go back to.
    if !context.same_window {
        return InsertDecision::Refuse(RefusalReason::FocusChanged);
    }
    if context.focus == FocusKind::Password {
        return InsertDecision::Refuse(RefusalReason::PasswordField);
    }
    if context.target_elevated {
        return InsertDecision::Refuse(RefusalReason::TargetElevated);
    }
    if context.focus == FocusKind::NotEditable {
        return InsertDecision::Refuse(RefusalReason::NotEditable);
    }
    if context.focus == FocusKind::Undetermined {
        return InsertDecision::Refuse(RefusalReason::Uncertain);
    }
    if context.prefers_typing { InsertDecision::Type } else { InsertDecision::Paste }
}

/// Terminals where Ctrl+V is unreliable or means something else.
const TYPE_INSTEAD_OF_PASTE: &[&str] = &["conhost.exe", "cmd.exe", "mintty.exe", "putty.exe", "kitty.exe"];

/// Any terminal on Linux goes by this name (`linux/target.rs`). On a Mac it is the Terminal, where ⌘V is
/// an ordinary paste.
const LINUX_TERMINAL: &str = "terminal.exe";

pub fn prefers_typing(process_name: &str) -> bool {
    let name = process_name.to_ascii_lowercase();
    TYPE_INSTEAD_OF_PASTE.contains(&name.as_str()) || (cfg!(target_os = "linux") && name == LINUX_TERMINAL)
}

/// Text as the Windows clipboard expects it: every line ends in CR LF. Notepad, older edit
/// controls and Office read a bare LF as nothing; a paste never presses Enter, so a chat that sends
/// on Enter gets the whole message, line breaks included.
pub fn for_clipboard(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.matches('\n').count());
    let mut previous = '\0';
    for ch in text.chars() {
        if ch == '\n' && previous != '\r' {
            out.push('\r');
        }
        out.push(ch);
        previous = ch;
    }
    out
}

/// Text for typing key by key, which happens in terminals: a typed line break is Enter there and
/// would run whatever came before it, so line breaks become spaces.
pub fn for_typing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' | '\u{2028}' | '\u{2029}' => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_carries_windows_line_ends_and_never_doubles_them() {
        assert_eq!(for_clipboard("Salom,\n\nRo'yxat:\n- Non"), "Salom,\r\n\r\nRo'yxat:\r\n- Non");
        assert_eq!(for_clipboard("bir\r\nikki"), "bir\r\nikki");
        assert_eq!(for_clipboard("bir qator"), "bir qator");
    }

    #[test]
    fn typing_never_presses_enter() {
        assert_eq!(for_typing("git status\ngit log"), "git status git log");
        assert_eq!(for_typing("a\r\n\r\nb "), "a b ");
        assert!(!for_typing("x\u{2028}y").contains(['\n', '\r']));
    }

    fn context() -> InsertContext {
        InsertContext { same_window: true, target_elevated: false, focus: FocusKind::Editable, prefers_typing: false }
    }

    #[test]
    fn ordinary_field_gets_a_paste() {
        assert_eq!(decide(context()), InsertDecision::Paste);
    }

    #[test]
    fn unknown_focus_still_pastes() {
        assert_eq!(decide(InsertContext { focus: FocusKind::Unknown, ..context() }), InsertDecision::Paste);
    }

    #[test]
    fn terminals_get_typed_input() {
        assert_eq!(decide(InsertContext { prefers_typing: true, ..context() }), InsertDecision::Type);
    }

    #[test]
    fn password_fields_are_always_refused() {
        for prefers_typing in [false, true] {
            assert_eq!(
                decide(InsertContext { focus: FocusKind::Password, prefers_typing, ..context() }),
                InsertDecision::Refuse(RefusalReason::PasswordField)
            );
        }
    }

    #[test]
    fn a_changed_window_is_refused_first() {
        assert_eq!(
            decide(InsertContext { same_window: false, focus: FocusKind::Password, target_elevated: true, ..context() }),
            InsertDecision::Refuse(RefusalReason::FocusChanged)
        );
    }

    #[test]
    fn elevated_targets_are_not_attempted() {
        assert_eq!(decide(InsertContext { target_elevated: true, ..context() }), InsertDecision::Refuse(RefusalReason::TargetElevated));
    }

    #[test]
    fn not_editable_is_refused() {
        assert_eq!(
            decide(InsertContext { focus: FocusKind::NotEditable, ..context() }),
            InsertDecision::Refuse(RefusalReason::NotEditable)
        );
    }

    #[test]
    fn silence_from_the_target_is_never_permission_to_insert() {
        for prefers_typing in [false, true] {
            assert_eq!(
                decide(InsertContext { focus: FocusKind::Undetermined, prefers_typing, ..context() }),
                InsertDecision::Refuse(RefusalReason::Uncertain)
            );
        }
    }

    #[test]
    fn terminal_names_match_case_insensitively() {
        assert!(prefers_typing("ConHost.EXE"));
        assert!(!prefers_typing("notepad.exe"));
    }
}
