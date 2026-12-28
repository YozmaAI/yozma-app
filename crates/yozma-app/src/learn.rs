//! Learning words from corrections, live. After a dictation lands in a field, the field is read a
//! moment later and then every second while it keeps focus, for about a minute, as on the phone.
//! If the person fixed a word of what Yozma put there, even if they then sent the message and the
//! field emptied, the store counts the fix and, once it is sure, adds the fixed spelling to the
//! dictionary with what was heard as its mishearing, marked as learned. The Bar says so, and the
//! Hub shows "Yozma learned" with Undo.
//!
//! Reads the field's value the way assistive software does (UI Automation on Windows, `AXValue`
//! on a Mac, AT-SPI on Linux), never keystrokes. Never a password field (`read_focused_field` returns nothing for
//! one, before reading any text), never another field, nothing while the switch is off. Only the
//! dictionary word and what was heard are kept; the field's text is not stored or sent anywhere.
//! Several lines are watched like one: the comparison evens out white space, so CR LF in Notepad
//! or CR in a rich edit box do not matter.

// Where no field can be read, the watch's timings and the engine link wait unused.
#![cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yozma_core::engine::EngineEvent;
use yozma_core::ports::{Notice, ShortText};
use yozma_store::{LearnedWord, Store};

const FIRST_LOOK: Duration = Duration::from_millis(1_200);
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// About a minute: long enough to fix a word and press send, short enough to stop watching.
const LOOKS: u32 = 75;
/// A snippet's body or a long passage is not a place where words get misheard.
const LONGEST: usize = 2_000;
/// Past this the field is a document, not a message: it is not followed.
const LONGEST_FIELD: usize = 50_000;

/// Told about every word learned, for the Hub's note with its Undo.
pub(crate) type LearnedListener = Arc<Mutex<Option<Box<dyn Fn(&[LearnedWord]) + Send + Sync>>>>;

/// Hands each insertion to a background watcher. A newer insertion ends the older watch.
#[derive(Clone)]
pub struct Learner {
    store: Store,
    engine: Sender<EngineEvent>,
    latest: Arc<AtomicU64>,
    /// Hears every fix too, for a donated voice. Only acts when donating is on.
    donor: Option<yozma_cloud::Donor>,
    listener: LearnedListener,
    flags: Arc<crate::flags::Flags>,
}

impl Learner {
    pub(crate) fn new(
        store: Store,
        engine: Sender<EngineEvent>,
        donor: Option<yozma_cloud::Donor>,
        listener: LearnedListener,
        flags: Arc<crate::flags::Flags>,
    ) -> Self {
        Self { store, engine, latest: Arc::new(AtomicU64::new(0)), donor, listener, flags }
    }

    pub(crate) fn inserted(&self, text: &str) {
        // Any insertion ends the watch before it, learning on or off.
        let ticket = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let text = text.trim().to_string();
        let on = self.store.learning_on() && self.flags.allows(crate::flags::LEARNING);
        if !on || text.is_empty() || text.chars().count() > LONGEST {
            return;
        }
        let learner = self.clone();
        let _ = std::thread::Builder::new().name("yozma-learn".into()).spawn(move || learner.watch(ticket, &text));
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn watch(&self, ticket: u64, text: &str) {
        use yozma_text::Look;
        use yozma_win::target::read_focused_field;
        let current = || self.latest.load(Ordering::SeqCst) == ticket;
        std::thread::sleep(FIRST_LOOK);
        if !current() {
            return;
        }
        let Some(before) = read_focused_field().filter(|field| yozma_text::holds_dictation(&field.text, text)) else { return };
        let last = yozma_text::follow(&before.text, text, LOOKS, || {
            std::thread::sleep(LOOK_EVERY);
            if !current() {
                return Look::Stop;
            }
            // Focus elsewhere, or a field that may not be read, ends the watch like a send does. A
            // whole long document is not read again every second for one word.
            Look::Field(
                read_focused_field().filter(|now| now.identity == before.identity && now.text.len() <= LONGEST_FIELD).map(|now| now.text),
            )
        });
        let Some(last) = last else { return };
        self.learn(text, &before.text, &last);
    }

    /// No other system lets another app's field be read.
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    fn watch(&self, _ticket: u64, _text: &str) {}

    fn learn(&self, text: &str, before: &str, last: &str) {
        if let (Some(donor), Some(edited)) = (&self.donor, yozma_text::edited_span(text, before, last)) {
            donor.corrected(text, &edited);
        }
        let learned = self.store.observe_edit(text, before, last);
        if learned.is_empty() {
            return;
        }
        log::info!("learned {} word(s) from a correction", learned.len());
        let _ = self.engine.send(EngineEvent::SettingsChanged);
        let names = learned.iter().map(|word| word.term.as_str()).collect::<Vec<_>>().join(", ");
        // The engine shows it once the Bar has nothing else to say.
        let _ = self.engine.send(EngineEvent::Announce(Notice::Learned(ShortText::new(&names))));
        if let Some(listener) = self.listener.lock().unwrap().as_ref() {
            listener(&learned);
        }
    }
}
