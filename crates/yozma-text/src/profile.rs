//! What someone's own dictations say about how they speak: the word they use most, a phrase they
//! keep coming back to, how long their sentences run. Worked out on the computer from the history
//! it keeps, and nothing of it leaves the computer.
//!
//! Small words that everybody uses ("va", "bu", "и", "the") say nothing about a person, so they
//! never win on their own. A word or phrase has to come back in several dictations to count.

use crate::{ApostropheStyle, cyrillic_to_latin, is_apostrophe_like, new_to_legacy_latin};
use std::collections::{HashMap, HashSet};

/// A word or phrase has to turn up in at least this many dictations.
const MIN_DICTATIONS: u32 = 3;
const MIN_WORD_CHARS: usize = 3;
const LONGEST_PHRASE: usize = 3;

/// Uzbek and English in Latin letters; Uzbek in Cyrillic is checked after turning it into Latin.
const STOP_LATIN: &[&str] = &[
    "va", "bu", "u", "men", "sen", "siz", "biz", "ular", "ham", "bilan", "uchun", "deb", "esa", "lekin", "ammo", "yoki", "bir", "shu",
    "endi", "hali", "ana", "mana", "ha", "yo'q", "yoq", "emas", "edi", "ekan", "bor", "kerak", "mumkin", "qilib", "qildi", "qilish",
    "qiling", "bo'ladi", "boladi", "bo'lsa", "bolsa", "bo'lib", "bolib", "bo'lgan", "bolgan", "nima", "qanday", "qachon", "qayerda",
    "nega", "chunki", "agar", "lekin", "juda", "eng", "hamma", "har", "o'sha", "osha", "unda", "bunda", "shunda", "keyin", "oldin",
    "menga", "sizga", "unga", "bizga", "meni", "sizni", "uni", "mening", "sizning", "uning", "ee", "mm", "xo'sh", "xosh", "ok", "okay",
    "the", "and", "for", "that", "this", "with", "you", "are", "was", "but", "not", "have", "has", "had", "his", "her", "its", "our",
    "they", "them", "she", "him", "can", "will", "just", "what", "when", "how", "all", "from", "your", "about", "there", "then", "also",
    "into", "out", "yes", "one", "would", "could", "should", "been", "were", "which", "who", "a", "an", "of", "to", "in", "on", "at", "is",
    "it", "be", "as", "or", "so", "if", "i", "we", "me", "my", "do", "no", "by", "up",
];

const STOP_RUSSIAN: &[&str] = &[
    "и",
    "в",
    "не",
    "на",
    "что",
    "это",
    "как",
    "с",
    "а",
    "я",
    "он",
    "она",
    "они",
    "мы",
    "вы",
    "ты",
    "но",
    "по",
    "к",
    "у",
    "же",
    "так",
    "из",
    "за",
    "от",
    "то",
    "все",
    "всё",
    "был",
    "была",
    "было",
    "были",
    "его",
    "её",
    "ее",
    "их",
    "мне",
    "меня",
    "там",
    "тут",
    "вот",
    "для",
    "да",
    "нет",
    "ну",
    "или",
    "если",
    "уже",
    "ещё",
    "еще",
    "бы",
    "ли",
    "только",
    "когда",
    "чтобы",
    "потом",
    "тоже",
    "очень",
];

/// The parts of a text profile that need the words themselves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextProfile {
    pub dictations: u32,
    pub words: u32,
    pub sentences: u32,
    /// The word used most, as it was written, with the number of dictations it was in.
    pub top_word: Option<(String, u32)>,
    /// Two or three words said together most often, with the number of dictations.
    pub catchphrase: Option<(String, u32)>,
}

/// The same word however it was written: either alphabet, any apostrophe, any case.
fn key_of(word: &str) -> String {
    let lower: String = new_to_legacy_latin(&word.to_lowercase(), ApostropheStyle::Ascii)
        .chars()
        .map(|ch| if is_apostrophe_like(ch) { '\'' } else { ch })
        .collect();
    if lower.chars().any(|ch| matches!(ch, '\u{0400}'..='\u{04FF}')) && !STOP_RUSSIAN.contains(&lower.as_str()) {
        let latin = cyrillic_to_latin(&lower, ApostropheStyle::Ascii);
        // Russian words stay as they are; only Uzbek ones read the same in Latin.
        if latin.is_ascii() || latin.chars().all(|ch| ch.is_ascii() || is_apostrophe_like(ch)) {
            return latin.chars().map(|ch| if is_apostrophe_like(ch) { '\'' } else { ch }).collect();
        }
    }
    lower
}

fn is_stop(key: &str) -> bool {
    STOP_LATIN.contains(&key) || STOP_RUSSIAN.contains(&key)
}

/// A word without the punctuation around it. Apostrophes inside a word belong to it.
fn bare(word: &str) -> &str {
    word.trim_matches(|ch: char| !ch.is_alphanumeric() && !(is_apostrophe_like(ch))).trim_matches(|ch: char| is_apostrophe_like(ch))
}

/// Sentences of words, each word as (key, as written). A comma also ends a phrase.
fn phrases(text: &str) -> Vec<Vec<(String, String)>> {
    let mut out = vec![Vec::new()];
    for raw in text.split_whitespace() {
        let word = bare(raw);
        if !word.is_empty() && word.chars().any(char::is_alphabetic) {
            out.last_mut().unwrap().push((key_of(word), word.to_lowercase()));
        }
        if raw.ends_with(['.', '!', '?', '…', ',', ';', ':']) {
            out.push(Vec::new());
        }
    }
    out.retain(|phrase| !phrase.is_empty());
    out
}

fn sentence_count(text: &str) -> u32 {
    text.split(['.', '!', '?', '…', '\n']).filter(|part| part.split_whitespace().any(|word| word.chars().any(char::is_alphabetic))).count()
        as u32
}

/// The winner by dictations, then by length, then alphabetically, so the answer never flickers.
fn best(counts: HashMap<String, (String, u32)>) -> Option<(String, u32)> {
    counts
        .into_values()
        .filter(|(_, count)| *count >= MIN_DICTATIONS)
        .max_by(|(a, count_a), (b, count_b)| count_a.cmp(count_b).then(a.split(' ').count().cmp(&b.split(' ').count())).then(b.cmp(a)))
}

pub fn text_profile<'a>(texts: impl IntoIterator<Item = &'a str>) -> TextProfile {
    let mut profile = TextProfile::default();
    let mut words: HashMap<String, (String, u32)> = HashMap::new();
    let mut runs: HashMap<String, (String, u32)> = HashMap::new();
    for text in texts {
        let found = phrases(text);
        if found.is_empty() {
            continue;
        }
        profile.dictations += 1;
        profile.sentences += sentence_count(text).max(1);
        let mut seen_words = HashSet::new();
        let mut seen_runs = HashSet::new();
        for phrase in &found {
            profile.words += phrase.len() as u32;
            for (key, written) in phrase {
                if key.chars().count() >= MIN_WORD_CHARS
                    && !is_stop(key)
                    && !key.chars().all(|ch| ch.is_numeric())
                    && seen_words.insert(key.clone())
                {
                    words.entry(key.clone()).or_insert_with(|| (written.clone(), 0)).1 += 1;
                }
            }
            for size in 2..=LONGEST_PHRASE {
                for window in phrase.windows(size) {
                    // A small word may sit in the middle ("ish va dam"), never at either end.
                    if is_stop(&window[0].0) || is_stop(&window[size - 1].0) {
                        continue;
                    }
                    let key = window.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>().join(" ");
                    if seen_runs.insert(key.clone()) {
                        let written = window.iter().map(|(_, written)| written.as_str()).collect::<Vec<_>>().join(" ");
                        runs.entry(key).or_insert_with(|| (written, 0)).1 += 1;
                    }
                }
            }
        }
    }
    profile.top_word = best(words);
    profile.catchphrase = best(runs);
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_words_never_win() {
        let profile = text_profile(["Va bu va u va men.", "Va bu loyiha.", "Va bu loyiha tayyor.", "Va loyiha."]);
        assert_eq!(profile.top_word, Some(("loyiha".into(), 3)));
    }

    #[test]
    fn a_word_counts_once_per_dictation_and_must_come_back() {
        let profile = text_profile(["Payme Payme Payme Payme", "Salom"]);
        assert_eq!(profile.top_word, None, "four times in one dictation is not a habit");
    }

    #[test]
    fn either_alphabet_and_any_apostrophe_is_the_same_word() {
        let profile = text_profile(["Oʻzbekiston zoʻr", "o'zbekiston", "Ўзбекистон гўзал"]);
        assert_eq!(profile.top_word.map(|(_, count)| count), Some(3));
    }

    #[test]
    fn a_catchphrase_is_said_in_several_dictations() {
        let profile = text_profile([
            "Xullas, ishni tezroq bitiramiz.",
            "Ertaga uchrashamiz, xullas ishni tezroq bitiramiz.",
            "Xullas ishni tezroq bitiramiz, boshqa gap yo'q.",
            "Hech narsa.",
        ]);
        assert_eq!(profile.catchphrase, Some(("ishni tezroq bitiramiz".into(), 3)));
    }

    #[test]
    fn a_phrase_does_not_run_across_a_comma_or_a_full_stop() {
        let profile = text_profile(["Salom. Dunyo keng", "Salom, dunyo keng", "Salom! Dunyo keng"]);
        assert_eq!(profile.catchphrase, Some(("dunyo keng".into(), 3)));
    }

    #[test]
    fn sentences_and_words_are_counted() {
        let profile = text_profile(["Bir ikki uch. To'rt besh!", "Olti yetti sakkiz", ""]);
        assert_eq!((profile.dictations, profile.sentences, profile.words), (2, 3, 8));
    }

    #[test]
    fn russian_small_words_are_left_out_too() {
        let profile = text_profile(["и это проект", "и это проект", "и это проект"]);
        assert_eq!(profile.top_word, Some(("проект".into(), 3)));
        assert_eq!(profile.catchphrase, None, "a phrase that starts on a small word is no catchphrase");
    }
}
