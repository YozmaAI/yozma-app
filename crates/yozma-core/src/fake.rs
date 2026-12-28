//! Deterministic stand-ins for everything outside the engine, used by tests and by the
//! headless runner when no microphone, network or speaking human is available.

use crate::assistant::Assistant;
use crate::errors::ErrorCode;
use crate::ports::{
    AudioCapture, AudioEvent, AudioEvents, AudioSource, BarSink, BarView, Desktop, InsertOutcome, RewriteTask, Rewriter, SessionStore,
    SttEvent, SttEvents, SttProvider, SttRequest, SttSession, Target,
};
use crate::record::{InsertMethod, SessionRecord};
use crate::settings::Settings;
use crate::transforms::Transform;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yozma_text::{DictionaryEntry, Snippet};

// ---- Speech -----------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum FakeReply {
    Text(String),
    Fail(crate::ports::SttFailure),
    /// Never answers, as a stuck connection would.
    Silence,
}

/// Answers each dictation from a script; once the script runs out, the last entry repeats.
pub struct FakeStt {
    replies: Mutex<Vec<FakeReply>>,
    pub ready_after: Duration,
    pub reply_after: Duration,
    /// Everything pushed into any session, for asserting that no audio was lost.
    pub received_samples: Arc<AtomicU64>,
    /// The requests sessions were opened with.
    pub requests: Mutex<Vec<SttRequest>>,
    /// Tells the words of the text one after another while the audio comes, as a real one does: each is
    /// first heard only halfway.
    pub speaks: bool,
    name: String,
}

impl FakeStt {
    pub fn new(name: &str, replies: Vec<FakeReply>) -> Self {
        Self {
            replies: Mutex::new(replies),
            ready_after: Duration::ZERO,
            reply_after: Duration::ZERO,
            received_samples: Arc::default(),
            requests: Mutex::default(),
            speaks: false,
            name: name.to_string(),
        }
    }

    pub fn text(text: &str) -> Self {
        Self::new("fake", vec![FakeReply::Text(text.to_string())])
    }

    pub fn speaking(text: &str) -> Self {
        Self { speaks: true, ..Self::text(text) }
    }

    fn next_reply(&self) -> FakeReply {
        let mut replies = self.replies.lock().unwrap();
        if replies.len() > 1 { replies.remove(0) } else { replies.first().cloned().unwrap_or(FakeReply::Silence) }
    }
}

struct FakeSttSession {
    reply: Option<FakeReply>,
    events: SttEvents,
    reply_after: Duration,
    received: Arc<AtomicU64>,
    /// The text to tell while the audio comes, and how much audio there has been.
    speaks: Option<(String, usize)>,
}

/// As fast as a person speaks.
const SAMPLES_PER_WORD: usize = crate::audio::SAMPLE_RATE as usize * 2 / 5;

/// What has been heard of the text after so much audio, the last word only halfway at first.
fn heard_after(text: &str, samples: usize) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let whole = (samples / SAMPLES_PER_WORD).min(words.len());
    let mut heard: Vec<String> = words[..whole].iter().map(ToString::to_string).collect();
    if samples % SAMPLES_PER_WORD > SAMPLES_PER_WORD / 2
        && let Some(next) = words.get(whole)
    {
        heard.push(next.chars().take(next.chars().count().div_ceil(2)).collect());
    }
    heard.join(" ")
}

impl SttProvider for FakeStt {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        "fake-1"
    }

    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        self.requests.lock().unwrap().push(request);
        let ready = events.clone();
        let ready_after = self.ready_after;
        std::thread::spawn(move || {
            std::thread::sleep(ready_after);
            ready(SttEvent::Ready);
        });
        let reply = self.next_reply();
        let speaks = match &reply {
            FakeReply::Text(text) if self.speaks => Some((text.clone(), 0)),
            _ => None,
        };
        Box::new(FakeSttSession {
            speaks,
            reply: Some(reply),
            events,
            reply_after: self.reply_after,
            received: self.received_samples.clone(),
        })
    }
}

impl SttSession for FakeSttSession {
    fn push(&mut self, samples: &[i16]) {
        self.received.fetch_add(samples.len() as u64, Ordering::Relaxed);
        if let Some((text, before)) = &mut self.speaks {
            let was = heard_after(text, *before);
            *before += samples.len();
            let now = heard_after(text, *before);
            if now != was {
                (self.events)(SttEvent::Live(now));
            }
        }
    }

    fn finish(&mut self) {
        let Some(reply) = self.reply.take() else { return };
        let events = self.events.clone();
        let delay = self.reply_after;
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            match reply {
                FakeReply::Text(text) => events(SttEvent::Final(text)),
                FakeReply::Fail(failure) => events(SttEvent::Failed(failure)),
                FakeReply::Silence => {}
            }
        });
    }
}

// ---- Audio ------------------------------------------------------------------------------

/// Delivers a fixed list of chunks at a chosen pace, then keeps quiet.
pub struct FakeAudio {
    pub chunks: Vec<Vec<i16>>,
    pub pace: Duration,
    pub open_error: Option<ErrorCode>,
    /// Goes false when the engine closes the capture, for asserting the mic really closes.
    pub open: Arc<AtomicBool>,
    /// Chunks handed over so far. Whatever a test sends after them, the engine hears after them.
    pub delivered: Arc<AtomicU64>,
    /// How long the device takes to open, as a cold one can.
    pub open_after: Duration,
    /// Captures started, for asserting that a primed one was taken over rather than opened again.
    pub starts: Arc<AtomicU64>,
}

impl FakeAudio {
    pub fn speech(chunk_count: usize) -> Self {
        Self {
            chunks: vec![vec![4_000; crate::audio::CHUNK_SAMPLES]; chunk_count],
            pace: Duration::ZERO,
            open_error: None,
            open: Arc::default(),
            delivered: Arc::default(),
            open_after: Duration::ZERO,
            starts: Arc::default(),
        }
    }
}

struct FakeCapture {
    open: Arc<AtomicBool>,
}

impl AudioCapture for FakeCapture {}

impl Drop for FakeCapture {
    fn drop(&mut self) {
        self.open.store(false, Ordering::SeqCst);
    }
}

impl AudioSource for FakeAudio {
    fn start(&mut self, events: AudioEvents) -> Box<dyn AudioCapture> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let open = self.open.clone();
        if let Some(code) = self.open_error {
            events(AudioEvent::Failed(code));
            return Box::new(FakeCapture { open });
        }
        open.store(true, Ordering::SeqCst);
        let chunks = self.chunks.clone();
        let pace = self.pace;
        let running = open.clone();
        let delivered = self.delivered.clone();
        let open_after = self.open_after;
        std::thread::spawn(move || {
            std::thread::sleep(open_after);
            if !running.load(Ordering::SeqCst) {
                return;
            }
            events(AudioEvent::Opened);
            for chunk in chunks {
                if !running.load(Ordering::SeqCst) {
                    return;
                }
                events(AudioEvent::Chunk(chunk.into_boxed_slice()));
                delivered.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(pace);
            }
        });
        Box::new(FakeCapture { open })
    }
}

// ---- Bar --------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct FakeBar {
    pub views: Arc<Mutex<Vec<BarView>>>,
    pub position: Arc<Mutex<Option<(crate::settings::BarPosition, u16)>>>,
    pub live: Arc<Mutex<Vec<String>>>,
}

impl BarSink for FakeBar {
    fn show(&self, view: BarView) {
        self.views.lock().unwrap().push(view);
    }

    fn level(&self, _level: f32) {}

    fn live(&self, text: &str) {
        self.live.lock().unwrap().push(text.to_string());
    }

    fn set_position(&self, position: crate::settings::BarPosition, x: u16) {
        *self.position.lock().unwrap() = Some((position, x));
    }
}

// ---- Desktop ----------------------------------------------------------------------------

#[derive(Clone)]
pub struct FakeDesktop {
    pub inserted: Arc<Mutex<Vec<String>>>,
    pub copied: Arc<Mutex<Vec<String>>>,
    pub refuse_with: Arc<Mutex<Option<ErrorCode>>>,
    pub undo_allowed: Arc<AtomicBool>,
    pub undo_count: Arc<AtomicU64>,
    pub cancel_armed: Arc<AtomicBool>,
    pub gesture_resets: Arc<AtomicU64>,
    pub opened_settings: Arc<Mutex<Vec<ErrorCode>>>,
    pub cues: Arc<Mutex<Vec<crate::ports::Cue>>>,
    pub program: Arc<Mutex<String>>,
    pub selected: Arc<Mutex<Option<String>>>,
    /// Whether words may be written while they are said.
    pub writes_live: Arc<AtomicBool>,
    /// What stands in the field, with everything written, taken back and pasted.
    pub field: Arc<Mutex<String>>,
    /// Every state of it on the way.
    pub field_was: Arc<Mutex<Vec<String>>>,
    pub touches: Arc<Mutex<crate::ports::Touches>>,
    /// Clicks are told of only between `writes_live` and `live_over`, as on Windows.
    pub watching: Arc<AtomicBool>,
    /// The assistants that are open, the last used first, and what was written to them.
    pub assistants: Arc<Mutex<Vec<Assistant>>>,
    pub told: Arc<Mutex<Vec<(Assistant, String)>>>,
    seen: Arc<Mutex<crate::ports::Touches>>,
}

impl Default for FakeDesktop {
    fn default() -> Self {
        Self {
            program: Arc::new(Mutex::new("notepad.exe".into())),
            selected: Arc::default(),
            inserted: Arc::default(),
            copied: Arc::default(),
            refuse_with: Arc::default(),
            undo_allowed: Arc::new(AtomicBool::new(true)),
            undo_count: Arc::default(),
            cancel_armed: Arc::default(),
            gesture_resets: Arc::default(),
            opened_settings: Arc::default(),
            cues: Arc::default(),
            writes_live: Arc::default(),
            field: Arc::default(),
            field_was: Arc::default(),
            touches: Arc::default(),
            watching: Arc::default(),
            assistants: Arc::default(),
            told: Arc::default(),
            seen: Arc::default(),
        }
    }
}

impl Desktop for FakeDesktop {
    fn capture_target(&mut self) -> Option<Target> {
        Some(Target { hwnd: 1, process_name: self.program.lock().unwrap().clone() })
    }

    fn selected_text(&mut self) -> Option<String> {
        self.selected.lock().unwrap().clone()
    }

    fn insert(&mut self, _target: Option<&Target>, text: &str) -> InsertOutcome {
        if let Some(code) = *self.refuse_with.lock().unwrap() {
            return InsertOutcome::Refused(code);
        }
        self.inserted.lock().unwrap().push(text.to_string());
        self.field.lock().unwrap().push_str(text);
        InsertOutcome::Inserted { method: InsertMethod::Paste, at: Instant::now() }
    }

    fn copy(&mut self, text: &str) -> Result<(), ErrorCode> {
        self.copied.lock().unwrap().push(text.to_string());
        Ok(())
    }

    fn undo(&mut self, _target: &Target, _input_stamp: u64) -> bool {
        self.undo_count.fetch_add(1, Ordering::SeqCst);
        self.undo_allowed.load(Ordering::SeqCst)
    }

    fn input_stamp(&self) -> u64 {
        0
    }

    fn set_cancel_armed(&self, armed: bool) {
        self.cancel_armed.store(armed, Ordering::SeqCst);
    }

    fn reset_gesture(&self) {
        self.gesture_resets.fetch_add(1, Ordering::SeqCst);
    }

    fn open_settings(&self, code: ErrorCode) {
        self.opened_settings.lock().unwrap().push(code);
    }

    fn play_cue(&self, cue: crate::ports::Cue) {
        self.cues.lock().unwrap().push(cue);
    }

    fn writes_live(&mut self, _target: &Target) -> bool {
        self.watching.store(true, Ordering::SeqCst);
        self.writes_live.load(Ordering::SeqCst)
    }

    fn find_assistants(&mut self, found: Box<dyn FnOnce(Vec<Assistant>) + Send>) {
        found(self.assistants.lock().unwrap().clone());
    }

    fn tell(&mut self, to: Assistant, text: &str) -> Result<(), ErrorCode> {
        if let Some(code) = *self.refuse_with.lock().unwrap() {
            return Err(code);
        }
        self.told.lock().unwrap().push((to, text.to_string()));
        Ok(())
    }

    fn touches(&mut self) -> crate::ports::Touches {
        let (now, mut seen) = (*self.touches.lock().unwrap(), self.seen.lock().unwrap());
        seen.keys = now.keys;
        if self.watching.load(Ordering::SeqCst) {
            seen.clicks = now.clicks;
        }
        *seen
    }

    fn live_over(&mut self) {
        self.watching.store(false, Ordering::SeqCst);
    }

    fn revise(&mut self, _target: &Target, remove: usize, add: &str) -> bool {
        let mut field = self.field.lock().unwrap();
        for _ in 0..remove {
            field.pop();
        }
        field.push_str(add);
        self.field_was.lock().unwrap().push(field.clone());
        true
    }
}

// ---- Editing by a model -----------------------------------------------------------------

/// Answers every request the same way, after a while.
#[derive(Default)]
pub struct FakeRewriter {
    pub answer: Mutex<Option<String>>,
    pub delay: Mutex<Duration>,
    /// What was asked, for asserting what did and did not reach a model.
    pub asked: Mutex<Vec<(RewriteTask, String)>>,
}

impl FakeRewriter {
    pub fn answering(text: &str) -> Self {
        Self { answer: Mutex::new(Some(text.to_string())), ..Self::default() }
    }

    pub fn failing() -> Self {
        Self::default()
    }

    pub fn asked(&self) -> Vec<(RewriteTask, String)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Rewriter for FakeRewriter {
    fn rewrite(&self, task: &RewriteTask, text: &str) -> Option<String> {
        self.asked.lock().unwrap().push((task.clone(), text.to_string()));
        std::thread::sleep(*self.delay.lock().unwrap());
        self.answer.lock().unwrap().clone()
    }
}

// ---- Storage ----------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct FakeStore {
    pub saved: Arc<Mutex<Vec<SessionRecord>>>,
    pub dictionary: Arc<Mutex<Vec<DictionaryEntry>>>,
    pub settings: Arc<Mutex<Settings>>,
    pub snippets: Arc<Mutex<Vec<Snippet>>>,
    pub transforms: Arc<Mutex<Vec<Transform>>>,
}

impl SessionStore for FakeStore {
    fn save(&self, record: SessionRecord) {
        self.saved.lock().unwrap().push(record);
    }

    fn dictionary(&self) -> Vec<DictionaryEntry> {
        self.dictionary.lock().unwrap().clone()
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn snippets(&self) -> Vec<Snippet> {
        self.snippets.lock().unwrap().clone()
    }

    fn transforms(&self) -> Vec<Transform> {
        self.transforms.lock().unwrap().clone()
    }
}
