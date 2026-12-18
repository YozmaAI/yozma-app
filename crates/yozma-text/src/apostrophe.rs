use crate::{is_apostrophe_like, split_words};

/// How Uzbek Latin is written: the 2026 alphabet or one of the 1995 spellings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApostropheStyle {
    /// The 2026 alphabet (law OʻRQ-1184): `ş ç ğ ö` and the tutuq sign `ʼ` (U+02BC).
    #[default]
    New,
    /// The 1995 alphabet: `sh ch` and `oʻ gʻ` with U+02BB, the tutuq sign with U+02BC.
    Official,
    /// Plain `o' g'` as most people type it.
    Ascii,
}

impl ApostropheStyle {
    pub(crate) fn turned_comma(self) -> char {
        match self {
            Self::New | Self::Official => 'ʻ',
            Self::Ascii => '\'',
        }
    }

    pub(crate) fn tutuq(self) -> char {
        match self {
            Self::New | Self::Official => 'ʼ',
            Self::Ascii => '\'',
        }
    }
}

/// English contractions keep their plain apostrophe: `don't` must not become `donʼt`.
pub(crate) fn is_english_contraction(word: &str) -> bool {
    let lower = word.to_lowercase();
    // The turned comma is Uzbek's own sign, never an English apostrophe.
    if lower.contains('ʻ') {
        return false;
    }
    let Some((stem, suffix)) = lower.rsplit_once(is_apostrophe_like) else {
        return false;
    };
    // `so'm`, `to'd`: after o or g the sign is part of the letter (`dog's` and `who'd` are English).
    if stem.ends_with(['o', 'g']) && stem != "who" && matches!(suffix, "m" | "d") {
        return false;
    }
    // A one-letter stem is Uzbek, as in `oʻs`, except for the English pronoun.
    if stem.chars().count() < 2 && stem != "i" {
        return false;
    }
    match suffix {
        "t" => stem.ends_with('n'),
        "s" | "re" | "ve" | "ll" | "d" | "m" => true,
        _ => false,
    }
}

/// Rewrites every apostrophe look-alike in Latin Uzbek words into the chosen form.
/// Quotes around a word and Cyrillic text are left alone.
pub fn normalize_apostrophes(text: &str, style: ApostropheStyle) -> String {
    if style == ApostropheStyle::New {
        return crate::legacy_to_new_latin(text);
    }
    let mut out = String::with_capacity(text.len());
    for (run, is_word) in split_words(text) {
        if is_word {
            normalize_word(run, style, &mut out);
        } else {
            out.push_str(run);
        }
    }
    out
}

fn normalize_word(word: &str, style: ApostropheStyle, out: &mut String) {
    if !word.chars().any(is_apostrophe_like) || word.chars().any(crate::is_cyrillic) {
        out.push_str(word);
        return;
    }
    let contraction = is_english_contraction(word);
    let chars: Vec<char> = word.chars().collect();
    for (index, &ch) in chars.iter().enumerate() {
        if !is_apostrophe_like(ch) {
            out.push(ch);
            continue;
        }
        let prev = index.checked_sub(1).map(|i| chars[i]);
        let next = chars.get(index + 1).copied();
        let after_letter = prev.is_some_and(char::is_alphabetic);
        let before_letter = next.is_some_and(char::is_alphabetic);

        out.push(if contraction {
            '\''
        } else if after_letter && matches!(prev, Some('o' | 'O' | 'g' | 'G')) {
            // Also word-final, as in `bogʻ` and `togʻ`.
            style.turned_comma()
        } else if after_letter && before_letter {
            style.tutuq()
        } else {
            ch
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn official(text: &str) -> String {
        normalize_apostrophes(text, ApostropheStyle::Official)
    }

    #[test]
    fn every_look_alike_becomes_the_official_sign() {
        for input in ["O'zbek", "O`zbek", "O´zbek", "O‘zbek", "O’zbek", "Oʼzbek", "Oʻzbek"] {
            assert_eq!(official(input), "Oʻzbek", "input: {input}");
        }
        assert_eq!(official("g'oya"), "gʻoya");
        assert_eq!(official("G'OYA"), "GʻOYA");
    }

    #[test]
    fn word_final_sign_is_kept() {
        assert_eq!(official("bog'"), "bogʻ");
        assert_eq!(official("tog', bog' va"), "togʻ, bogʻ va");
    }

    #[test]
    fn tutuq_sign_uses_its_own_character() {
        assert_eq!(official("ma'lumot"), "maʼlumot");
        assert_eq!(official("ta`lim"), "taʼlim");
        assert_eq!(official("san’at"), "sanʼat");
        assert_eq!(official("e'lon"), "eʼlon");
    }

    #[test]
    fn english_contractions_stay_plain() {
        assert_eq!(official("don't"), "don't");
        assert_eq!(official("it's"), "it's");
        assert_eq!(official("I'm"), "I'm");
        assert_eq!(official("we're"), "we're");
        assert_eq!(official("they've"), "they've");
        assert_eq!(official("dog's"), "dog's");
        assert_eq!(official("I'll"), "I'll");
    }

    #[test]
    fn uzbek_words_that_look_like_contractions_are_not_one() {
        assert_eq!(official("so'm"), "soʻm");
        assert_eq!(official("soʻm"), "soʻm");
        assert_eq!(official("who's"), "who's");
    }

    #[test]
    fn surrounding_quotes_are_not_touched() {
        assert_eq!(official("'salom'"), "'salom'");
    }

    #[test]
    fn ascii_style_flattens_everything() {
        let ascii = |text| normalize_apostrophes(text, ApostropheStyle::Ascii);
        assert_eq!(ascii("Oʻzbekiston"), "O'zbekiston");
        assert_eq!(ascii("maʼlumot"), "ma'lumot");
        assert_eq!(ascii("g‘oya"), "g'oya");
    }

    #[test]
    fn cyrillic_and_plain_text_pass_through() {
        assert_eq!(official("Салом дунё"), "Салом дунё");
        assert_eq!(official("oddiy matn, 123."), "oddiy matn, 123.");
    }
}
