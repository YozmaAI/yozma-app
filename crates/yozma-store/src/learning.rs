//! What Yozma does with a fix someone made to a dictation (`yozma_text::find_corrections`): count
//! it, learn it once it is sure enough, keep it for later when the plan's dictionary is full, and
//! take it back on Undo, never to learn it again.
//!
//! Only the word and what was heard are kept, never the text around them, and only on this device:
//! the table here is not sent anywhere. What gets learned joins the dictionary like any word of
//! the person's own, marked as learned, and follows the account from there.

use crate::{Store, StoreError, get_setting, is_personal_word, now_ms, personal_word_count};
use rusqlite::{Connection, OptionalExtension, params};
use yozma_text::{Correction, corrections_between, find_corrections, learns_now, normalize_term};

/// The switch in the Dictionary page and Settings. On unless the person turned it off.
pub const LEARNING_SETTING: &str = "dictionary_learning";
/// What the switch was called before; carried over once so nobody's choice is lost.
const OLD_LEARNING_SETTING: &str = "learn_words";

/// Fixes seen once and not seen again in this long are forgotten.
const FORGET_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// The most fixes remembered at once; the oldest ones that are still waiting go first.
const MAX_REMEMBERED: i64 = 500;
/// The most mishearings one word keeps; the oldest goes first.
const MAX_HEARD: usize = 20;

/// Every fix seen, by the word and what was heard. `state` is `waiting` (seen, not sure yet),
/// `full` (sure, but the plan's dictionary had no room), `learned` (`prior` is the entry's source
/// before, NULL when the word was new) or `rejected` (undone, dismissed or deleted: never again).
/// Created here rather than in the numbered migrations: a table of its own needs no order.
pub(crate) fn ensure_table(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS learn_candidate (
            term_norm TEXT NOT NULL,
            heard_norm TEXT NOT NULL,
            term TEXT NOT NULL,
            heard TEXT NOT NULL,
            seen INTEGER NOT NULL DEFAULT 0,
            state TEXT NOT NULL DEFAULT 'waiting',
            prior TEXT,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (term_norm, heard_norm)
        );",
    )?;
    connection.execute(
        "INSERT OR IGNORE INTO setting (key, value) SELECT ?1, value FROM setting WHERE key = ?2",
        params![LEARNING_SETTING, OLD_LEARNING_SETTING],
    )?;
    connection.execute("DELETE FROM setting WHERE key = ?1", params![OLD_LEARNING_SETTING])?;
    Ok(())
}

/// A word learned just now, for the "Yozma learned" note and its Undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnedWord {
    pub term: String,
    /// What was heard instead, empty when only the spelling was learned (`iPhone`).
    pub heard: String,
    /// False when an existing word only learned another way it gets misheard.
    pub new_word: bool,
}

/// What became of one fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    Learned(LearnedWord),
    /// Seen, and learned when seen again.
    Waiting,
    /// Sure, but the plan's dictionary is full. Kept to offer in the Dictionary page.
    Full,
    /// Known already, or something the person turned down before.
    Ignored,
}

/// What `learn_into` did to the dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// `prior` is the entry's source before, `None` when the word is new.
    Added {
        prior: Option<String>,
        term: String,
        heard: String,
    },
    Full,
    /// Nothing new, or the word may not be learned.
    Known,
    /// The person deleted this word: it does not come back.
    Deleted,
}

/// Lowercase, Latin, one apostrophe: the dictionary's own comparison form.
fn norm(text: &str) -> Option<String> {
    normalize_term(text).ok().map(|(_, norm)| norm)
}

fn split_heard(sounds_like: &str) -> Vec<String> {
    sounds_like.lines().map(str::trim).filter(|form| !form.is_empty()).map(str::to_string).collect()
}

/// Adds `heard` to `term` in the dictionary. A word the person wrote keeps its spelling and stays
/// theirs; a starting word they fixed becomes theirs, as learned; a word they deleted stays deleted.
pub(crate) fn learn_into(connection: &Connection, cap: Option<u32>, term: &str, heard: &str) -> Result<Outcome, StoreError> {
    let (term, term_norm) = normalize_term(term).map_err(|_| StoreError::InvalidTerm)?;
    let heard = heard.split_whitespace().collect::<Vec<_>>().join(" ");
    let heard_norm = norm(&heard);
    // Only a different word is a mishearing; the same letters are only the spelling.
    let alias = heard_norm.as_deref().filter(|key| *key != term_norm).map(|_| heard.clone());
    if let Some(key) = heard_norm.as_deref().filter(|key| *key != term_norm) {
        // A word of the dictionary is nobody's mishearing: `Clarion` must never turn into `Klarion`.
        let is_a_word: bool = connection
            .query_row("SELECT count(*) FROM dictionary_entry WHERE term_norm = ?1 AND deleted_at IS NULL", params![key], |row| {
                row.get::<_, i64>(0)
            })
            .map(|count| count > 0)?;
        if is_a_word {
            return Ok(Outcome::Known);
        }
    }
    let full = || -> Result<bool, StoreError> {
        Ok(match cap {
            Some(limit) => !is_personal_word(connection, &term_norm)? && personal_word_count(connection)? >= limit,
            None => false,
        })
    };
    let now = now_ms() as i64;
    let row: Option<(String, String, Option<i64>)> = connection
        .query_row("SELECT source, sounds_like, deleted_at FROM dictionary_entry WHERE term_norm = ?1", params![term_norm], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let Some((source, sounds_like, deleted_at)) = row else {
        if full()? {
            return Ok(Outcome::Full);
        }
        connection.execute(
            "INSERT INTO dictionary_entry (term, term_norm, sounds_like, source, created_at, updated_at, dirty) VALUES (?1, ?2, ?3, 'learned', ?4, ?4, 1)",
            params![term, term_norm, alias.clone().unwrap_or_default(), now],
        )?;
        return Ok(Outcome::Added { prior: None, term, heard: alias.unwrap_or_default() });
    };
    if deleted_at.is_some() {
        return Ok(Outcome::Deleted);
    }
    let mut forms = split_heard(&sounds_like);
    let already = alias.as_deref().is_none_or(|alias| forms.iter().any(|form| norm(form) == norm(alias)));
    let starting_word = source != "user" && source != "learned";
    if already {
        return Ok(Outcome::Known);
    }
    let alias = alias.unwrap_or_default();
    forms.push(alias.clone());
    if forms.len() > MAX_HEARD {
        forms.drain(..forms.len() - MAX_HEARD);
    }
    if starting_word {
        // A starting word fixed becomes the person's own, spelt as they wrote it, so they can see
        // and remove what was learned. Like any word of their own, the plan's limit counts it.
        if full()? {
            return Ok(Outcome::Full);
        }
        connection.execute(
            "UPDATE dictionary_entry SET term = ?1, sounds_like = ?2, source = 'learned', updated_at = ?3, dirty = 1 WHERE term_norm = ?4",
            params![term, forms.join("\n"), now, term_norm],
        )?;
        return Ok(Outcome::Added { prior: Some(source), term, heard: alias });
    }
    connection.execute(
        "UPDATE dictionary_entry SET sounds_like = ?1, updated_at = ?2, dirty = 1 WHERE term_norm = ?3",
        params![forms.join("\n"), now, term_norm],
    )?;
    // The entry keeps the person's spelling, which is what the note shows.
    let kept: String =
        connection.query_row("SELECT term FROM dictionary_entry WHERE term_norm = ?1", params![term_norm], |row| row.get(0))?;
    Ok(Outcome::Added { prior: Some(source), term: kept, heard: alias })
}

/// One fix as it is remembered: by its keys, with the spelling to show.
struct Fix<'a> {
    term_norm: &'a str,
    heard_norm: &'a str,
    term: &'a str,
    heard: &'a str,
}

fn remember(connection: &Connection, fix: &Fix<'_>, seen: i64, state: &str, prior: Option<&str>) -> rusqlite::Result<()> {
    let Fix { term_norm, heard_norm, term, heard } = *fix;
    connection.execute(
        "INSERT INTO learn_candidate (term_norm, heard_norm, term, heard, seen, state, prior, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (term_norm, heard_norm) DO UPDATE SET term = ?3, heard = ?4, seen = ?5, state = ?6, prior = ?7, updated_at = ?8",
        params![term_norm, heard_norm, term, heard, seen, state, prior, now_ms() as i64],
    )?;
    Ok(())
}

fn forget_old(connection: &Connection) -> rusqlite::Result<()> {
    let cutoff = now_ms() as i64 - FORGET_AFTER_MS;
    connection.execute("DELETE FROM learn_candidate WHERE state = 'waiting' AND updated_at < ?1", params![cutoff])?;
    connection.execute(
        "DELETE FROM learn_candidate WHERE rowid IN (
             SELECT rowid FROM learn_candidate WHERE state IN ('waiting', 'full') ORDER BY updated_at DESC LIMIT -1 OFFSET ?1)",
        params![MAX_REMEMBERED],
    )?;
    Ok(())
}

/// The key a fix is remembered under: the word's own, and what was heard (or the word's again
/// when only the spelling was learned).
fn keys(term: &str, heard: &str) -> Option<(String, String)> {
    let term_norm = norm(term)?;
    let heard_norm = norm(heard).unwrap_or_else(|| term_norm.clone());
    Some((term_norm, heard_norm))
}

impl Store {
    /// Whether learning from fixes is switched on. On unless the person turned it off.
    pub fn learning_on(&self) -> bool {
        get_setting(&self.reader.lock().unwrap(), LEARNING_SETTING).ok().flatten().as_deref() != Some("off")
    }

    /// Turns learning from fixes on or off. Off stops the next watch; what was learned stays.
    pub fn set_learning(&self, on: bool) -> Result<(), StoreError> {
        self.set_setting(LEARNING_SETTING, if on { "on" } else { "off" })
    }

    /// Everything a watch of the field found: `inserted` is what Yozma put in, `before` the field
    /// right after, `after` the same field later. Only the words learned just now come back, for
    /// the "Yozma learned" note and its Undo; nothing at all while learning is off.
    pub fn observe_edit(&self, inserted: &str, before: &str, after: &str) -> Vec<LearnedWord> {
        self.observe_all(find_corrections(inserted, before, after))
    }

    /// As `observe_edit`, for a caller that already knows what the inserted text became, such as
    /// the phone's own keyboard, which sees its own field and needs no reading back.
    pub fn observe_rewrite(&self, heard: &str, written: &str) -> Vec<LearnedWord> {
        self.observe_all(corrections_between(heard, written))
    }

    fn observe_all(&self, fixes: Vec<Correction>) -> Vec<LearnedWord> {
        if fixes.is_empty() || !self.learning_on() {
            return Vec::new();
        }
        let mut learned = Vec::new();
        for fix in &fixes {
            match self.observe_correction(fix) {
                Ok(Observed::Learned(word)) => learned.push(word),
                Ok(_) => {}
                Err(error) => log::warn!("could not learn a word: {error}"),
            }
        }
        learned
    }

    /// Counts a fix someone made, and learns it once `yozma_text::learns_now` says it is sure.
    /// Nothing happens while learning is switched off.
    pub fn observe_correction(&self, fix: &Correction) -> Result<Observed, StoreError> {
        if !self.learning_on() {
            return Ok(Observed::Ignored);
        }
        let Some((term_norm, heard_norm)) = keys(&fix.written, &fix.heard) else { return Ok(Observed::Ignored) };
        let reader = self.reader.lock().unwrap();
        forget_old(&reader)?;
        let known: Option<(i64, String)> = reader
            .query_row(
                "SELECT seen, state FROM learn_candidate WHERE term_norm = ?1 AND heard_norm = ?2",
                params![term_norm, heard_norm],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((_, state)) = &known
            && (state == "rejected" || state == "learned")
        {
            return Ok(Observed::Ignored);
        }
        let seen = known.map_or(0, |(seen, _)| seen) + 1;
        if !learns_now(fix.confidence, u32::try_from(seen).unwrap_or(u32::MAX)) {
            remember(
                &reader,
                &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term: &fix.written, heard: &fix.heard },
                seen,
                "waiting",
                None,
            )?;
            return Ok(Observed::Waiting);
        }
        let observed = match learn_into(&reader, self.dictionary_cap(), &fix.written, &fix.heard)? {
            Outcome::Added { prior, term, heard } => {
                remember(
                    &reader,
                    &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term: &term, heard: &fix.heard },
                    seen,
                    "learned",
                    prior.as_deref(),
                )?;
                Observed::Learned(LearnedWord { term, heard, new_word: prior.is_none() })
            }
            Outcome::Full => {
                remember(
                    &reader,
                    &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term: &fix.written, heard: &fix.heard },
                    seen,
                    "full",
                    None,
                )?;
                Observed::Full
            }
            Outcome::Known => {
                reader.execute("DELETE FROM learn_candidate WHERE term_norm = ?1 AND heard_norm = ?2", params![term_norm, heard_norm])?;
                Observed::Ignored
            }
            Outcome::Deleted => {
                remember(
                    &reader,
                    &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term: &fix.written, heard: &fix.heard },
                    seen,
                    "rejected",
                    None,
                )?;
                Observed::Ignored
            }
        };
        drop(reader);
        if matches!(observed, Observed::Learned(_)) {
            self.library_changed();
        }
        Ok(observed)
    }

    /// Undo for something just learned: a new word goes, a mishearing added to a word comes off it.
    /// Either way the same fix is never learned again. False when there was nothing to undo.
    pub fn unlearn(&self, term: &str, heard: &str) -> Result<bool, StoreError> {
        let Some((term_norm, heard_norm)) = keys(term, heard) else { return Ok(false) };
        let reader = self.reader.lock().unwrap();
        let learned: Option<Option<String>> = reader
            .query_row(
                "SELECT prior FROM learn_candidate WHERE term_norm = ?1 AND heard_norm = ?2 AND state = 'learned'",
                params![term_norm, heard_norm],
                |row| row.get(0),
            )
            .optional()?;
        let Some(prior) = learned else { return Ok(false) };
        remember(&reader, &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term, heard }, 0, "rejected", None)?;
        let now = now_ms() as i64;
        if prior.is_none() {
            reader.execute(
                "UPDATE dictionary_entry SET deleted_at = ?1, updated_at = ?1, dirty = 1 WHERE term_norm = ?2 AND deleted_at IS NULL",
                params![now, term_norm],
            )?;
        } else {
            let sounds_like: Option<String> = reader
                .query_row(
                    "SELECT sounds_like FROM dictionary_entry WHERE term_norm = ?1 AND deleted_at IS NULL",
                    params![term_norm],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(sounds_like) = sounds_like {
                let kept: Vec<String> =
                    split_heard(&sounds_like).into_iter().filter(|form| norm(form).as_deref() != Some(heard_norm.as_str())).collect();
                reader.execute(
                    "UPDATE dictionary_entry SET sounds_like = ?1, updated_at = ?2, dirty = 1 WHERE term_norm = ?3",
                    params![kept.join("\n"), now, term_norm],
                )?;
            }
        }
        drop(reader);
        self.library_changed();
        Ok(true)
    }

    /// Words Yozma was sure of but had no room for on this plan, newest first: (word, heard).
    pub fn waiting_for_room(&self) -> Result<Vec<(String, String)>, StoreError> {
        let reader = self.reader.lock().unwrap();
        let mut statement =
            reader.prepare("SELECT term, heard FROM learn_candidate WHERE state = 'full' ORDER BY updated_at DESC LIMIT 20")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The person adds a word that was waiting for room. `DictionaryFull` while there is still none.
    pub fn accept_waiting(&self, term: &str, heard: &str) -> Result<bool, StoreError> {
        let Some((term_norm, heard_norm)) = keys(term, heard) else { return Ok(false) };
        let reader = self.reader.lock().unwrap();
        let outcome = learn_into(&reader, self.dictionary_cap(), term, heard)?;
        match outcome {
            Outcome::Added { prior, term, .. } => {
                remember(
                    &reader,
                    &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term: &term, heard },
                    1,
                    "learned",
                    prior.as_deref(),
                )?;
            }
            Outcome::Full => return Err(StoreError::DictionaryFull(self.dictionary_cap().unwrap_or(0))),
            Outcome::Known | Outcome::Deleted => {
                reader.execute("DELETE FROM learn_candidate WHERE term_norm = ?1 AND heard_norm = ?2", params![term_norm, heard_norm])?;
                return Ok(false);
            }
        }
        drop(reader);
        self.library_changed();
        Ok(true)
    }

    /// The person does not want a word that was waiting for room: it is not offered or learned again.
    pub fn dismiss_waiting(&self, term: &str, heard: &str) -> Result<(), StoreError> {
        let Some((term_norm, heard_norm)) = keys(term, heard) else { return Ok(()) };
        remember(&self.reader.lock().unwrap(), &Fix { term_norm: &term_norm, heard_norm: &heard_norm, term, heard }, 0, "rejected", None)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::store_in_own_dir;
    use yozma_core::ports::SessionStore;
    use yozma_text::Confidence;

    fn fix(heard: &str, written: &str, confidence: Confidence) -> Correction {
        Correction { heard: heard.into(), written: written.into(), confidence }
    }

    fn sure(heard: &str, written: &str) -> Correction {
        fix(heard, written, Confidence::High)
    }

    fn entry(store: &Store, term: &str) -> Option<yozma_text::DictionaryEntry> {
        store.dictionary().into_iter().find(|entry| entry.term == term)
    }

    #[test]
    fn a_sure_fix_is_learned_at_once_and_marked() {
        let (store, _dir) = store_in_own_dir("learning-sure");
        let observed = store.observe_correction(&sure("klarion", "Clarion")).unwrap();
        assert_eq!(observed, Observed::Learned(LearnedWord { term: "Clarion".into(), heard: "klarion".into(), new_word: true }));
        assert_eq!(entry(&store, "Clarion").unwrap().sounds_like, vec!["klarion".to_string()]);
        assert_eq!(store.learned_terms().unwrap(), vec!["Clarion".to_string()]);
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Ignored, "only once");
    }

    #[test]
    fn a_plain_fix_waits_to_be_seen_twice() {
        let (store, _dir) = store_in_own_dir("learning-twice");
        let plain = fix("brokkoli", "brokoli", Confidence::Medium);
        assert_eq!(store.observe_correction(&plain).unwrap(), Observed::Waiting);
        assert!(entry(&store, "brokoli").is_none(), "nothing in the dictionary yet");
        assert!(matches!(store.observe_correction(&plain).unwrap(), Observed::Learned(_)));
        assert_eq!(entry(&store, "brokoli").unwrap().sounds_like, vec!["brokkoli".to_string()]);
    }

    #[test]
    fn another_mishearing_joins_the_word_already_there() {
        let (store, _dir) = store_in_own_dir("learning-more");
        store.observe_correction(&sure("klarion", "Clarion")).unwrap();
        let observed = store.observe_correction(&sure("klarian", "Clarion")).unwrap();
        assert_eq!(observed, Observed::Learned(LearnedWord { term: "Clarion".into(), heard: "klarian".into(), new_word: false }));
        assert_eq!(entry(&store, "Clarion").unwrap().sounds_like, vec!["klarion".to_string(), "klarian".to_string()]);
    }

    #[test]
    fn the_persons_own_word_keeps_its_spelling_and_stays_theirs() {
        let (store, _dir) = store_in_own_dir("learning-own");
        store.add_term("PayMe", &["peymi".into()]).unwrap();
        let observed = store.observe_correction(&sure("paymi", "Payme")).unwrap();
        assert_eq!(observed, Observed::Learned(LearnedWord { term: "PayMe".into(), heard: "paymi".into(), new_word: false }));
        assert_eq!(entry(&store, "PayMe").unwrap().sounds_like, vec!["peymi".to_string(), "paymi".to_string()]);
        assert!(store.learned_terms().unwrap().is_empty(), "still the person's own, not learned");
        assert_eq!(store.observe_correction(&sure("peymi", "Payme")).unwrap(), Observed::Ignored, "known already");
    }

    #[test]
    fn a_starting_word_fixed_becomes_the_persons_own() {
        let (store, _dir) = store_in_own_dir("learning-seed");
        let before = store.personal_word_count().unwrap();
        assert!(entry(&store, "Payme").is_some(), "Payme is in the starting list");
        assert!(matches!(
            store.observe_correction(&sure("peymii", "Payme")).unwrap(),
            Observed::Learned(LearnedWord { new_word: false, .. })
        ));
        assert!(entry(&store, "Payme").unwrap().sounds_like.contains(&"peymii".to_string()));
        assert_eq!(store.personal_word_count().unwrap(), before + 1, "shown and counted as their own now");
        assert!(store.learned_terms().unwrap().contains(&"Payme".to_string()));
    }

    #[test]
    fn a_word_of_the_dictionary_is_never_a_mishearing() {
        let (store, _dir) = store_in_own_dir("learning-word");
        store.add_term("Clarion", &[]).unwrap();
        assert_eq!(store.observe_correction(&sure("Clarion", "Klarion")).unwrap(), Observed::Ignored);
        assert!(entry(&store, "Klarion").is_none());
    }

    #[test]
    fn a_deleted_word_does_not_come_back() {
        let (store, _dir) = store_in_own_dir("learning-deleted");
        store.add_term("Yozma", &[]).unwrap();
        store.delete_term("Yozma").unwrap();
        assert_eq!(store.observe_correction(&sure("yozmo", "Yozma")).unwrap(), Observed::Ignored);
        assert_eq!(store.observe_correction(&sure("yozmo", "Yozma")).unwrap(), Observed::Ignored, "and is not tried again");
        assert!(entry(&store, "Yozma").is_none());
    }

    #[test]
    fn undo_takes_a_new_word_away_for_good() {
        let (store, _dir) = store_in_own_dir("learning-undo");
        store.observe_correction(&sure("klarion", "Clarion")).unwrap();
        assert!(store.unlearn("Clarion", "klarion").unwrap());
        assert!(entry(&store, "Clarion").is_none());
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Ignored, "never learned again");
        assert!(!store.unlearn("Clarion", "klarion").unwrap(), "nothing left to undo");
    }

    #[test]
    fn undo_takes_only_the_mishearing_off_a_word_already_there() {
        let (store, _dir) = store_in_own_dir("learning-undo-alias");
        store.add_term("Payme", &["peymi".into()]).unwrap();
        store.observe_correction(&sure("paymi", "Payme")).unwrap();
        assert!(store.unlearn("Payme", "paymi").unwrap());
        assert_eq!(entry(&store, "Payme").unwrap().sounds_like, vec!["peymi".to_string()], "the word and its own mishearing stay");
        assert_eq!(store.observe_correction(&sure("paymi", "Payme")).unwrap(), Observed::Ignored);
    }

    #[test]
    fn on_a_full_free_plan_the_fix_waits_for_room() {
        let (store, _dir) = store_in_own_dir("learning-full");
        store.add_term("Aziz", &[]).unwrap();
        store.set_dictionary_cap(Some(1));
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Full);
        assert!(entry(&store, "Clarion").is_none(), "nothing added over the limit");
        assert_eq!(store.waiting_for_room().unwrap(), vec![("Clarion".to_string(), "klarion".to_string())]);
        assert!(matches!(store.accept_waiting("Clarion", "klarion"), Err(StoreError::DictionaryFull(1))));

        // A word already there still learns how it is misheard: that takes no room.
        assert!(matches!(store.observe_correction(&sure("aziiz", "Aziz")).unwrap(), Observed::Learned(_)));

        store.delete_term("Aziz").unwrap();
        assert!(store.accept_waiting("Clarion", "klarion").unwrap());
        assert_eq!(entry(&store, "Clarion").unwrap().sounds_like, vec!["klarion".to_string()]);
        assert!(store.waiting_for_room().unwrap().is_empty());
        assert!(store.unlearn("Clarion", "klarion").unwrap(), "what was accepted can be undone too");
    }

    #[test]
    fn a_dismissed_word_is_not_offered_or_learned_again() {
        let (store, _dir) = store_in_own_dir("learning-dismiss");
        store.set_dictionary_cap(Some(0));
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Full);
        store.dismiss_waiting("Clarion", "klarion").unwrap();
        assert!(store.waiting_for_room().unwrap().is_empty());
        store.set_dictionary_cap(None);
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Ignored);
    }

    #[test]
    fn a_spelling_alone_is_learned_without_a_mishearing() {
        let (store, _dir) = store_in_own_dir("learning-spelling");
        let observed = store.observe_correction(&sure("kanalbot", "KanalBot")).unwrap();
        assert_eq!(observed, Observed::Learned(LearnedWord { term: "KanalBot".into(), heard: String::new(), new_word: true }));
        assert!(entry(&store, "KanalBot").unwrap().sounds_like.is_empty());
        assert!(store.unlearn("KanalBot", "kanalbot").unwrap());
        // A starting brand already has its capitals: nothing to learn.
        assert_eq!(store.observe_correction(&sure("iphone", "iPhone")).unwrap(), Observed::Ignored);
    }

    #[test]
    fn learning_can_be_switched_off() {
        let (store, _dir) = store_in_own_dir("learning-switch");
        assert!(store.learning_on());
        store.set_learning(false).unwrap();
        assert!(!store.learning_on());
        assert_eq!(store.observe_correction(&sure("klarion", "Clarion")).unwrap(), Observed::Ignored, "nothing counted");
        assert!(store.observe_edit("Men klarion bilan", "Men klarion bilan", "Men Clarion bilan").is_empty());
        assert!(entry(&store, "Clarion").is_none());
        store.set_learning(true).unwrap();
        assert_eq!(store.observe_edit("Men klarion bilan", "Men klarion bilan", "Men Clarion bilan").len(), 1);
    }

    #[test]
    fn the_old_switch_carries_over_once() {
        let (store, dir) = store_in_own_dir("learning-old-switch");
        store.set_setting(OLD_LEARNING_SETTING, "off").unwrap();
        drop(store);
        let store = crate::tests::open_store(&dir.join("yozma.db"));
        assert!(!store.learning_on(), "someone who turned it off keeps it off");
        assert_eq!(store.hub_setting(OLD_LEARNING_SETTING).unwrap(), None);
    }

    #[test]
    fn a_field_watched_after_a_dictation_teaches_the_fixed_word() {
        let (store, _dir) = store_in_own_dir("learning-edit");
        let inserted = "Bugun klarion orqali yozdim.";
        let before = format!("Salom! {inserted}");
        let after = "Salom! Bugun Clarion orqali yozdim.";
        let learned = store.observe_edit(inserted, &before, after);
        assert_eq!(learned, vec![LearnedWord { term: "Clarion".into(), heard: "klarion".into(), new_word: true }]);
        assert!(store.learned_terms().unwrap().contains(&"Clarion".to_string()));
        // The keyboard's way in finds the same fix, and it is known already.
        assert!(store.observe_rewrite(inserted, "Bugun Clarion orqali yozdim.").is_empty());
        // Text around the dictation that changed means the field is not the dictation's any more.
        assert!(store.observe_edit("Men aziiz bilan", "Men aziiz bilan", "Boshqa matn").is_empty());
    }

    #[test]
    fn learned_words_follow_the_account_and_the_rest_stays_here() {
        let (store, _dir) = store_in_own_dir("learning-sync");
        store.observe_correction(&sure("klarion", "Clarion")).unwrap();
        let dirty: i64 = store
            .reader
            .lock()
            .unwrap()
            .query_row("SELECT dirty FROM dictionary_entry WHERE term = 'Clarion'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(dirty, 1, "sent with the person's own words");
        let remembered: i64 = store.reader.lock().unwrap().query_row("SELECT count(*) FROM learn_candidate", [], |row| row.get(0)).unwrap();
        assert_eq!(remembered, 1, "only the word and what was heard");
    }
}
