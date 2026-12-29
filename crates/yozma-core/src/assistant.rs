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

/// How what was asked of an assistant goes on, once it needs the person again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Turn {
    Finished,
    /// It has asked something, or wants to be allowed something.
    Asks,
    /// It could not go on, as when its limit is used up.
    Failed,
}

/// How the two names come out of the recogniser, in Latin letters. Tried with spoken examples in all three
/// languages: a Russian sentence has `кладу` for Claude, the Uzbek model `Cloud` or `Klod`.
const NAMES: [(&str, Assistant); 17] = [
    ("claude", Assistant::Claude),
    ("cloude", Assistant::Claude),
    ("klaude", Assistant::Claude),
    ("klaud", Assistant::Claude),
    ("kloud", Assistant::Claude),
    ("cloud", Assistant::Claude),
    ("klod", Assistant::Claude),
    ("clod", Assistant::Claude),
    ("klot", Assistant::Claude),
    ("klad", Assistant::Claude),
    ("glad", Assistant::Claude),
    ("codex", Assistant::Codex),
    ("kodeks", Assistant::Codex),
    ("codeks", Assistant::Codex),
    ("kodex", Assistant::Codex),
    ("codecs", Assistant::Codex),
    ("kodek", Assistant::Codex),
];

/// Endings of a name: whom something is said to, in Uzbek and Russian.
const ENDINGS: [&str; 8] = ["", "ga", "gga", "ka", "u", "a", "code", "kod"];
/// `ga ayt` said quickly, as one with the name or as a word of its own.
const RUN_TOGETHER: [&str; 4] = ["gayt", "ggayt", "gaayt", "kayt"];
/// The second half of `Claude Code`, with its endings.
const CODE: [&str; 9] = ["code", "codega", "kod", "kodga", "kodu", "kot", "kotga", "koud", "koudga"];

/// Said before the name, as in English and Russian.
const ASKED_BEFORE: [&str; 6] = ["tell", "ask", "skaji", "skazhi", "pereday", "poprosi"];
/// Said after it, as in Uzbek.
const ASKED_AFTER: [&str; 13] =
    ["ayt", "ayting", "aytgin", "aytchi", "yoz", "yozgin", "de", "gayt", "gayd", "guide", "gaytgin", "gaydgin", "gayting"];

/// A word as it is compared: Latin letters, lower case, with no marks.
fn bare(word: &str) -> String {
    cyrillic_to_latin(word, ApostropheStyle::Ascii)
        .chars()
        .filter(|ch| ch.is_alphabetic() && ch.is_ascii())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The assistant a word names, and whether `ayt` is in the same word: `Codex'ga`, `Кодексу`, `Klodgayt`.
fn named(word: &str) -> Option<(Assistant, bool)> {
    let word = bare(word);
    NAMES.iter().find_map(|(name, who)| {
        let ending = word.strip_prefix(name)?;
        if RUN_TOGETHER.contains(&ending) { Some((*who, true)) } else { ENDINGS.contains(&ending).then_some((*who, false)) }
    })
}

/// Splits `Codex'ga ayt: testlarni yurit` into who is meant and what is said to them. `Codex, testlarni
/// yurit` means Codex too, and goes as it is. A name anywhere else is only a word of the sentence.
pub fn addressed(said: &str) -> (Option<Assistant>, &str) {
    // The first words, and where each of them ends.
    let mut words: Vec<(&str, usize)> = Vec::new();
    let mut at = 0;
    for piece in said.split_inclusive(char::is_whitespace).take(6) {
        at += piece.len();
        if !bare(piece).is_empty() {
            words.push((piece, at));
        }
    }
    let word = |index: usize| words.get(index).map(|(word, _)| bare(word)).unwrap_or_default();
    let is_asked_first = ASKED_BEFORE.contains(&word(0).as_str());
    let name = usize::from(is_asked_first);
    let Some((who, mut is_asked)) = words.get(name).and_then(|(word, _)| named(word)) else { return (None, said) };
    let mut last = name;
    if who == Assistant::Claude && CODE.contains(&word(last + 1).as_str()) {
        last += 1;
    }
    is_asked |= is_asked_first;
    if !is_asked && ASKED_AFTER.contains(&word(last + 1).as_str()) {
        last += 1;
        is_asked = true;
    }
    if is_asked_first && word(last + 1) == "to" {
        last += 1;
    }
    let (end_word, end) = words[last];
    let rest =
        said[end..].trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ':' | '.' | '-' | '\u{2013}' | '\u{2014}'));
    // Nothing but the name: then that is what was said.
    if rest.is_empty() {
        return (None, said);
    }
    let is_called = end_word.trim_end().ends_with([',', '!']);
    match (is_asked, is_called) {
        (true, _) => (Some(who), rest),
        (false, true) => (Some(who), said),
        (false, false) => (None, said),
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
            // As the models wrote down a computer voice.
            ("Скажи кладу, сколько будет 5+3", Some(Assistant::Claude), "сколько будет 5+3"),
            ("Скажи клод коду, исправь ошибку.", Some(Assistant::Claude), "исправь ошибку."),
            ("Попроси Глада исправить ошибку.", Some(Assistant::Claude), "исправить ошибку."),
            ("Tell Cloud code to run the tests.", Some(Assistant::Claude), "run the tests."),
            ("Tell Clod to run the tests.", Some(Assistant::Claude), "run the tests."),
            ("Kladggayt, testlarni yurit.", Some(Assistant::Claude), "testlarni yurit."),
            ("Kodeks Guide, testlarni yurit.", Some(Assistant::Codex), "testlarni yurit."),
            ("Kodeks Gaydgin xatoni tuzatsin.", Some(Assistant::Codex), "xatoni tuzatsin."),
            ("Klod Kot Gayd, testlarni yurit.", Some(Assistant::Claude), "testlarni yurit."),
        ] {
            assert_eq!(addressed(said), (who, rest), "{said}");
        }
    }

    #[test]
    fn one_called_by_name_gets_the_whole_sentence() {
        for (said, who) in [
            ("Codex, testlarni yurit", Assistant::Codex),
            ("Клод, запусти тесты.", Assistant::Claude),
            ("Claude Code, xatoni tuzat", Assistant::Claude),
        ] {
            assert_eq!(addressed(said), (Some(who), said), "{said}");
        }
    }

    #[test]
    fn a_name_within_the_sentence_is_only_a_word() {
        for said in [
            "Testlarni yurit",
            "Codex uchun ham qoʻsh",
            "Claude API kalitini tekshir",
            "Cloudga yukla",
            "Glad to see it works",
            "Кладу файл в папку",
            "Codex,",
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
