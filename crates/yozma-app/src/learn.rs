//! Learning words from corrections, live. After a dictation lands in a field, the field is read a
//! moment later and then every second while it keeps focus, as on the phone. If the person fixed
//! a word of what Yozma put there, even if they then sent the message and the field emptied, the
//! fixed spelling joins the dictionary, marked as learned, and the Bar says so.
//!
//! Never a password box (`read_focused_field` returns nothing for one, before reading any text),
//! never another field, nothing while the switch is off. Only the dictionary word and what was
//! heard are kept; the field's text is not stored anywhere. Several lines are watched like one: the
//! comparison evens out white space, so CR LF in Notepad or CR in a rich edit box do not matter.

// On a Mac the watch is still to come, so its timings and the engine link wait unused.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;
use yozma_core::engine::EngineEvent;
use yozma_core::ports::{Notice, ShortText};
use yozma_store::Store;

const FIRST_LOOK: Duration = Duration::from_millis(1_200);
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// About a minute: long enough to fix a word and press send, short enough to stop watching.
const LOOKS: u32 = 60;
/// A snippet's body or a long passage is not a place where words get misheard.
const LONGEST: usize = 2_000;
/// Past this the field is a document, not a message: it is not followed.
const LONGEST_FIELD: usize = 50_000;

/// Hands each insertion to a background watcher. A newer insertion ends the older watch.
#[derive(Clone)]
pub struct Learner {
    store: Store,
    engine: Sender<EngineEvent>,
    latest: Arc<AtomicU64>,
    /// Hears every fix too, for a donated voice. Only acts when donating is on.
    donor: Option<yozma_cloud::Donor>,
}

impl Learner {
    pub(crate) fn new(store: Store, engine: Sender<EngineEvent>, donor: Option<yozma_cloud::Donor>) -> Self {
        Self { store, engine, latest: Arc::new(AtomicU64::new(0)), donor }
    }

    pub(crate) fn inserted(&self, text: &str) {
        let text = text.trim().to_string();
        let turned_off = self.store.hub_setting("learn_words").ok().flatten().as_deref() == Some("off");
        if turned_off || text.is_empty() || text.chars().count() > LONGEST {
            return;
        }
        let ticket = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let learner = self.clone();
        let _ = std::thread::Builder::new().name("yozma-learn".into()).spawn(move || learner.watch(ticket, &text));
    }

    #[cfg(windows)]
    fn watch(&self, ticket: u64, text: &str) {
        use yozma_text::Look;
        use yozma_win::target::read_focused_field;
        let current = || self.latest.load(Ordering::SeqCst) == ticket;
        std::thread::sleep(FIRST_LOOK);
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

    /// Reading another app's field on a Mac needs Accessibility, which is still to come.
    #[cfg(not(windows))]
    fn watch(&self, _ticket: u64, _text: &str) {}

    fn learn(&self, text: &str, before: &str, last: &str) {
        if let (Some(donor), Some(edited)) = (&self.donor, yozma_text::edited_span(text, before, last)) {
            donor.corrected(text, &edited);
        }
        let mut learned = Vec::new();
        for (heard, written) in yozma_text::corrections(text, before, last) {
            match self.store.learn_term(&written, &heard) {
                Ok(true) => learned.push(written),
                Ok(false) => {}
                Err(error) => log::warn!("could not learn a word: {error}"),
            }
        }
        if learned.is_empty() {
            return;
        }
        log::info!("learned {} word(s) from a correction", learned.len());
        let _ = self.engine.send(EngineEvent::SettingsChanged);
        // The engine shows it once the Bar has nothing else to say.
        let _ = self.engine.send(EngineEvent::Announce(Notice::Learned(ShortText::new(&learned.join(", ")))));
    }
}
