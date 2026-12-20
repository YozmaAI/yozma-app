use crate::{
    ApostropheStyle, Options, Script, cyrillic_to_latin, has_cyrillic, latin_to_cyrillic, new_to_legacy_latin, normalize_apostrophes,
    split_words,
};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

const MAX_TERM_CHARS: usize = 64;

/// Uzbek hangs its cases on the end of a word, so `Payme` has to be found in `Paymega` too. Latin
/// and Cyrillic, longest first. No `cha` or `si`: `barcha` is not a form of `Bar`.
pub(crate) const ENDINGS: &[&str] = &[
    "larning",
    "lardan",
    "larni",
    "larga",
    "larda",
    "gacha",
    "dagi",
    "ning",
    "dan",
    "dek",
    "lar",
    "ga",
    "ka",
    "qa",
    "da",
    "ni",
    "ларнинг",
    "лардан",
    "ларни",
    "ларга",
    "ларда",
    "гача",
    "даги",
    "нинг",
    "дан",
    "дек",
    "лар",
    "га",
    "ка",
    "қа",
    "да",
    "ни",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictionaryError {
    Empty,
    TooLong,
    /// Control characters and line breaks are not valid in a term.
    InvalidCharacter,
}

/// Where a term came from, which decides how freely it may be matched and rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TermKind {
    /// Written by the person. It comes out exactly as they typed it, whatever the script.
    #[default]
    User,
    /// An Uzbek name or word from the starting list. It follows the chosen script and apostrophe.
    Word,
    /// A brand from the starting list. It keeps its own spelling everywhere.
    Brand,
}

impl TermKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TermKind::User => "user",
            TermKind::Word => "seed",
            TermKind::Brand => "brand",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "seed" => TermKind::Word,
            "brand" => TermKind::Brand,
            _ => TermKind::User,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictionaryEntry {
    /// The spelling the user wants to see.
    pub term: String,
    /// Mishearings to replace with `term`, for example `peymi` for `Payme`.
    pub sounds_like: Vec<String>,
    pub kind: TermKind,
}

/// Cleans a term and returns its comparison key: lowercase, Latin, one apostrophe form.
/// Two spellings with the same key are the same dictionary entry in either script.
pub fn normalize_term(term: &str) -> Result<(String, String), DictionaryError> {
    let cleaned: String = term.nfc().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        return Err(DictionaryError::Empty);
    }
    if cleaned.chars().count() > MAX_TERM_CHARS {
        return Err(DictionaryError::TooLong);
    }
    if cleaned.chars().any(char::is_control) {
        return Err(DictionaryError::InvalidCharacter);
    }
    Ok((cleaned.clone(), key(&cleaned)))
}

pub(crate) fn key(text: &str) -> String {
    // The 1995 spelling is the comparison form, so keys saved before the new alphabet still match.
    let old = new_to_legacy_latin(text, ApostropheStyle::Ascii);
    let latin = cyrillic_to_latin(&old, ApostropheStyle::Ascii);
    normalize_apostrophes(&latin, ApostropheStyle::Ascii).to_lowercase()
}

/// The spelling to put in the text. Only the starting list's Uzbek words follow the settings.
fn rendered(entry: &DictionaryEntry, options: Options) -> String {
    if entry.kind != TermKind::Word {
        return entry.term.clone();
    }
    match options.script {
        Script::Latin => normalize_apostrophes(&new_to_legacy_latin(&entry.term, ApostropheStyle::Official), options.apostrophe),
        Script::Cyrillic => latin_to_cyrillic(&entry.term),
    }
}

/// `xokimiyat` opening a sentence should still open it with a capital. `iPhone` stays as it is.
fn with_capital_of(said: &str, term: &str) -> String {
    let mut letters = term.chars();
    let (Some(first), second) = (letters.next(), letters.next()) else { return term.to_string() };
    let said_upper = said.chars().next().is_some_and(char::is_uppercase);
    if !said_upper || !first.is_lowercase() || second.is_some_and(char::is_uppercase) {
        return term.to_string();
    }
    first.to_uppercase().chain(term.chars().skip(1)).collect()
}

/// A word in the starting list may be a Russian one too: `Самарканд` in a Russian sentence must not
/// become `Samarqand`, so what it is misheard as only ever applies to words in Latin letters.
struct Replacement {
    tokens: Vec<String>,
    text: String,
    latin_only: bool,
}

fn replacements(entries: &[DictionaryEntry], options: Options) -> Vec<Replacement> {
    let mut out = Vec::new();
    for entry in entries {
        let text = rendered(entry, options);
        let mut add = |variant: &str, latin_only: bool| {
            let tokens = split_keys(variant);
            if !tokens.is_empty() {
                out.push(Replacement { tokens, text: text.clone(), latin_only });
            }
        };
        // A brand that is also an ordinary word only answers to what it was misheard as.
        if entry.kind != TermKind::Brand || !crate::seed::is_common_word(&entry.term) {
            add(&entry.term, false);
            add(&latin_to_cyrillic(&entry.term), false);
            if has_cyrillic(&entry.term) {
                add(&cyrillic_to_latin(&entry.term, ApostropheStyle::Official), false);
            }
        }
        for variant in &entry.sounds_like {
            add(variant, entry.kind == TermKind::Word);
        }
    }
    // Longest first, so a two-word term wins over a one-word term inside it.
    out.sort_by_key(|replacement| std::cmp::Reverse(replacement.tokens.len()));
    out
}

/// Each way of reading `run` as a shorter word plus a case ending, with the ending as it was said.
fn stems_of(run: &str) -> Vec<(String, &str)> {
    let lower = run.to_lowercase();
    if lower.len() != run.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ending in ENDINGS {
        if lower.ends_with(ending) && run.is_char_boundary(run.len() - ending.len()) {
            let stem = &run[..run.len() - ending.len()];
            // `Payme'ga` and `Google-da` keep the mark with the ending.
            let bare = stem.trim_end_matches(|ch| crate::is_apostrophe_like(ch) || ch == '-');
            if !bare.is_empty() {
                out.push((key(bare), &run[bare.len()..]));
            }
        }
    }
    out
}

/// Replaces every known mishearing and script variant with the spelling that belongs in the text,
/// keeping any case ending. Whole words only, so `Ali` never rewrites the inside of `Alisher`.
pub fn apply_dictionary(text: &str, entries: &[DictionaryEntry], options: Options) -> String {
    let all = replacements(entries, options);
    let mut by_first: HashMap<&str, Vec<&Replacement>> = HashMap::new();
    for replacement in &all {
        by_first.entry(replacement.tokens[0].as_str()).or_default().push(replacement);
    }

    let runs = split_words(text);
    let keys: Vec<Option<String>> = runs.iter().map(|(run, is_word)| is_word.then(|| key(run))).collect();
    let stems: Vec<Vec<(String, &str)>> = runs.iter().map(|(run, is_word)| if *is_word { stems_of(run) } else { Vec::new() }).collect();

    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    'outer: while index < runs.len() {
        if let Some(word_key) = &keys[index] {
            let firsts = std::iter::once(word_key.as_str()).chain(stems[index].iter().map(|(stem, _)| stem.as_str()));
            for first in firsts {
                for replacement in by_first.get(first).map_or(&[][..], Vec::as_slice) {
                    if replacement.latin_only && has_cyrillic(runs[index].0) {
                        continue;
                    }
                    if let Some((next, ending)) = match_ending(&runs, &keys, &stems, index, &replacement.tokens) {
                        out.push_str(&with_capital_of(runs[index].0, &replacement.text));
                        out.push_str(ending);
                        index = next;
                        continue 'outer;
                    }
                }
            }
        }
        out.push_str(runs[index].0);
        index += 1;
    }
    out
}

pub(crate) fn split_keys(text: &str) -> Vec<String> {
    split_words(text).into_iter().filter(|(_, is_word)| *is_word).map(|(run, _)| key(run)).collect()
}

/// Matches `tokens` starting at `start`. Between words only whitespace is allowed.
pub(crate) fn match_at(runs: &[(&str, bool)], keys: &[Option<String>], start: usize, tokens: &[String]) -> Option<usize> {
    let mut index = start;
    for (position, token) in tokens.iter().enumerate() {
        if position > 0 {
            let (between, is_word) = runs.get(index)?;
            if *is_word || !between.chars().all(char::is_whitespace) {
                return None;
            }
            index += 1;
        }
        if keys.get(index)?.as_deref() != Some(token.as_str()) {
            return None;
        }
        index += 1;
    }
    Some(index)
}

/// Like `match_at`, but the last word may carry a case ending, which is returned to be kept.
fn match_ending<'a>(
    runs: &[(&str, bool)],
    keys: &[Option<String>],
    stems: &[Vec<(String, &'a str)>],
    start: usize,
    tokens: &[String],
) -> Option<(usize, &'a str)> {
    if let Some(next) = match_at(runs, keys, start, tokens) {
        return Some((next, ""));
    }
    let (last, head) = tokens.split_last()?;
    let at = if head.is_empty() {
        start
    } else {
        let gap = match_at(runs, keys, start, head)?;
        let (between, is_word) = runs.get(gap)?;
        if *is_word || !between.chars().all(char::is_whitespace) {
            return None;
        }
        gap + 1
    };
    let (_, ending) = stems.get(at)?.iter().find(|(stem, _)| stem == last)?;
    Some((at + 1, ending))
}

/// The terms worth biasing the speech model towards: only the person's own, capped by `limit`. The
/// starting list stays out, since speech quality was measured without it and corrections after the
/// fact catch it anyway.
pub fn vocabulary(entries: &[DictionaryEntry], limit: usize) -> Vec<String> {
    user_terms(entries, limit).map(|entry| entry.term.clone()).collect()
}

fn user_terms(entries: &[DictionaryEntry], limit: usize) -> impl Iterator<Item = &DictionaryEntry> {
    let mut sorted: Vec<&DictionaryEntry> = entries.iter().filter(|entry| entry.kind == TermKind::User).collect();
    sorted.sort_by(|a, b| a.term.cmp(&b.term));
    sorted.into_iter().take(limit)
}

/// How the terms `vocabulary` sends were misheard before (learned from fixes or typed in), the
/// latest few of each, so the model can write the term when it hears one of them again.
pub fn heard_as(entries: &[DictionaryEntry], limit: usize) -> Vec<(String, Vec<String>)> {
    const PER_TERM: usize = 5;
    user_terms(entries, limit)
        .filter(|entry| !entry.sounds_like.is_empty())
        .map(|entry| {
            let forms = entry
                .sounds_like
                .iter()
                .rev()
                .filter(|form| !form.trim().is_empty() && form.chars().count() <= MAX_TERM_CHARS)
                .take(PER_TERM)
                .cloned()
                .collect();
            (entry.term.clone(), forms)
        })
        .filter(|(_, forms): &(String, Vec<String>)| !forms.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1995 spelling, which these tests were written in.
    fn legacy() -> Options {
        Options { apostrophe: ApostropheStyle::Official, ..Options::default() }
    }

    fn entry(term: &str, sounds_like: &[&str]) -> DictionaryEntry {
        DictionaryEntry { term: term.into(), sounds_like: sounds_like.iter().map(|s| (*s).into()).collect(), kind: TermKind::User }
    }

    fn apply(text: &str, entries: &[DictionaryEntry]) -> String {
        apply_dictionary(text, entries, legacy())
    }

    fn word(term: &str, sounds_like: &[&str]) -> DictionaryEntry {
        DictionaryEntry { kind: TermKind::Word, ..entry(term, sounds_like) }
    }

    fn brand(term: &str, sounds_like: &[&str]) -> DictionaryEntry {
        DictionaryEntry { kind: TermKind::Brand, ..entry(term, sounds_like) }
    }

    #[test]
    fn terms_are_cleaned_and_keyed_across_scripts() {
        let (term, latin_key) = normalize_term("  Oʻzbekiston   Respublikasi ").unwrap();
        assert_eq!(term, "Oʻzbekiston Respublikasi");
        let (_, cyrillic_key) = normalize_term("Ўзбекистон Республикаси").unwrap();
        assert_eq!(latin_key, cyrillic_key);
        let (_, plain_key) = normalize_term("o'zbekiston respublikasi").unwrap();
        assert_eq!(latin_key, plain_key);
    }

    #[test]
    fn invalid_terms_are_rejected() {
        assert_eq!(normalize_term("   "), Err(DictionaryError::Empty));
        assert_eq!(normalize_term(&"a".repeat(65)), Err(DictionaryError::TooLong));
        assert!(normalize_term(&"a".repeat(64)).is_ok());
    }

    #[test]
    fn mishearings_are_replaced_with_the_users_spelling() {
        let entries = [entry("Payme", &["peymi", "payme"])];
        assert_eq!(apply("Peymi orqali toʻladim.", &entries), "Payme orqali toʻladim.");
        assert_eq!(apply("payme orqali", &entries), "Payme orqali");
    }

    #[test]
    fn what_a_person_typed_comes_out_as_they_typed_it() {
        let entries = [entry("Samarqand", &[])];
        assert_eq!(apply("Самарқанд шаҳри", &entries), "Samarqand шаҳри");
        assert_eq!(apply("samarqand shahri", &entries), "Samarqand shahri");
    }

    #[test]
    fn a_word_from_the_starting_list_follows_the_chosen_script() {
        let cyrillic = Options { script: Script::Cyrillic, ..legacy() };
        let entries = [word("Samarqand", &["samarkand"]), word("Oʻzbekiston", &[])];
        assert_eq!(apply_dictionary("Самарқанд шаҳри", &entries, cyrillic), "Самарқанд шаҳри");
        assert_eq!(apply_dictionary("samarkand shahri", &entries, legacy()), "Samarqand shahri");
        let ascii = Options { apostrophe: ApostropheStyle::Ascii, ..legacy() };
        assert_eq!(apply_dictionary("o'zbekiston", &entries, ascii), "O'zbekiston");
    }

    #[test]
    fn a_brand_keeps_its_own_spelling_in_any_script() {
        let cyrillic = Options { script: Script::Cyrillic, ..legacy() };
        let entries = [brand("Payme", &["пейми"])];
        assert_eq!(apply_dictionary("Пейми орқали", &entries, cyrillic), "Payme орқали");
    }

    #[test]
    fn a_brand_that_is_an_ordinary_word_only_answers_to_its_mishearing() {
        let entries = [brand("Word", &["vord"]), brand("Apple", &["epl"])];
        assert_eq!(apply("a word about an apple", &entries), "a word about an apple");
        assert_eq!(apply("vordda yozdim", &entries), "Wordda yozdim");
    }

    #[test]
    fn a_russian_sentence_keeps_its_own_spelling_of_a_place() {
        let entries = [word("Samarqand", &["samarkand"])];
        assert_eq!(apply("Я поеду в Самарканд", &entries), "Я поеду в Самарканд");
    }

    #[test]
    fn case_endings_stay_on_the_word_they_were_said_with() {
        let entries = [entry("Payme", &["peymi"]), word("Toshkent", &["tashkent"])];
        assert_eq!(apply("Peymiga toʻladim", &entries), "Paymega toʻladim");
        assert_eq!(apply("peymidan oldim", &entries), "Paymedan oldim");
        assert_eq!(apply("tashkentda yashayman", &entries), "Toshkentda yashayman");
        assert_eq!(apply("payme'ga", &entries), "Payme'ga");
        assert_eq!(apply("payme-ga", &entries), "Payme-ga");
    }

    #[test]
    fn a_case_ending_also_works_in_cyrillic_and_on_the_last_of_several_words() {
        let cyrillic = Options { script: Script::Cyrillic, ..legacy() };
        let entries = [word("Toshkent", &[]), brand("Uzum Bank", &[])];
        assert_eq!(apply_dictionary("Тошкентга бордим", &entries, cyrillic), "Тошкентга бордим");
        assert_eq!(apply("uzum bankdan oldim", &entries), "Uzum Bankdan oldim");
    }

    #[test]
    fn a_word_that_merely_begins_with_a_term_is_left_alone() {
        let entries = [entry("Bar", &[])];
        assert_eq!(apply("barcha keldi", &entries), "barcha keldi");
    }

    #[test]
    fn a_lower_case_word_takes_the_capital_of_the_sentence_it_opens() {
        let entries = [word("hokimiyat", &["xokimiyat"]), brand("iPhone", &["ayfon"])];
        assert_eq!(apply("Xokimiyat qarori", &entries), "Hokimiyat qarori");
        assert_eq!(apply("bu xokimiyat qarori", &entries), "bu hokimiyat qarori");
        assert_eq!(apply("Ayfon oldim", &entries), "iPhone oldim");
    }

    #[test]
    fn only_whole_words_match() {
        let entries = [entry("Ali", &[])];
        assert_eq!(apply("Alisher va ali keldi", &entries), "Alisher va Ali keldi");
    }

    #[test]
    fn multi_word_terms_win_over_shorter_ones() {
        let entries = [entry("Uzum", &[]), entry("Uzum Market", &["uzum market"])];
        assert_eq!(apply("uzum market ochildi", &entries), "Uzum Market ochildi");
        assert_eq!(apply("uzum, market", &entries), "Uzum, market");
    }

    #[test]
    fn apostrophe_forms_do_not_block_a_match() {
        let entries = [entry("Gʻafur", &[])];
        assert_eq!(apply("g'afur keldi", &entries), "Gʻafur keldi");
    }

    #[test]
    fn vocabulary_is_the_persons_own_words_and_is_capped() {
        let words = [entry("Payme", &[]), entry("Humo", &[]), entry("Uzum", &[])];
        assert_eq!(vocabulary(&words, 2), vec!["Humo".to_string(), "Payme".to_string()]);
        assert!(vocabulary(&[word("Xiva", &[]), brand("Andijon", &[])], 2).is_empty(), "the starting list stays out");
    }

    #[test]
    fn mishearings_go_with_the_same_terms_newest_first() {
        let many: Vec<&str> = vec!["a1", "a2", "a3", "a4", "a5", "a6"];
        let words = [entry("Payme", &["peymi", "peyme"]), entry("Humo", &[]), entry("Uzum", &many), word("Xiva", &["hiva"])];
        assert_eq!(
            heard_as(&words, 3),
            vec![
                ("Payme".to_string(), vec!["peyme".to_string(), "peymi".to_string()]),
                ("Uzum".to_string(), vec!["a6".into(), "a5".into(), "a4".into(), "a3".into(), "a2".into()])
            ]
        );
        assert!(heard_as(&words, 1).is_empty(), "only for the terms that are sent, and Humo comes first");
    }

    #[test]
    fn the_new_alphabet_renders_terms_and_matches_either_spelling() {
        let new = Options::default();
        let entries = [word("Toshkent", &["tashkent"]), word("Oʻzbekiston", &[])];
        assert_eq!(apply_dictionary("tashkentda yashayman", &entries, new), "Toşkentda yashayman");
        assert_eq!(apply_dictionary("o'zbekiston", &entries, new), "Özbekiston");
        // A term typed in the new alphabet is the same entry as the 1995 spelling.
        assert_eq!(normalize_term("Toşkent").unwrap().1, normalize_term("Toshkent").unwrap().1);
        assert_eq!(normalize_term("Özbek").unwrap().1, "o'zbek");
        assert_eq!(normalize_term("ÖZBEK").unwrap().1, normalize_term("Oʻzbek").unwrap().1);
        let typed_new = [word("Çirçiq", &[])];
        assert_eq!(apply_dictionary("chirchiq", &typed_new, legacy()), "Chirchiq");
        let cyrillic = Options { script: Script::Cyrillic, ..legacy() };
        assert_eq!(apply_dictionary("shahar", &[word("Şahar", &[])], cyrillic), "Шаҳар");
    }

    #[test]
    fn a_long_text_against_the_whole_starting_list_is_quick() {
        let entries: Vec<DictionaryEntry> = crate::seed::seed_entries()
            .map(|(term, sounds_like, kind)| DictionaryEntry {
                term: term.into(),
                sounds_like: sounds_like.iter().map(|s| (*s).into()).collect(),
                kind,
            })
            .collect();
        let text = "peymi orqali toshkentga pul oʻtkazdim va telegramda yozdim. ".repeat(100);
        let started = std::time::Instant::now();
        let out = apply(&text, &entries);
        assert!(out.starts_with("Payme orqali Toshkentga"), "{}", &out[..40]);
        assert!(started.elapsed().as_millis() < 250, "took {:?}", started.elapsed());
    }
}
