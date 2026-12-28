//! Talking to a coding assistant that is already open: which one is meant, and what may be put into it.

use yozma_text::{ApostropheStyle, cyrillic_to_latin};

/// An assistant that can be talked to by voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Assistant {
    Claude,
    Codex,
}

impl Assistant {
    /// The product's own name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Assistant::Claude => "Claude Code",
            Assistant::Codex => "Codex",
        }
    }
}

/// How the two names come out of the recogniser, in Latin letters.
const NAMES: [(&str, Assistant); 13] = [
    ("claude", Assistant::Claude),
    ("cloude", Assistant::Claude),
    ("klaude", Assistant::Claude),
    ("klaud", Assistant::Claude),
    ("cloud", Assistant::Claude),
    ("klod", Assistant::Claude),
    ("clod", Assistant::Claude),
    ("klot", Assistant::Claude),
    ("codex", Assistant::Codex),
    ("kodeks", Assistant::Codex),
    ("codeks", Assistant::Codex),
    ("kodex", Assistant::Codex),
    ("codecs", Assistant::Codex),
];

/// Said before the name, as in English and Russian.
const ASKED_BEFORE: [&str; 6] = ["tell", "ask", "skaji", "skazhi", "pereday", "poprosi"];
/// Said after it, as in Uzbek.
const ASKED_AFTER: [&str; 7] = ["ayt", "ayting", "aytgin", "aytchi", "yoz", "yozgin", "de"];

/// A word as it is compared: Latin letters, lower case, with no marks.
fn bare(word: &str) -> String {
    cyrillic_to_latin(word, ApostropheStyle::Ascii)
        .chars()
        .filter(|ch| ch.is_alphabetic() && ch.is_ascii())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The assistant a word names, alone or with an ending: `Codex'ga`, `Klodga`, `Кодексу`.
fn named(word: &str) -> Option<Assistant> {
    let word = bare(word);
    NAMES
        .iter()
        .find(|(name, _)| word.strip_prefix(name).is_some_and(|ending| matches!(ending, "" | "ga" | "gga" | "u" | "ka" | "code" | "kod")))
        .map(|(_, assistant)| *assistant)
}

/// Splits `Codex'ga ayt: testlarni yurit` into who is meant and what is said to them. Without such a
/// beginning everything is what is said: a name alone may well be part of the sentence.
pub fn addressed(said: &str) -> (Option<Assistant>, &str) {
    // Where each of the first words ends.
    let mut words = Vec::new();
    let mut at = 0;
    for piece in said.split_inclusive(char::is_whitespace).take(5) {
        at += piece.len();
        if !bare(piece).is_empty() {
            words.push((piece, at));
        }
    }
    let word = |index: usize| words.get(index).map(|(word, _)| bare(word)).unwrap_or_default();
    let after = |index: usize| {
        let rest = said[words[index].1..]
            .trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ':' | '.' | '-' | '\u{2013}' | '\u{2014}'));
        // Nothing but the name: then that is what was said.
        (!rest.is_empty()).then_some(rest)
    };
    let mut start = 0;
    let before = ASKED_BEFORE.contains(&word(0).as_str());
    if before {
        start = 1;
    }
    let Some(who) = words.get(start).and_then(|(word, _)| named(word)) else { return (None, said) };
    let mut end = start;
    // `Claude Code'ga ayt`: the second half of the name.
    if who == Assistant::Claude && ["code", "codega", "kod", "kodga", "kodu", "koud", "koudga"].contains(&word(end + 1).as_str()) {
        end += 1;
    }
    if !before {
        if !ASKED_AFTER.contains(&word(end + 1).as_str()) {
            return (None, said);
        }
        end += 1;
    } else if word(end + 1) == "to" {
        end += 1;
    }
    match after(end) {
        Some(rest) => (Some(who), rest),
        None => (None, said),
    }
}

/// What is said, as one line that an assistant takes as words: a line break would send it halfway, and a
/// sign at the start would make it a command of the assistant's own (`/`) or of the computer (`!`).
pub fn as_words(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '!' | '#' | '@' | '&' | '\\' | '$' | '>')).to_string()
}

/// One word may be a cough, or a "ha" meant for someone in the room. It is sent only when that is confirmed.
pub fn is_too_short(text: &str) -> bool {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count() < 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_meant_is_told_apart_from_what_is_said() {
        for (said, who, rest) in [
            ("Codex'ga ayt: testlarni yurit", Some(Assistant::Codex), "testlarni yurit"),
            ("Kodeksga ayt, testlarni yurit.", Some(Assistant::Codex), "testlarni yurit."),
            ("Klodga ayting, xatoni tuzatsin", Some(Assistant::Claude), "xatoni tuzatsin"),
            ("Claude Code'ga ayt xatoni tuzat", Some(Assistant::Claude), "xatoni tuzat"),
            ("Klaud kodga ayt: xatoni tuzat", Some(Assistant::Claude), "xatoni tuzat"),
            ("Кодексга айт: тестларни юрит", Some(Assistant::Codex), "тестларни юрит"),
            ("Скажи Кодексу, запусти тесты", Some(Assistant::Codex), "запусти тесты"),
            ("Скажи клоду запусти тесты", Some(Assistant::Claude), "запусти тесты"),
            ("Tell Codex to run the tests", Some(Assistant::Codex), "run the tests"),
            ("Ask Claude to run the tests", Some(Assistant::Claude), "run the tests"),
        ] {
            assert_eq!(addressed(said), (who, rest), "{said}");
        }
    }

    #[test]
    fn a_name_within_the_sentence_is_only_a_word() {
        for said in [
            "Testlarni yurit",
            "Codex uchun ham qoʻsh",
            "Claude API kalitini tekshir",
            "Cloudga yukla",
            "Tell me what failed",
            "Codex'ga ayt",
            "",
            "   ",
        ] {
            assert_eq!(addressed(said), (None, said), "{said}");
        }
    }

    #[test]
    fn what_is_sent_is_one_line_and_never_a_command() {
        assert_eq!(as_words("  Testlarni yurit,\r\nkeyin   tuzat. "), "Testlarni yurit, keyin tuzat.");
        assert_eq!(as_words("!rm -rf"), "rm -rf");
        assert_eq!(as_words("/ clear"), "clear");
        assert_eq!(as_words("\n"), "");
    }

    #[test]
    fn one_word_is_not_sent_by_itself() {
        assert!(is_too_short("Ha."));
        assert!(is_too_short("Ha -"));
        assert!(!is_too_short("Davom et"));
    }
}
