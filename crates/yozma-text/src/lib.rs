//! Uzbek text layer for Yozma.
//!
//! Speech models do not reliably choose Latin or Cyrillic for Uzbek and cannot be
//! instructed to, so everything here runs after transcription. It is deterministic
//! and offline; only sentences flagged as ambiguous are worth sending to an LLM.

mod apostrophe;
mod classify;
mod cleanup;
mod dictionary;
mod learn;
mod newalpha;
mod normalize;
mod profile;
mod remind;
mod search;
mod seed;
mod snippets;
mod style;
mod translit;

pub use apostrophe::{ApostropheStyle, normalize_apostrophes};
pub use classify::{Language, classify_cyrillic_word, classify_latin_word};
pub use cleanup::{clean_up_light, clean_up_plain, one_line};
pub use dictionary::{DictionaryEntry, DictionaryError, TermKind, apply_dictionary, heard_as, normalize_term, vocabulary};
pub use learn::{
    Confidence, Correction, Look, corrections, corrections_between, edited_span, find_corrections, follow, holds_dictation, learns_now,
};
pub use newalpha::{legacy_to_new_latin, new_to_legacy_latin};
pub use normalize::{Normalized, Options, RussianWords, Script, normalize_transcript};
pub use profile::{TextProfile, text_profile};
pub use remind::{LocalTime, Repeat, SpokenTime, find_spoken_time};
pub use search::{ExcerptPart, Query as SearchQuery};
pub use seed::seed_entries;
pub use snippets::{SNIPPET_THRESHOLD, Snippet, SnippetMatch, apply_snippets, find_snippet};
pub use style::{TextStyle, apply_style};
pub use translit::{answer_to_cyrillic, cyrillic_to_latin, latin_to_cyrillic, mend_mixed_cyrillic, mend_mixed_words};

/// Rewrites the first letter of each sentence. A dot counts only with a space after it, so
/// `my.gov.uz` and `3.5` stay whole, and a word with capitals further on (`iPhone`, `USB`) stays too.
pub(crate) fn map_sentence_starts(text: &str, change: impl Fn(char, &mut String)) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_start = true;
    let mut after_end = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() && after_end {
            at_start = true;
            after_end = false;
        }
        if at_start && ch.is_alphabetic() {
            at_start = false;
            if chars.peek().is_some_and(|next| next.is_uppercase()) {
                out.push(ch);
            } else {
                change(ch, &mut out);
            }
            continue;
        }
        if ch.is_alphanumeric() {
            at_start = false;
            after_end = false;
        }
        out.push(ch);
        if matches!(ch, '.' | '!' | '?' | '…') {
            after_end = true;
        }
    }
    out
}

/// Splits text into runs of word characters and everything else, in order.
pub(crate) fn split_words(text: &str) -> Vec<(&str, bool)> {
    let mut runs = Vec::new();
    let mut start = 0;
    let mut current: Option<bool> = None;
    for (index, ch) in text.char_indices() {
        let is_word = ch.is_alphanumeric() || is_apostrophe_like(ch) || ch == '-';
        match current {
            Some(state) if state == is_word => {}
            Some(state) => {
                runs.push((&text[start..index], state));
                start = index;
                current = Some(is_word);
            }
            None => current = Some(is_word),
        }
    }
    if let Some(state) = current {
        runs.push((&text[start..], state));
    }
    runs
}

pub(crate) fn is_apostrophe_like(ch: char) -> bool {
    matches!(ch, '\'' | '`' | '´' | '‘' | '’' | 'ʼ' | 'ʻ' | 'ʹ' | '′' | 'ʽ')
}

pub(crate) fn is_cyrillic(ch: char) -> bool {
    matches!(ch, '\u{0400}'..='\u{04FF}')
}

pub(crate) fn has_cyrillic(text: &str) -> bool {
    text.chars().any(is_cyrillic)
}

pub(crate) fn has_latin_letter(text: &str) -> bool {
    text.chars().any(|ch| ch.is_ascii_alphabetic() || matches!(ch, 'ö' | 'Ö' | 'ğ' | 'Ğ' | 'ş' | 'Ş' | 'ç' | 'Ç'))
}
