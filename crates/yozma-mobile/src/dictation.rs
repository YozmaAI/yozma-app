//! The desktop's dictation engine, with the phone standing in for the keyboard hook, the bar,
//! the microphone and the insertion ladder. Kotlin implements [`Screen`] and [`Microphone`]; the
//! engine decides everything else exactly as it does on Windows.

use std::sync::{Arc, Mutex};
use std::time::Instant;
use yozma_core::errors::{ErrorCode, Locale};
use yozma_core::ports::{AudioCapture, AudioEvent, AudioEvents, AudioSource, BarSink, BarView, Cue, Desktop, InsertOutcome, Target};
use yozma_core::record::InsertMethod;
use yozma_core::strings::{Label, notice_text};

/// The text field a dictation belongs to.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FieldTarget {
    pub package_name: String,
    pub window_id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FieldProblem {
    Password,
    NotEditable,
    /// The person has moved to another app or field since the dictation began.
    FocusChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InsertResult {
    /// `pasted` when it went through the clipboard rather than straight into the field.
    Inserted {
        pasted: bool,
    },
    /// A safety check said no; nothing was attempted.
    Refused {
        problem: FieldProblem,
    },
    Failed,
}

/// What the floating button should look like. Every text is already in the person's language.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum BubbleState {
    Idle,
    Listening {
        hands_free: bool,
        warning: Option<String>,
    },
    Processing,
    /// Text landed; `undo` labels the button that takes it back for a few seconds.
    Inserted {
        undo: String,
    },
    /// Cancelled; `restore` labels the button that brings the dictation back.
    Cancelled {
        restore: String,
    },
    /// The text could not go in, but it is safe.
    TextReady {
        message: String,
    },
    Failed {
        message: String,
        can_retry: bool,
    },
    Notice {
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BubbleAction {
    /// A tap on the idle button.
    Start,
    /// The check mark while listening.
    Finish,
    /// The cross while listening.
    Cancel,
    Undo,
    /// Brings back a dictation cancelled a moment ago.
    Restore,
    Retry,
    Copy,
    Dismiss,
    /// Push-to-talk: the button is held down.
    HoldStart,
    /// Push-to-talk: the button is let go.
    HoldEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MicProblem {
    Denied,
    Busy,
    /// Opened, but Android hands over only silence: another app has the microphone, or the
    /// system took it from a background app.
    Silenced,
}

/// The accessibility service and the overlay, as the engine sees them.
#[uniffi::export(callback_interface)]
pub trait Screen: Send + Sync {
    fn capture_target(&self) -> Option<FieldTarget>;
    /// `None` means wherever focus is now, used only when the person asks for the last text again.
    fn insert(&self, target: Option<FieldTarget>, text: String) -> InsertResult;
    fn copy(&self, text: String) -> bool;
    /// Takes back the last insertion, but only if the field still holds exactly what it left there.
    fn undo(&self, target: FieldTarget) -> bool;
    fn show(&self, state: BubbleState);
    /// 0..1, about ten times a second while listening.
    fn level(&self, level: f32);
    /// The words heard so far, while listening, on a plan that has live text. Only a preview: the
    /// text that goes in comes later, through `insert`. Empty clears it.
    fn live(&self, text: String);
    /// A short vibration: `start` when listening begins, otherwise when the microphone closes.
    fn cue(&self, start: bool);
    /// Opens the app where `reason` (an error code) can be dealt with.
    fn open_app(&self, reason: String);
    /// What the field holds now, to learn from a fix. `None` once focus has left that field, or
    /// for a password box.
    fn read_field(&self, target: FieldTarget) -> Option<String>;
}

/// Kotlin opens `AudioRecord` on `open` and hands chunks to `Yozma::push_audio` until `close`.
#[uniffi::export(callback_interface)]
pub trait Microphone: Send + Sync {
    fn open(&self);
    fn close(&self);
}

/// Where audio chunks go while a capture is open. Empty between dictations, so a late chunk
/// from Kotlin lands nowhere.
pub(crate) type AudioSlot = Arc<Mutex<Option<AudioEvents>>>;

pub(crate) struct PhoneMic {
    pub mic: Arc<dyn Microphone>,
    pub slot: AudioSlot,
}

struct PhoneCapture {
    mic: Arc<dyn Microphone>,
    slot: AudioSlot,
}

impl AudioCapture for PhoneCapture {}

impl Drop for PhoneCapture {
    fn drop(&mut self) {
        *self.slot.lock().unwrap() = None;
        self.mic.close();
    }
}

impl AudioSource for PhoneMic {
    fn start(&mut self, events: AudioEvents) -> Box<dyn AudioCapture> {
        *self.slot.lock().unwrap() = Some(events);
        self.mic.open();
        Box::new(PhoneCapture { mic: self.mic.clone(), slot: self.slot.clone() })
    }
}

pub(crate) fn deliver(slot: &AudioSlot, event: AudioEvent) {
    let events = slot.lock().unwrap().clone();
    if let Some(events) = events {
        events(event);
    }
}

pub(crate) fn mic_code(problem: MicProblem) -> ErrorCode {
    match problem {
        MicProblem::Denied => ErrorCode::MicDeniedGlobal,
        MicProblem::Busy => ErrorCode::MicBusy,
        MicProblem::Silenced => ErrorCode::MicSilent,
    }
}

fn to_target(field: FieldTarget) -> Target {
    Target { hwnd: field.window_id as isize, process_name: field.package_name }
}

fn to_field(target: &Target) -> FieldTarget {
    FieldTarget { package_name: target.process_name.clone(), window_id: target.hwnd as i64 }
}

pub(crate) struct PhoneDesktop {
    pub screen: Arc<dyn Screen>,
    pub learner: crate::learn::Learner,
}

impl Desktop for PhoneDesktop {
    fn capture_target(&mut self) -> Option<Target> {
        self.screen.capture_target().map(to_target)
    }

    fn insert(&mut self, target: Option<&Target>, text: &str) -> InsertOutcome {
        match self.screen.insert(target.map(to_field), text.to_string()) {
            InsertResult::Inserted { pasted } => {
                if let Some(target) = target {
                    self.learner.inserted(to_field(target), text);
                }
                InsertOutcome::Inserted { method: if pasted { InsertMethod::Paste } else { InsertMethod::Type }, at: Instant::now() }
            }
            InsertResult::Refused { problem } => InsertOutcome::Refused(match problem {
                FieldProblem::Password => ErrorCode::TargetPassword,
                FieldProblem::NotEditable => ErrorCode::TargetNotEditable,
                FieldProblem::FocusChanged => ErrorCode::TargetFocusChanged,
            }),
            InsertResult::Failed => InsertOutcome::Failed(ErrorCode::InsertFailed),
        }
    }

    fn copy(&mut self, text: &str) -> Result<(), ErrorCode> {
        if self.screen.copy(text.to_string()) { Ok(()) } else { Err(ErrorCode::ClipboardBusy) }
    }

    fn undo(&mut self, target: &Target, _input_stamp: u64) -> bool {
        // Android shows no keystrokes; the screen compares the field with what was inserted instead.
        self.screen.undo(to_field(target))
    }

    fn input_stamp(&self) -> u64 {
        0
    }

    fn set_cancel_armed(&self, _armed: bool) {}

    fn reset_gesture(&self) {}

    fn open_settings(&self, code: ErrorCode) {
        self.screen.open_app(code.as_str().to_string());
    }

    fn play_cue(&self, cue: Cue) {
        self.screen.cue(matches!(cue, Cue::Start));
    }
}

pub(crate) struct PhoneBubble {
    pub screen: Arc<dyn Screen>,
    pub locale: Arc<Mutex<Locale>>,
    /// The last view shown, for the learner to know when the bubble is quiet.
    pub view: Arc<Mutex<BarView>>,
}

impl PhoneBubble {
    fn state(&self, view: BarView) -> BubbleState {
        let locale = *self.locale.lock().unwrap();
        let message = |code: ErrorCode| code.message(locale).text.to_string();
        match view {
            BarView::Idle => BubbleState::Idle,
            BarView::Listening { hands_free, warning } => BubbleState::Listening { hands_free, warning: warning.map(message) },
            // The second never comes on a phone.
            BarView::Processing | BarView::Telling { .. } => BubbleState::Processing,
            BarView::Inserted { .. } => BubbleState::Inserted { undo: Label::Undo.text(locale).to_string() },
            BarView::Cancelled => BubbleState::Cancelled { restore: Label::Restore.text(locale).to_string() },
            BarView::TextReady { code } => BubbleState::TextReady { message: message(code) },
            BarView::Failed { code, can_retry } => BubbleState::Failed { message: message(code), can_retry },
            BarView::Notice(notice) => BubbleState::Notice { message: notice_text(notice, locale).to_string() },
        }
    }
}

impl BarSink for PhoneBubble {
    fn show(&self, view: BarView) {
        *self.view.lock().unwrap() = view;
        self.screen.show(self.state(view));
    }

    fn level(&self, level: f32) {
        self.screen.level(level);
    }

    fn live(&self, text: &str) {
        self.screen.live(text.to_string());
    }

    fn set_locale(&self, locale: Locale) {
        *self.locale.lock().unwrap() = locale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct CountingMic {
        opened: AtomicUsize,
        closed: AtomicUsize,
    }

    impl Microphone for CountingMic {
        fn open(&self) {
            self.opened.fetch_add(1, Ordering::SeqCst);
        }
        fn close(&self) {
            self.closed.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn audio_flows_only_while_a_capture_is_open() {
        let mic = Arc::new(CountingMic::default());
        let slot: AudioSlot = Arc::default();
        let mut source = PhoneMic { mic: mic.clone(), slot: slot.clone() };
        let heard = Arc::new(AtomicUsize::new(0));
        let counter = heard.clone();
        let capture = source.start(Arc::new(move |_event| {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(mic.opened.load(Ordering::SeqCst), 1);
        deliver(&slot, AudioEvent::Chunk(vec![1, 2, 3].into_boxed_slice()));
        drop(capture);
        assert_eq!(mic.closed.load(Ordering::SeqCst), 1);
        // A chunk Kotlin was still holding when the capture closed goes nowhere.
        deliver(&slot, AudioEvent::Chunk(vec![4].into_boxed_slice()));
        assert_eq!(heard.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn targets_survive_the_round_trip() {
        let field = FieldTarget { package_name: "org.telegram.messenger".into(), window_id: 42 };
        assert_eq!(to_field(&to_target(field.clone())), field);
    }
}
