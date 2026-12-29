//! The engine's view of the outside world. Each trait has a real implementation in its own
//! crate and a fake in `crate::fake`.

use crate::assistant::{Assistant, Turn};
use crate::errors::ErrorCode;
use crate::record::{InsertMethod, SessionRecord};
use crate::settings::{BarPosition, Settings, SttMode};
use crate::transforms::Transform;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;
use yozma_text::{DictionaryEntry, Snippet};

// ---- Audio ------------------------------------------------------------------------------

#[derive(Debug)]
pub enum AudioEvent {
    /// The device is capturing. Whatever the user says from now on is kept.
    Opened,
    Chunk(Box<[i16]>),
    Failed(ErrorCode),
}

pub type AudioEvents = Arc<dyn Fn(AudioEvent) + Send + Sync>;

/// Dropping a capture closes the device immediately.
pub trait AudioCapture: Send {}

pub trait AudioSource: Send {
    /// Must not block: opening a device can take a while, and audio events report the outcome.
    fn start(&mut self, events: AudioEvents) -> Box<dyn AudioCapture>;
}

// ---- Speech to text ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SttRequest {
    pub language_hints: Vec<String>,
    /// Terms worth biasing the model towards. Passed along to the model, never kept.
    pub vocabulary: Vec<String>,
    /// How some of those terms were misheard before, so the model can map a mishearing to the term.
    pub heard_as: Vec<(String, Vec<String>)>,
    pub mode: SttMode,
    /// The broad kind of app the text goes to (`record::app_category`), never the program itself.
    pub app: Option<&'static str>,
    /// Punctuation formality (`TextStyle::as_str`), on every plan. `None` asks for nothing.
    pub style: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttFailure {
    pub code: ErrorCode,
    /// Whether the audio could reasonably succeed through a different route.
    /// No use trying when the whole internet is down or the quota is gone.
    pub try_fallback: bool,
    /// For the log. Must never contain the key, a token or any transcript.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SttEvent {
    /// The provider accepts audio without further queueing.
    Ready,
    Final(String),
    Failed(SttFailure),
    /// The text of the audio dealt with so far in a long dictation, so that it survives a crash.
    Progress(String),
    /// A long dictation could not go on: what is done, and the audio still without text.
    /// A `Failed` follows, and a retry sends only the rest.
    Kept {
        text: String,
        unsent: Vec<i16>,
    },
    /// What has been heard so far while the person is still speaking. It may still change: what is
    /// written of it (`live`) is put right by the `Final` that follows, which is what counts.
    Live(String),
}

pub type SttEvents = Arc<dyn Fn(SttEvent) + Send + Sync>;

/// Audio may be pushed before `Ready`: implementations hold it until they can send it,
/// because connecting takes over a second and nothing the user said may be lost.
/// Dropping a session abandons it.
pub trait SttSession: Send {
    fn push(&mut self, samples: &[i16]);
    /// No more audio is coming; the final transcript is now due.
    fn finish(&mut self);
    /// From here on the session keeps what it still needs, and the engine may wipe its own copy.
    fn owns_audio(&self) -> bool {
        false
    }
}

/// What the account's plan allows, as the backend last said. Starts as Free.
#[derive(Debug)]
pub struct PlanLimits {
    max_recording_ms: AtomicU64,
    clarion_first: AtomicBool,
    /// Plus, Pro or Custom: edits by a model (transforms, the own style) are theirs.
    paid: AtomicBool,
    /// The backend wants Uzbek as files from the start: its own model reads files only.
    file_first: AtomicBool,
    /// The plan shows the words while they are spoken (Plus and up).
    live_text: AtomicBool,
    /// The plan has the more accurate cloud model (Plus and up).
    cloud_speech: AtomicBool,
    /// The person chose the cloud model in the settings. Kept here, beside the plan, because the
    /// speech routes are built once and ask before each dictation.
    cloud_chosen: AtomicBool,
    /// This build hears on the device itself, so the cloud model hears only when chosen.
    device_model: AtomicBool,
}

impl Default for PlanLimits {
    fn default() -> Self {
        Self {
            max_recording_ms: AtomicU64::new(5 * 60 * 1_000),
            clarion_first: AtomicBool::new(false),
            paid: AtomicBool::new(false),
            file_first: AtomicBool::new(false),
            live_text: AtomicBool::new(false),
            cloud_speech: AtomicBool::new(false),
            cloud_chosen: AtomicBool::new(false),
            device_model: AtomicBool::new(false),
        }
    }
}

impl PlanLimits {
    pub fn set(&self, max_seconds: u64, clarion_first: bool) {
        self.max_recording_ms.store(max_seconds * 1_000, Ordering::Relaxed);
        self.clarion_first.store(clarion_first, Ordering::Relaxed);
    }

    pub fn set_paid(&self, paid: bool) {
        self.paid.store(paid, Ordering::Relaxed);
    }

    pub fn paid(&self) -> bool {
        self.paid.load(Ordering::Relaxed)
    }

    pub fn max_recording_ms(&self) -> u64 {
        self.max_recording_ms.load(Ordering::Relaxed)
    }

    pub fn clarion_first(&self) -> bool {
        self.clarion_first.load(Ordering::Relaxed)
    }

    pub fn set_file_first(&self, file_first: bool) {
        self.file_first.store(file_first, Ordering::Relaxed);
    }

    pub fn file_first(&self) -> bool {
        self.file_first.load(Ordering::Relaxed)
    }

    pub fn set_live_text(&self, live_text: bool) {
        self.live_text.store(live_text, Ordering::Relaxed);
    }

    /// Whether the plan shows the words while they are spoken.
    pub fn live_text(&self) -> bool {
        self.live_text.load(Ordering::Relaxed)
    }

    pub fn set_cloud_speech(&self, cloud_speech: bool) {
        self.cloud_speech.store(cloud_speech, Ordering::Relaxed);
    }

    /// Whether the plan has the more accurate cloud model.
    pub fn cloud_speech(&self) -> bool {
        self.cloud_speech.load(Ordering::Relaxed)
    }

    /// The engine says what the settings chose, whenever they change.
    pub fn choose_cloud(&self, chosen: bool) {
        self.cloud_chosen.store(chosen, Ordering::Relaxed);
    }

    /// The cloud model hears first: the person chose it and the plan has it.
    pub fn cloud_first(&self) -> bool {
        self.cloud_chosen.load(Ordering::Relaxed) && self.cloud_speech()
    }

    /// Said once, by a build that found its model on the device.
    pub fn set_device_model(&self, found: bool) {
        self.device_model.store(found, Ordering::Relaxed);
    }

    /// A model in the cloud hears the dictation: the build has none on the device, or the cloud
    /// model was chosen and the plan has it. Only then does the own style mean something.
    pub fn cloud_hears(&self) -> bool {
        !self.device_model.load(Ordering::Relaxed) || self.cloud_first()
    }
}

pub trait SttProvider: Send + Sync {
    fn name(&self) -> &str;
    fn model(&self) -> &str;
    /// Do slow setup ahead of time so the next dictation starts faster.
    fn prepare(&self) {}
    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession>;
}

// ---- Bar --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// Pressed while the previous dictation is still being finished.
    Busy,
    Copied,
    NothingToInsert,
    TooShort,
    /// Undo was refused because focus moved or a key was pressed since the insertion.
    UndoRefused,
    /// Alt+Shift+Z put the last text in place.
    LastInserted,
    /// A transform replaced the selection. The program's own undo brings the old text back.
    Transformed,
    /// A transform was asked for with no text selected.
    NothingSelected,
    /// A transform that needs a model was asked for on Free: it is for paid plans.
    PaidTransform,
    /// The model could not edit the selected text. It stays as it was.
    TransformFailed,
    /// A new version has been downloaded and waits to be installed.
    UpdateReady,
    /// Someone from Yozma answered what the person wrote on the help page.
    Answered,
    /// Enough words have been said for the voice profile in the Hub. Said once, ever.
    VoiceReady,
    /// A fix the person made taught the dictionary these words.
    Learned(ShortText),
    /// No coding assistant is open to be talked to.
    NoAssistant,
    /// What was said has gone to the assistant.
    Told(Assistant),
    /// What was asked of the assistant by voice is over, or it needs the person.
    Turned(Assistant, Turn),
}

/// A few words that can ride in a `Copy` view, such as the words a fix taught. Cut to fit, with
/// an ellipsis, never in the middle of a letter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShortText {
    bytes: [u8; Self::CAPACITY],
    len: u8,
}

impl ShortText {
    const CAPACITY: usize = 120;

    pub fn new(text: &str) -> Self {
        let mut bytes = [0; Self::CAPACITY];
        let text = text.trim();
        let kept = if text.len() <= Self::CAPACITY {
            text.to_string()
        } else {
            let room = Self::CAPACITY - '…'.len_utf8();
            let mut end = room;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", text[..end].trim_end())
        };
        bytes[..kept.len()].copy_from_slice(kept.as_bytes());
        Self { bytes, len: kept.len() as u8 }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

impl std::fmt::Debug for ShortText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Words someone fixed are their own business, even in a log.
        write!(formatter, "ShortText({} bytes)", self.len)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarView {
    Idle,
    Listening {
        hands_free: bool,
        warning: Option<ErrorCode>,
    },
    Processing,
    /// What was said to an assistant, about to go to it. `asks`: it goes only once that is confirmed.
    Telling {
        to: Assistant,
        text: ShortText,
        asks: bool,
    },
    /// Text landed. Undo stays on offer for a few seconds.
    Inserted {
        can_restore_original: bool,
    },
    /// Esc was pressed. The audio is kept for a few seconds in case it was a slip.
    Cancelled,
    /// Inserting was refused or failed; the text is safe.
    TextReady {
        code: ErrorCode,
    },
    Failed {
        code: ErrorCode,
        can_retry: bool,
    },
    Notice(Notice),
}

/// Buttons on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAction {
    UndoInsert,
    RestoreOriginal,
    UndoCancel,
    Retry,
    Copy,
    OpenSettings,
    Dismiss,
    /// A click on the idle bar: the mouse's way into hands-free.
    StartHandsFree,
    /// The check mark while dictating hands-free.
    FinishDictation,
    /// The cross while dictating hands-free.
    CancelDictation,
    /// Yes, let the assistant have it.
    Tell,
    /// Shows the assistant that has finished or waits. Not about dictating.
    OpenAssistant,
    /// A click on the clock of the meeting being written down. Not about dictating.
    OpenMeeting,
}

pub trait BarSink: Send {
    fn show(&self, view: BarView);
    /// 0..1, called about ten times a second while listening.
    fn level(&self, level: f32);
    fn set_locale(&self, _locale: crate::errors::Locale) {}
    fn set_position(&self, _position: BarPosition, _x: u16) {}
    /// The words heard so far, shown while listening where they cannot be written in place; empty to
    /// clear them. Bars that cannot show text ignore it.
    fn live(&self, _text: &str) {}
}

// ---- Desktop ----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub hwnd: isize,
    pub process_name: String,
}

/// A short sound, so the eyes can stay on the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// Listening from now on.
    Start,
    /// The microphone has closed.
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted {
        method: InsertMethod,
        at: Instant,
    },
    /// A safety check said no. Nothing was attempted.
    Refused(ErrorCode),
    /// It was tried and did not work.
    Failed(ErrorCode),
}

/// What the person has done in the app in front since Yozma started, as counts. Keys that are Yozma's own
/// and keys it sends are not among them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Touches {
    pub keys: u64,
    pub clicks: u64,
}

pub trait Desktop: Send {
    /// The window a new dictation belongs to.
    fn capture_target(&mut self) -> Option<Target>;
    /// Runs the safety ladder and inserts. `None` as the target means "wherever focus is now",
    /// used only when the user explicitly asks for the last text again.
    fn insert(&mut self, target: Option<&Target>, text: &str) -> InsertOutcome;
    fn copy(&mut self, text: &str) -> Result<(), ErrorCode>;
    /// Sends Ctrl+Z, but only if focus is unchanged and no key was pressed since `input_stamp`.
    fn undo(&mut self, target: &Target, input_stamp: u64) -> bool;
    /// A value that changes whenever the user presses a key.
    fn input_stamp(&self) -> u64;
    /// Whether Esc belongs to us right now rather than to the focused app.
    fn set_cancel_armed(&self, armed: bool);
    /// The session ended without the key being involved, so the gesture must start over.
    fn reset_gesture(&self);
    /// A session began without the key being involved, and the next press of the key has to stop it.
    fn latch_gesture(&self) {}
    fn open_settings(&self, code: ErrorCode);
    fn play_cue(&self, _cue: Cue) {}
    /// Whether words may be written there while they are being said: the same checks as before an
    /// insertion. Asked once for each dictation. Without it they are shown on the bar.
    fn writes_live(&mut self, _target: &Target) -> bool {
        false
    }
    fn touches(&mut self) -> Touches {
        Touches::default()
    }
    /// Takes back the last characters before the cursor and writes others. False, with nothing done, if
    /// another window is in front.
    fn revise(&mut self, _target: &Target, _remove: usize, _add: &str) -> bool {
        false
    }
    /// Nothing more is written for now, and what it took, like the clipboard, can be given back. The
    /// touches still count: undo and retry go by them. `text` is what the writing ended with, if it did.
    fn live_rests(&mut self, _text: Option<&str>) {}
    /// Nobody asks for touches any more.
    fn live_over(&mut self) {}
    /// Looks for the assistants that are open, on a thread of its own, and names them, the last used first.
    fn find_assistants(&mut self, found: Box<dyn FnOnce(Vec<Assistant>) + Send>) {
        found(Vec::new());
    }
    /// Writes to the assistant found before and sends it. Blocks for as long as that takes, a second or two.
    /// Nothing is written unless it is certain to be taken as words, by that assistant and no other program.
    fn tell(&mut self, _to: Assistant, _text: &str) -> Result<(), ErrorCode> {
        Err(ErrorCode::AssistantGone)
    }
    /// What is selected in the focused window, with the clipboard left as it was. Blocks briefly.
    fn selected_text(&mut self) -> Option<String> {
        None
    }
}

// ---- Editing by a model -----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewriteTask {
    /// One of the backend's own ways of editing, by name.
    Style(&'static str),
    /// What someone asked for in their own transform.
    Instruction(String),
}

/// Blocks until there is an answer. `None` is any failure: the caller has text to fall back on and
/// the log has the reason. Must never log the text.
pub trait Rewriter: Send + Sync {
    fn rewrite(&self, task: &RewriteTask, text: &str) -> Option<String>;
}

// ---- Storage ----------------------------------------------------------------------------

pub trait SessionStore: Send {
    /// Inserts or updates by id; drafts and attempts already written are left untouched.
    /// Must return quickly: it runs between the transcript arriving and the text being inserted.
    fn save(&self, record: SessionRecord);
    /// One more use of a part of the app, for its numbers. Must return at once.
    fn count(&self, _name: &'static str) {}
    fn dictionary(&self) -> Vec<DictionaryEntry>;
    fn settings(&self) -> Settings;
    fn snippets(&self) -> Vec<Snippet>;
    fn transforms(&self) -> Vec<Transform>;
}
