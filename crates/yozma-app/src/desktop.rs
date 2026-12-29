//! The safety ladder on the real Windows desktop: every decision comes from
//! `yozma_win::insert::decide`, which can be tested without any of this.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, WIN32_ERROR};
use yozma_core::ports::{Cue, Desktop, InsertOutcome, Target, Touches};
use yozma_core::record::InsertMethod;
use yozma_core::{ErrorCode, Recovery};
use yozma_win::access::Typing;
use yozma_win::clipboard::{copy_selection, copy_text, paste_text};
use yozma_win::hook::HookControl;
use yozma_win::insert::{FocusKind, InsertContext, InsertDecision, RefusalReason, decide, for_typing, prefers_typing};
use yozma_win::sound::{self, Sound};
use yozma_win::system::{MIC_SETTINGS, SOUND_SETTINGS, open_uri};
use yozma_win::target::{FocusInspector, foreground_window};
use yozma_win::typing::{self, send_undo, type_unicode};

/// Long enough for a browser that was warmed up when the dictation began.
const FOCUS_DEADLINE: Duration = Duration::from_millis(400);

/// Whatever opens the Hub. Only the shell around the core knows how.
pub(crate) type HubOpener = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

pub struct WinDesktop {
    inspector: FocusInspector,
    control: Arc<HookControl>,
    open_hub: HubOpener,
    /// Set when the bar asks the Hub to show the plans. The Hub takes it once it is in front.
    wants_plans: Arc<AtomicBool>,
    learner: crate::learn::Learner,
    /// The setup's first sentence is being tried: its page shows the text by itself.
    first_try: Arc<AtomicBool>,
    #[cfg(windows)]
    talk: crate::talk::Talk,
}

impl WinDesktop {
    pub(crate) fn new(
        control: Arc<HookControl>,
        open_hub: HubOpener,
        wants_plans: Arc<AtomicBool>,
        learner: crate::learn::Learner,
        first_try: Arc<AtomicBool>,
    ) -> Self {
        Self {
            inspector: FocusInspector::default(),
            control,
            open_hub,
            wants_plans,
            learner,
            first_try,
            #[cfg(windows)]
            talk: crate::talk::Talk::default(),
        }
    }

    /// The same that the bar's button and Claude Code's signals reach.
    #[cfg(windows)]
    pub(crate) fn talks_through(mut self, talk: crate::talk::Talk) -> Self {
        self.talk = talk;
        self
    }

    fn open_hub(&self) {
        if let Some(open) = self.open_hub.lock().unwrap().as_ref() {
            open();
        }
    }
}

/// How the text gets to where it belongs once the window is the right one.
#[derive(Debug, PartialEq, Eq)]
enum Way {
    /// Pasted or typed, whichever suits the app.
    Put,
    /// Left on the clipboard for the person to paste.
    Copy,
    /// Yozma's own page takes it from the history.
    Page,
}

/// Unless macOS lets the keys reach every app they could be dropped, and the text with them: the
/// clipboard gets back what was on it a moment after a paste.
fn way(typing: Typing, trying_in_own_window: bool) -> Way {
    match typing {
        Typing::All => Way::Put,
        Typing::Chosen | Typing::No if trying_in_own_window => Way::Page,
        Typing::Chosen | Typing::No => Way::Copy,
    }
}

fn refusal_code(reason: RefusalReason) -> ErrorCode {
    match reason {
        RefusalReason::FocusChanged => ErrorCode::TargetFocusChanged,
        RefusalReason::TargetElevated => ErrorCode::TargetElevated,
        RefusalReason::PasswordField => ErrorCode::TargetPassword,
        RefusalReason::NotEditable => ErrorCode::TargetNotEditable,
        RefusalReason::Uncertain => ErrorCode::TargetUncertain,
    }
}

#[cfg(not(windows))]
fn clipboard_code(_error: &yozma_win::PlatformError) -> ErrorCode {
    ErrorCode::InsertFailed
}

#[cfg(windows)]
fn clipboard_code(error: &windows::core::Error) -> ErrorCode {
    if error.code() == WIN32_ERROR(ERROR_ACCESS_DENIED.0).to_hresult() {
        // Another program holds the clipboard open right now.
        ErrorCode::ClipboardBusy
    } else {
        ErrorCode::InsertFailed
    }
}

impl Desktop for WinDesktop {
    fn capture_target(&mut self) -> Option<Target> {
        // Lets a browser build its accessibility tree while the user is still speaking.
        self.inspector.prewarm();
        foreground_window().map(|window| Target { hwnd: window.hwnd, process_name: window.process_name })
    }

    fn insert(&mut self, target: Option<&Target>, text: &str) -> InsertOutcome {
        let Some(window) = foreground_window() else {
            return InsertOutcome::Refused(ErrorCode::TargetNotEditable);
        };
        let same_window = target.is_none_or(|target| target.hwnd == window.hwnd);
        let checking = Instant::now();
        let focus = if window.minimized {
            FocusKind::NotEditable
        } else if same_window {
            self.inspector.query(FOCUS_DEADLINE)
        } else {
            // A window we are going to refuse anyway is not worth waiting on.
            FocusKind::Unknown
        };
        log::info!(
            "insert check: same_window={same_window} elevated={} focus={focus:?} took={}ms",
            window.elevated,
            checking.elapsed().as_millis()
        );

        if same_window && focus != FocusKind::Password {
            // On a Mac a window is known by its app's process.
            let own = window.hwnd == std::process::id() as isize;
            match way(yozma_win::system::typing(), own && self.first_try.load(Ordering::SeqCst)) {
                Way::Put => {}
                Way::Page => return InsertOutcome::Inserted { method: InsertMethod::Page, at: Instant::now() },
                Way::Copy => {
                    return match copy_text(text) {
                        Ok(_) => InsertOutcome::Refused(ErrorCode::TypingNotAllowed),
                        Err(error) => InsertOutcome::Failed(clipboard_code(&error)),
                    };
                }
            }
        }

        let decision = decide(InsertContext {
            same_window,
            target_elevated: window.elevated,
            focus,
            prefers_typing: prefers_typing(&window.process_name),
        });
        match decision {
            InsertDecision::Paste => match paste_text(text) {
                Ok(at) => {
                    self.learner.inserted(text);
                    InsertOutcome::Inserted { method: InsertMethod::Paste, at }
                }
                Err(error) => {
                    log::warn!("paste failed: {error}");
                    InsertOutcome::Failed(clipboard_code(&error))
                }
            },
            InsertDecision::Type => match type_unicode(text) {
                Ok(()) => {
                    self.learner.inserted(text);
                    InsertOutcome::Inserted { method: InsertMethod::Type, at: Instant::now() }
                }
                Err(error) => {
                    log::warn!("typing failed: {error}");
                    InsertOutcome::Failed(ErrorCode::InsertFailed)
                }
            },
            InsertDecision::Refuse(reason) => InsertOutcome::Refused(refusal_code(reason)),
        }
    }

    fn copy(&mut self, text: &str) -> Result<(), ErrorCode> {
        copy_text(text).map_err(|error| {
            log::warn!("copy failed: {error}");
            ErrorCode::ClipboardBusy
        })
    }

    fn undo(&mut self, target: &Target, input_stamp: u64) -> bool {
        let same_window = foreground_window().is_some_and(|window| window.hwnd == target.hwnd);
        // Ctrl+Z after anything else the user did would undo their work, not ours.
        if !same_window || self.control.input_stamp() != input_stamp || yozma_win::system::typing() != Typing::All {
            return false;
        }
        send_undo().is_ok()
    }

    fn input_stamp(&self) -> u64 {
        self.control.input_stamp()
    }

    fn set_cancel_armed(&self, armed: bool) {
        self.control.set_cancel_armed(armed);
    }

    fn reset_gesture(&self) {
        self.control.reset_gesture();
    }

    fn latch_gesture(&self) {
        self.control.latch_gesture();
    }

    fn open_settings(&self, code: ErrorCode) {
        match code.recovery() {
            Recovery::OpenMicPrivacySettings => open_uri(MIC_SETTINGS),
            Recovery::OpenSoundSettings => open_uri(SOUND_SETTINGS),
            Recovery::SignIn => self.open_hub(),
            Recovery::ShowPlans => {
                self.wants_plans.store(true, Ordering::SeqCst);
                self.open_hub();
            }
            _ => {}
        }
    }

    fn selected_text(&mut self) -> Option<String> {
        copy_selection().unwrap_or_else(|error| {
            log::warn!("could not read the selection: {error}");
            None
        })
    }

    /// The same ladder as `insert`, with nothing left to chance: where that would still paste into a
    /// window it cannot be sure of, this leaves the words on the bar.
    fn writes_live(&mut self, target: &Target) -> bool {
        if !self.control.sees_touches() || yozma_win::system::typing() != Typing::All {
            return false;
        }
        let Some(window) = foreground_window().filter(|window| window.hwnd == target.hwnd) else { return false };
        if window.minimized || window.elevated {
            return false;
        }
        self.control.watch_clicks(true);
        matches!(self.inspector.query(FOCUS_DEADLINE), FocusKind::Editable | FocusKind::Unknown)
    }

    fn touches(&mut self) -> Touches {
        let (keys, clicks) = self.control.touches();
        Touches { keys, clicks }
    }

    fn revise(&mut self, target: &Target, remove: usize, add: &str) -> bool {
        if foreground_window().is_none_or(|window| window.hwnd != target.hwnd) {
            return false;
        }
        let done = if prefers_typing(&target.process_name) {
            typing::revise(remove, &for_typing(add)).map_err(|error| error.to_string())
        } else if add.contains('\n') && !cfg!(target_os = "linux") {
            // Typed, a line break would be Enter, which sends a message in many a chat.
            typing::revise(remove, "").and_then(|()| paste_text(add).map(|_| ())).map_err(|error| error.to_string())
        } else {
            typing::revise(remove, add).map_err(|error| error.to_string())
        };
        done.inspect_err(|error| log::warn!("writing in place failed: {error}")).is_ok()
    }

    fn live_rests(&mut self, text: Option<&str>) {
        typing::revising_over();
        if let Some(text) = text {
            self.learner.inserted(text);
        }
    }

    fn live_over(&mut self) {
        typing::revising_over();
        self.control.watch_clicks(false);
    }

    #[cfg(windows)]
    fn find_assistants(&mut self, found: Box<dyn FnOnce(Vec<yozma_core::Assistant>) + Send>) {
        self.talk.find(found);
    }

    #[cfg(windows)]
    fn tell(&mut self, to: yozma_core::Assistant, text: &str) -> Result<(), ErrorCode> {
        self.talk.tell(to, text)
    }

    fn play_cue(&self, cue: Cue) {
        sound::play(match cue {
            Cue::Start => Sound::Start,
            Cue::Stop => Sound::Stop,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_only_put_in_where_every_app_takes_it() {
        for trying in [false, true] {
            assert_eq!(way(Typing::All, trying), Way::Put);
        }
        assert_eq!(way(Typing::Chosen, false), Way::Copy, "a paste would be dropped and the text lost");
        assert_eq!(way(Typing::No, false), Way::Copy);
    }

    #[test]
    fn the_first_sentence_is_shown_by_the_page_and_needs_no_permission() {
        assert_eq!(way(Typing::No, true), Way::Page);
        assert_eq!(way(Typing::Chosen, true), Way::Page);
    }
}
