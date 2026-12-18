//! Learning words from corrections on the phone, as the desktop does. After a dictation lands in a
//! field, the field is read again every second while it keeps focus. If the person fixes a word of
//! what Yozma put there and sends the message (the field empties), the fixed spelling joins the
//! dictionary, marked as learned, and the bubble says so.
//!
//! Never a password box, never another field, nothing while the switch is off. Only the dictionary
//! word and what was heard are kept; the field's text is not stored anywhere. A dictation of
//! several lines (a list, a letter) is watched like any other: the comparison evens out white
//! space, so a field's own way of writing line breaks does not matter (`yozma_text::follow`).

use crate::dictation::{FieldTarget, Screen};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;
use yozma_core::engine::EngineEvent;
use yozma_core::ports::{Notice, ShortText};
use yozma_store::Store;
use yozma_text::Look;

const FIRST_LOOK: Duration = Duration::from_millis(1_200);
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// About a minute: long enough to fix a word and press send, short enough to stop watching.
const LOOKS: u32 = 60;
/// A snippet's body or a long passage is not a place where words get misheard.
const LONGEST: usize = 2_000;

/// Hands each insertion to a background watcher. A newer insertion ends the older watch.
#[derive(Clone)]
pub(crate) struct Learner {
    pub store: Store,
    pub engine: Sender<EngineEvent>,
    pub screen: Arc<dyn Screen>,
    pub latest: Arc<AtomicU64>,
}

impl Learner {
    pub(crate) fn inserted(&self, target: FieldTarget, text: &str) {
        let text = text.trim().to_string();
        let turned_off = self.store.hub_setting("learn_words").ok().flatten().as_deref() == Some("off");
        if turned_off || text.is_empty() || text.chars().count() > LONGEST {
            return;
        }
        let ticket = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let learner = self.clone();
        let _ = std::thread::Builder::new().name("yozma-learn".into()).spawn(move || learner.watch(ticket, target, &text));
    }

    fn watch(&self, ticket: u64, target: FieldTarget, text: &str) {
        let current = || self.latest.load(Ordering::SeqCst) == ticket;
        std::thread::sleep(FIRST_LOOK);
        let Some(before) = self.screen.read_field(target.clone()).filter(|field| yozma_text::holds_dictation(field, text)) else { return };
        let last = yozma_text::follow(&before, text, LOOKS, || {
            std::thread::sleep(LOOK_EVERY);
            if current() { Look::Field(self.screen.read_field(target.clone())) } else { Look::Stop }
        });
        let Some(last) = last else { return };

        let mut learned = Vec::new();
        for (heard, written) in yozma_text::corrections(text, &before, &last) {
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
        // The engine says it once the bubble has nothing else to show.
        let _ = self.engine.send(EngineEvent::Announce(Notice::Learned(ShortText::new(&learned.join(", ")))));
    }
}
