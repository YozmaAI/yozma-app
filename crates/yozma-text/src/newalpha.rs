//! The 2026 Uzbek Latin alphabet (law OʻRQ-1184, in force from 2027-04-22): `sh ch gʻ oʻ`
//! become the single letters `ş ç ğ ö`; the tutuq sign is the one `ʼ`; `ng` is just n + g.
//!
//! The rest of the text layer works in the 1995 spelling as its pivot (models and the
//! dictionary keys know it), so the conversions live here: [`legacy_to_new_latin`] as the last
//! step of a transcript and [`new_to_legacy_latin`] for everything that compares or converts.

use crate::apostrophe::is_english_contraction;
use crate::classify::{Language, classify_latin_word};
use crate::{ApostropheStyle, has_cyrillic, is_apostrophe_like, split_words};

/// Words in which `sh` is the two letters s + h, not the sound ш (Исҳоқ, мусҳаф). They keep
/// `sh` in the new alphabet. Matched anywhere in the lowercase word, so suffixes and plurals follow.
const SEPARATE_S_H: &[&str] = &["ishoq", "mushaf", "mushtoq"];

const TLDS: &[&str] = &[
    "uz", "com", "org", "net", "ru", "io", "app", "ai", "dev", "gov", "edu", "info", "me", "tv", "co", "biz", "xyz", "pdf", "doc", "docx",
    "xls", "xlsx", "png", "jpg", "jpeg", "txt", "zip", "html", "json", "exe", "msi",
];

/// `ș` and `ţ`-style look-alikes typed on some Turkish and Romanian keyboards become the real letter.
fn fold_look_alike(ch: char) -> char {
    match ch {
        'ș' => 'ş',
        'Ș' => 'Ş',
        other => other,
    }
}

/// Web addresses, e-mail addresses, @names and file names are written as they are.
fn is_literal_token(token: &str) -> bool {
    let token = token.trim_matches(|ch: char| matches!(ch, '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')' | '"' | '«' | '»' | '“' | '”'));
    if token.contains('@') || token.contains("://") || token.to_lowercase().starts_with("www.") {
        return true;
    }
    match token.rsplit_once('.') {
        Some((head, tail)) if !head.is_empty() && head.chars().last().is_some_and(char::is_alphanumeric) => {
            TLDS.contains(&tail.to_lowercase().as_str())
        }
        _ => false,
    }
}

/// Runs `convert` over every Uzbek-looking Latin word, leaving spaces, punctuation, Cyrillic and
/// literal tokens (links, e-mail) alone.
fn map_latin_words(text: &str, convert: impl Fn(&str, &mut String)) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut start = 0;
    let mut in_space: Option<bool> = None;
    let flush = |token: &str, space: bool, out: &mut String| {
        if space || is_literal_token(token) {
            out.push_str(token);
            return;
        }
        for (run, is_word) in split_words(token) {
            if is_word && !has_cyrillic(run) {
                convert(run, out);
            } else {
                out.push_str(run);
            }
        }
    };
    for (index, ch) in text.char_indices() {
        let space = ch.is_whitespace();
        match in_space {
            Some(state) if state == space => {}
            Some(state) => {
                flush(&text[start..index], state, &mut out);
                start = index;
                in_space = Some(space);
            }
            None => in_space = Some(space),
        }
    }
    if let Some(state) = in_space {
        flush(&text[start..], state, &mut out);
    }
    out
}

fn is_foreign(word: &str) -> bool {
    let lower = word.to_lowercase();
    // `Washington` and `chat` stay as they are: they are not Uzbek words. A sign or a new letter proves Uzbek.
    if lower.chars().any(|ch| is_apostrophe_like(ch) || matches!(ch, 'ö' | 'ğ' | 'ş' | 'ç')) {
        return false;
    }
    classify_latin_word(word) == Language::English
}

/// Rewrites Uzbek words from the 1995 Latin spelling (any apostrophe look-alike) into the 2026
/// alphabet. Cyrillic, English words, links and e-mail addresses stay as they are, and words that
/// are already in the new alphabet are not changed.
pub fn legacy_to_new_latin(text: &str) -> String {
    map_latin_words(text, legacy_word_to_new)
}

fn legacy_word_to_new(word: &str, out: &mut String) {
    let word: String = word.chars().map(fold_look_alike).collect();
    if is_foreign(&word) || is_english_contraction(&word) {
        out.push_str(&word);
        return;
    }
    let chars: Vec<char> = word.chars().collect();
    let lower = word.to_lowercase();
    let keep_s_h = SEPARATE_S_H.iter().any(|stem| lower.contains(stem));
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let next = chars.get(index + 1).copied();
        let after = chars.get(index + 2).copied();
        let upper = ch.is_uppercase();
        match (ch.to_ascii_lowercase(), next) {
            ('o', Some(n)) if is_apostrophe_like(n) => {
                out.push(if upper { 'Ö' } else { 'ö' });
                index += 2;
            }
            ('g', Some(n)) if is_apostrophe_like(n) => {
                out.push(if upper { 'Ğ' } else { 'ğ' });
                index += 2;
            }
            // `Isʼhoq`: the sign only keeps s and h apart, which `sh` does for these words.
            ('s', Some(n)) if is_apostrophe_like(n) && after.is_some_and(|a| a.eq_ignore_ascii_case(&'h')) => {
                out.push(ch);
                out.push(chars[index + 2]);
                index += 3;
            }
            ('s', Some(n)) if n.eq_ignore_ascii_case(&'h') && !keep_s_h => {
                out.push(if upper { 'Ş' } else { 'ş' });
                index += 2;
            }
            ('c', Some(n)) if n.eq_ignore_ascii_case(&'h') => {
                out.push(if upper { 'Ç' } else { 'ç' });
                index += 2;
            }
            _ if is_apostrophe_like(ch) => {
                let after_letter = index > 0 && chars[index - 1].is_alphabetic();
                let before_letter = next.is_some_and(char::is_alphabetic);
                out.push(if after_letter && before_letter { 'ʼ' } else { ch });
                index += 1;
            }
            _ => {
                out.push(ch);
                index += 1;
            }
        }
    }
}

/// Rewrites the 2026 letters back into the 1995 spelling in the chosen apostrophe style, the form
/// the dictionary keys and the Cyrillic conversion use. `sh` that is already written with two
/// letters stays as it is.
pub fn new_to_legacy_latin(text: &str, style: ApostropheStyle) -> String {
    map_latin_words(text, |word, out| new_word_to_legacy(word, style, out))
}

fn new_word_to_legacy(word: &str, style: ApostropheStyle, out: &mut String) {
    let chars: Vec<char> = word.chars().map(fold_look_alike).collect();
    if !chars.iter().any(|ch| matches!(ch, 'ö' | 'Ö' | 'ğ' | 'Ğ' | 'ş' | 'Ş' | 'ç' | 'Ç')) {
        out.push_str(word);
        return;
    }
    let letters = chars.iter().filter(|ch| ch.is_alphabetic());
    let all_upper = letters.clone().count() > 1 && letters.clone().all(|ch| ch.is_uppercase());
    let turned = match style {
        ApostropheStyle::Ascii => '\'',
        _ => 'ʻ',
    };
    for &ch in &chars {
        match ch {
            'ö' => out.extend(['o', turned]),
            'Ö' => out.extend(['O', turned]),
            'ğ' => out.extend(['g', turned]),
            'Ğ' => out.extend(['G', turned]),
            'ş' => out.push_str("sh"),
            'Ş' => out.push_str(if all_upper { "SH" } else { "Sh" }),
            'ç' => out.push_str("ch"),
            'Ç' => out.push_str(if all_upper { "CH" } else { "Ch" }),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIRS: &[(&str, &str)] = &[
        ("shahar", "şahar"),
        ("ishlash", "işlaş"),
        ("choy", "çoy"),
        ("kecha", "keça"),
        ("gʻalaba", "ğalaba"),
        ("bogʻ", "boğ"),
        ("oʻzbek", "özbek"),
        ("koʻl", "köl"),
        ("Oʻzbekiston, Toshkent, choʻl, togʻ", "Özbekiston, Toşkent, çöl, toğ"),
        ("SHAHAR", "ŞAHAR"),
        ("Shahar", "Şahar"),
        ("OʻZBEKISTON", "ÖZBEKISTON"),
        ("CHOY", "ÇOY"),
        ("maʼno", "maʼno"),
        ("ming, tong, dengiz", "ming, tong, dengiz"),
        ("Toshkent va Samarqand", "Toşkent va Samarqand"),
    ];

    #[test]
    fn old_spelling_becomes_new() {
        for (old, new) in PAIRS {
            assert_eq!(&legacy_to_new_latin(old), new, "input: {old}");
        }
    }

    #[test]
    fn every_apostrophe_look_alike_is_understood() {
        for input in ["o'zbek", "o’zbek", "o‘zbek", "o`zbek", "o´zbek", "oʼzbek", "oʻzbek"] {
            assert_eq!(legacy_to_new_latin(input), "özbek", "input: {input}");
        }
        assert_eq!(legacy_to_new_latin("g'oya"), "ğoya");
        assert_eq!(legacy_to_new_latin("ma'no"), "maʼno");
        assert_eq!(legacy_to_new_latin("san’at"), "sanʼat");
        assert_eq!(legacy_to_new_latin("bog'"), "boğ");
    }

    #[test]
    fn som_is_not_a_contraction() {
        assert_eq!(legacy_to_new_latin("15 000 soʻm, so'm"), "15 000 söm, söm");
    }

    #[test]
    fn s_and_h_that_are_two_letters_stay_apart() {
        assert_eq!(legacy_to_new_latin("Ishoq"), "Ishoq");
        assert_eq!(legacy_to_new_latin("Is'hoq"), "Ishoq");
        assert_eq!(legacy_to_new_latin("Isʼhoq"), "Ishoq");
        assert_eq!(legacy_to_new_latin("mushafni"), "mushafni");
    }

    #[test]
    fn text_in_the_new_alphabet_is_left_alone() {
        for (_, new) in PAIRS {
            assert_eq!(&legacy_to_new_latin(new), new, "input: {new}");
        }
        assert_eq!(legacy_to_new_latin("Ishoq"), "Ishoq");
    }

    #[test]
    fn links_addresses_and_foreign_words_are_untouched() {
        assert_eq!(legacy_to_new_latin("www.shahar.uz"), "www.shahar.uz");
        assert_eq!(legacy_to_new_latin("shahar@choy.uz"), "shahar@choy.uz");
        assert_eq!(legacy_to_new_latin("@shahar_news"), "@shahar_news");
        assert_eq!(legacy_to_new_latin("https://shahar.uz/choy"), "https://shahar.uz/choy");
        assert_eq!(legacy_to_new_latin("hisobot.pdf"), "hisobot.pdf");
        assert_eq!(legacy_to_new_latin("Washington"), "Washington");
        assert_eq!(legacy_to_new_latin("Facebook'da"), "Facebookʼda");
        assert_eq!(legacy_to_new_latin("don't"), "don't");
        assert_eq!(legacy_to_new_latin("meeting"), "meeting");
        assert_eq!(legacy_to_new_latin("chat"), "chat");
        assert_eq!(legacy_to_new_latin("Salom. Shahar katta."), "Salom. Şahar katta.");
    }

    #[test]
    fn cyrillic_and_punctuation_pass_through() {
        assert_eq!(legacy_to_new_latin("Ташкент va shahar, «choy»!"), "Ташкент va şahar, «çoy»!");
        assert_eq!(legacy_to_new_latin("123, 4.5!"), "123, 4.5!");
        assert_eq!(legacy_to_new_latin(""), "");
    }

    #[test]
    fn the_comma_below_look_alike_becomes_the_cedilla_letter() {
        assert_eq!(legacy_to_new_latin("Toșkent"), "Toşkent");
    }

    #[test]
    fn new_spelling_converts_back() {
        for (old, new) in PAIRS {
            assert_eq!(&new_to_legacy_latin(new, ApostropheStyle::Official), old, "input: {new}");
        }
        assert_eq!(new_to_legacy_latin("Özbek, ğoya", ApostropheStyle::Ascii), "O'zbek, g'oya");
        assert_eq!(new_to_legacy_latin("Toşkent, ÇOY", ApostropheStyle::Official), "Toshkent, CHOY");
    }

    #[test]
    fn round_trip_is_stable() {
        for (old, _) in PAIRS {
            let there = legacy_to_new_latin(old);
            let back = new_to_legacy_latin(&there, ApostropheStyle::Official);
            assert_eq!(&back, old, "input: {old}");
        }
    }
}
