//! Learning words from corrections on the phone, as the desktop does. After a dictation lands in a
//! field, the field is read again every second while it keeps focus. If the person fixes a word of
//! what Yozma put there and sends the message (the field empties), the store counts the fix and,
//! once sure, adds the fixed spelling to the dictionary, marked as learned, and the bubble says so.
//! The phone's own keyboard, which sees its own field, uses `Yozma::learn_from_rewrite` instead.
//!
//! Never a password box, never another field, nothing while the switch is off. Only the dictionary
//! word and what was heard are kept; the field's text is not stored anywhere. A dictation of
//! several lines (a list, a letter) is watched like any other: the comparison evens out white
//! space, so a field's own way of writing line breaks does not matter (`yozma_text::follow`).

use crate::dictation::{FieldTarget, Screen};
use crate::{MobileError, Yozma};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;
use yozma_core::engine::EngineEvent;
use yozma_core::ports::{Notice, ShortText};
use yozma_store::{LEARNING_SETTING, LearnedWord, Store, StoreError};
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
        // Any insertion ends the watch before it, learning on or off.
        let ticket = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let text = text.trim().to_string();
        if !self.store.learning_on() || text.is_empty() || text.chars().count() > LONGEST {
            return;
        }
        let learner = self.clone();
        let _ = std::thread::Builder::new().name("yozma-learn".into()).spawn(move || learner.watch(ticket, target, &text));
    }

    fn watch(&self, ticket: u64, target: FieldTarget, text: &str) {
        let current = || self.latest.load(Ordering::SeqCst) == ticket;
        std::thread::sleep(FIRST_LOOK);
        if !current() {
            return;
        }
        let Some(before) = self.screen.read_field(target.clone()).filter(|field| yozma_text::holds_dictation(field, text)) else { return };
        let last = yozma_text::follow(&before, text, LOOKS, || {
            std::thread::sleep(LOOK_EVERY);
            if current() { Look::Field(self.screen.read_field(target.clone())) } else { Look::Stop }
        });
        let Some(last) = last else { return };

        // The store counts each fix and learns it once sure, within the plan's limit.
        let learned = self.store.observe_edit(text, &before, &last);
        if learned.is_empty() {
            return;
        }
        log::info!("learned {} word(s) from a correction", learned.len());
        let _ = self.engine.send(EngineEvent::SettingsChanged);
        let names = learned.iter().map(|word| word.term.as_str()).collect::<Vec<_>>().join(", ");
        // The engine says it once the bubble has nothing else to show.
        let _ = self.engine.send(EngineEvent::Announce(Notice::Learned(ShortText::new(&names))));
    }
}

/// A word the dictionary learned from a fix, or one it was sure of while the plan had no room.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LearnedWordInfo {
    pub term: String,
    /// What was heard instead; empty when only the spelling was learned (`iPhone`).
    pub heard: String,
    /// False when a word already there only learned another way it gets misheard.
    pub new_word: bool,
}

impl From<LearnedWord> for LearnedWordInfo {
    fn from(word: LearnedWord) -> Self {
        Self { term: word.term, heard: word.heard, new_word: word.new_word }
    }
}

/// One fix found in an edited dictation, before anything is learned from it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WordFix {
    /// What was heard, as Yozma wrote it.
    pub heard: String,
    /// The person's spelling, which would become the dictionary word.
    pub written: String,
    /// Sure enough to learn at once; otherwise the same fix has to be seen twice.
    pub sure: bool,
}

/// The fixes the person made inside the text Yozma inserted: `before` is the field right after
/// inserting, `after` the same field later. Pure, and nothing is kept: the same function the desktop
/// and the accessibility service use, for the phone's own keyboard to try out.
#[uniffi::export]
pub fn find_word_fixes(inserted: String, before: String, after: String) -> Vec<WordFix> {
    yozma_text::find_corrections(&inserted, &before, &after)
        .into_iter()
        .map(|fix| WordFix { heard: fix.heard, written: fix.written, sure: fix.confidence == yozma_text::Confidence::High })
        .collect()
}

/// Learning from fixes, for the settings screen and for Yozma's own keyboard, which knows what it
/// inserted and what that became without reading the field back. Nothing goes to the server but a
/// learned word itself, with the person's other words, through the library sync.
#[uniffi::export]
impl Yozma {
    /// On unless the person turned it off.
    pub fn dictionary_learning(&self) -> bool {
        self.store.learning_on()
    }

    pub fn set_dictionary_learning(&self, on: bool) -> Result<(), MobileError> {
        self.set(LEARNING_SETTING, if on { "on" } else { "off" })
    }

    /// The keyboard's way in: `heard` is the text Yozma inserted, `written` what the person made
    /// of that same stretch. The words learned just now come back, for a note with Undo.
    pub fn learn_from_rewrite(&self, heard: String, written: String) -> Vec<LearnedWordInfo> {
        self.learned(self.store.observe_rewrite(&heard, &written))
    }

    /// As `learn_from_rewrite`, from the whole field before and after the fix.
    pub fn learn_from_field(&self, inserted: String, before: String, after: String) -> Vec<LearnedWordInfo> {
        self.learned(self.store.observe_edit(&inserted, &before, &after))
    }

    /// Undo for a word just learned: it goes, or only the mishearing it learned, for good.
    pub fn unlearn_word(&self, term: String, heard: String) -> Result<bool, MobileError> {
        let undone = self.store.unlearn(&term, &heard).map_err(|_| MobileError::Server)?;
        if undone {
            self.settings_changed();
        }
        Ok(undone)
    }

    /// Words Yozma was sure of while the plan's dictionary was full, newest first.
    pub fn waiting_words(&self) -> Vec<LearnedWordInfo> {
        let waiting = self.store.waiting_for_room().unwrap_or_default();
        waiting.into_iter().map(|(term, heard)| LearnedWordInfo { term, heard, new_word: true }).collect()
    }

    pub fn accept_waiting_word(&self, term: String, heard: String) -> Result<bool, MobileError> {
        let added = self.store.accept_waiting(&term, &heard).map_err(|error| match error {
            StoreError::DictionaryFull(_) => MobileError::DictionaryFull,
            _ => MobileError::Server,
        })?;
        self.settings_changed();
        Ok(added)
    }

    pub fn dismiss_waiting_word(&self, term: String, heard: String) -> Result<(), MobileError> {
        self.store.dismiss_waiting(&term, &heard).map_err(|_| MobileError::Server)
    }
}

impl Yozma {
    fn learned(&self, words: Vec<LearnedWord>) -> Vec<LearnedWordInfo> {
        if !words.is_empty() {
            self.settings_changed();
        }
        words.into_iter().map(LearnedWordInfo::from).collect()
    }

    /// The running engine reads the dictionary again.
    fn settings_changed(&self) {
        if let Some(running) = self.engine.lock().unwrap().as_ref() {
            let _ = running.sender.send(EngineEvent::SettingsChanged);
        }
    }
}
