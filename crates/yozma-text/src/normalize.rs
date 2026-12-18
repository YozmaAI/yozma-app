use crate::classify::{Language, classify_cyrillic_word, classify_latin_word};
use crate::{
    ApostropheStyle, cyrillic_to_latin, has_cyrillic, has_latin_letter, latin_to_cyrillic, legacy_to_new_latin, new_to_legacy_latin,
    normalize_apostrophes, split_words,
};
use unicode_normalization::UnicodeNormalization;

/// Target script for Uzbek output. Russian and English are never forced into it unless asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    #[default]
    Latin,
    Cyrillic,
}

/// What happens to Russian words inside an otherwise Uzbek sentence when the target is Latin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RussianWords {
    #[default]
    KeepCyrillic,
    Transliterate,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub script: Script,
    pub apostrophe: ApostropheStyle,
    pub russian_words: RussianWords,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Normalized {
    pub text: String,
    /// Some words could not be attributed to a language with confidence. The text is
    /// still usable; a caller with network access may refine it with an LLM.
    pub ambiguous: bool,
}

/// Puts a raw transcript into the user's chosen script and apostrophe form.
pub fn normalize_transcript(raw: &str, options: Options) -> Normalized {
    let text: String = raw.nfc().collect();
    let mut out = String::with_capacity(text.len());
    let mut ambiguous = false;

    for sentence in split_sentences(&text) {
        let (converted, unsure) = match options.script {
            Script::Latin => sentence_to_latin(sentence, options),
            Script::Cyrillic => sentence_to_cyrillic(sentence),
        };
        ambiguous |= unsure;
        out.push_str(&converted);
    }

    // The new alphabet is applied per word while converting, so the letters made from Cyrillic
    // are not run through the 1995 rules again.
    let text = match (options.script, options.apostrophe) {
        (Script::Latin, ApostropheStyle::New) | (Script::Cyrillic, _) => out,
        (Script::Latin, style) => normalize_apostrophes(&out, style),
    };
    Normalized { text, ambiguous }
}

fn split_sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if matches!(ch, '.' | '!' | '?' | '\n') {
            let next_is_boundary = chars.peek().is_none_or(|(_, next)| next.is_whitespace());
            if next_is_boundary {
                let end = index + ch.len_utf8();
                sentences.push(&text[start..end]);
                start = end;
            }
        }
    }
    if start < text.len() {
        sentences.push(&text[start..]);
    }
    sentences
}

/// Latin words that were already Latin: in the new alphabet they still carry the 1995 spelling.
fn keep_latin(text: &str, options: Options) -> String {
    if options.apostrophe == ApostropheStyle::New {
        legacy_to_new_latin(text)
    } else {
        // The model writes the 2026 alphabet; this person asked for the 1995 spelling.
        new_to_legacy_latin(text, options.apostrophe)
    }
}

fn sentence_to_latin(sentence: &str, options: Options) -> (String, bool) {
    if !has_cyrillic(sentence) {
        return (keep_latin(sentence, options), false);
    }

    let words: Vec<(&str, Language)> = split_words(sentence)
        .into_iter()
        .filter(|(run, is_word)| *is_word && has_cyrillic(run))
        .map(|(run, _)| (run, classify_cyrillic_word(run)))
        .collect();
    let uzbek = words.iter().filter(|(_, lang)| *lang == Language::Uzbek).count();
    let russian = words.iter().filter(|(_, lang)| *lang == Language::Russian).count();
    let unknown = words.len() - uzbek - russian;

    // A sentence with no Uzbek evidence is Russian speech: it stays as it is.
    if uzbek == 0 {
        let unsure = russian == 0 && unknown > 0;
        return (keep_latin(sentence, options), unsure);
    }

    let transliterate_russian = options.russian_words == RussianWords::Transliterate;
    let mut out = String::with_capacity(sentence.len());
    for (run, is_word) in split_words(sentence) {
        let convert = is_word && has_cyrillic(run) && (transliterate_russian || classify_cyrillic_word(run) != Language::Russian);
        if convert {
            out.push_str(&cyrillic_to_latin(run, options.apostrophe));
        } else if is_word && !has_cyrillic(run) {
            out.push_str(&keep_latin(run, options));
        } else {
            out.push_str(run);
        }
    }
    // Unknown words were guessed as Uzbek next to confirmed Russian ones: worth a second look.
    (out, russian > 0 && unknown > 0)
}

fn sentence_to_cyrillic(sentence: &str) -> (String, bool) {
    if !has_latin_letter(sentence) {
        return (sentence.to_string(), false);
    }
    let mut out = String::with_capacity(sentence.len());
    for (run, is_word) in split_words(sentence) {
        if is_word && has_latin_letter(run) && classify_latin_word(run) != Language::English {
            out.push_str(&latin_to_cyrillic(run));
        } else {
            out.push_str(run);
        }
    }
    (out, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1995 spelling, which most of these tests were written in.
    fn legacy() -> Options {
        Options { apostrophe: ApostropheStyle::Official, ..Options::default() }
    }

    fn new(raw: &str) -> Normalized {
        normalize_transcript(raw, Options::default())
    }

    fn latin(raw: &str) -> Normalized {
        normalize_transcript(raw, legacy())
    }

    fn cyrillic(raw: &str) -> Normalized {
        normalize_transcript(raw, Options { script: Script::Cyrillic, ..legacy() })
    }

    #[test]
    fn cyrillic_uzbek_becomes_latin() {
        assert_eq!(latin("Салом, бугун соат учда учрашамиз.").text, "Salom, bugun soat uchda uchrashamiz.");
        assert_eq!(latin("Ўзбекистон гўзал.").text, "Oʻzbekiston goʻzal.");
    }

    #[test]
    fn latin_output_gets_the_official_signs() {
        assert_eq!(latin("O'zbekiston go'zal, ma'lumot bor.").text, "Oʻzbekiston goʻzal, maʼlumot bor.");
    }

    #[test]
    fn ascii_style_is_applied_after_conversion() {
        let result = normalize_transcript("Ўзбекистон гўзал.", Options { apostrophe: ApostropheStyle::Ascii, ..legacy() });
        assert_eq!(result.text, "O'zbekiston go'zal.");
    }

    #[test]
    fn fully_russian_sentences_stay_russian() {
        let result = latin("Я сейчас занят, перезвоните позже.");
        assert_eq!(result.text, "Я сейчас занят, перезвоните позже.");
    }

    #[test]
    fn russian_words_inside_uzbek_stay_cyrillic_by_default() {
        let result = latin("Договор бугун имзоланди.");
        assert_eq!(result.text, "Договор bugun imzolandi.");
    }

    #[test]
    fn russian_words_can_be_transliterated_on_request() {
        let result = normalize_transcript("Договор бугун имзоланди.", Options { russian_words: RussianWords::Transliterate, ..legacy() });
        assert_eq!(result.text, "Dogovor bugun imzolandi.");
    }

    #[test]
    fn mixed_sentences_with_unknown_words_are_flagged() {
        // "директор" fits both languages and sits beside confirmed Russian and Uzbek words.
        assert!(latin("Договор директор бугун имзолади.").ambiguous);
        assert!(!latin("Салом, бугун соат учда.").ambiguous);
    }

    #[test]
    fn latin_mixed_text_is_left_alone_when_target_is_latin() {
        let text = "Ertaga meetingni перенести qilamiz, chunki клиент javob bermadi.";
        assert_eq!(latin(text).text, text);
    }

    #[test]
    fn sentences_are_judged_separately() {
        let result = latin("Я занят сейчас. Бугун ишлар кўп.");
        assert_eq!(result.text, "Я занят сейчас. Bugun ishlar koʻp.");
    }

    #[test]
    fn cyrillic_target_converts_uzbek_and_keeps_english() {
        assert_eq!(cyrillic("Salom, bugun meeting bor.").text, "Салом, бугун meeting бор.");
        assert_eq!(cyrillic("O'zbekiston go'zal.").text, "Ўзбекистон гўзал.");
    }

    #[test]
    fn cyrillic_target_leaves_russian_alone() {
        assert_eq!(cyrillic("Привет, как дела?").text, "Привет, как дела?");
    }

    #[test]
    fn decomposed_input_is_composed_first() {
        // "й" typed as и + combining breve must still convert.
        assert_eq!(latin("чои\u{0306} бугун.").text, "choy bugun.");
    }

    #[test]
    fn empty_and_symbol_only_input_is_stable() {
        assert_eq!(latin("").text, "");
        assert_eq!(latin("123, 456!").text, "123, 456!");
        assert!(!latin("123").ambiguous);
    }

    #[test]
    fn the_new_alphabet_is_the_default() {
        assert_eq!(Options::default().apostrophe, ApostropheStyle::New);
        assert_eq!(new("Ўзбекистон, Тошкент, чўл, тоғ").text, "Özbekiston, Toşkent, çöl, toğ");
        assert_eq!(new("шаҳар, чой, ғалаба, кўл").text, "şahar, çoy, ğalaba, köl");
    }

    #[test]
    fn old_latin_from_the_model_becomes_the_new_alphabet() {
        assert_eq!(new("O'zbekiston go'zal, ma'lumot bor.").text, "Özbekiston gözal, maʼlumot bor.");
        assert_eq!(new("Bugun Toshkentga boraman, choy ichamiz.").text, "Bugun Toşkentga boraman, çoy içamiz.");
        // Already in the new alphabet: nothing changes.
        assert_eq!(new("Özbekiston, Toşkent, çöl, toğ").text, "Özbekiston, Toşkent, çöl, toğ");
    }

    #[test]
    fn mixed_cyrillic_and_latin_are_both_converted() {
        assert_eq!(new("Бугун Тошкент va Samarqand").text, "Bugun Toşkent va Samarqand");
        assert_eq!(new("Салом, бугун shahar bo'ylab юрдик.").text, "Salom, bugun şahar böylab yurdik.");
    }

    #[test]
    fn cyrillic_s_and_h_side_by_side_stay_two_letters() {
        assert_eq!(new("Исҳоқ келди").text, "Ishoq keldi");
        assert_eq!(new("машҳур").text, "maşhur");
        assert_eq!(new("Бугун маъно, санъат").text, "Bugun maʼno, sanʼat");
    }

    #[test]
    fn english_and_russian_words_are_not_touched_in_the_new_alphabet() {
        let text = "Ertaga meetingni перенести qilamiz, chunki клиент javob bermadi.";
        assert_eq!(new(text).text, "Ertaga meetingni перенести qilamiz, çunki клиент javob bermadi.");
        assert_eq!(new("Bugun Washington va chat haqida gaplashdik.").text, "Bugun Washington va chat haqida gaplaşdik.");
        assert_eq!(new("Я сейчас занят, перезвоните позже.").text, "Я сейчас занят, перезвоните позже.");
    }

    #[test]
    fn the_models_new_alphabet_is_turned_back_for_the_1995_spelling() {
        let official = normalize_transcript("Özbekiston gözal, şahar va çoy.", legacy());
        assert_eq!(official.text, "Oʻzbekiston goʻzal, shahar va choy.");
        let ascii = normalize_transcript("Özbekiston gözal.", Options { apostrophe: ApostropheStyle::Ascii, ..Options::default() });
        assert_eq!(ascii.text, "O'zbekiston go'zal.");
        // A sentence with Cyrillic in it goes the same way.
        let mixed = normalize_transcript("Бугун şahar bo'ylab юрдик.", legacy());
        assert_eq!(mixed.text, "Bugun shahar boʻylab yurdik.");
    }

    #[test]
    fn cyrillic_target_understands_the_new_letters() {
        assert_eq!(cyrillic("Özbekiston, Toşkent, çöl, toğ.").text, "Ўзбекистон, Тошкент, чўл, тоғ.");
        assert_eq!(cyrillic("Özbekiston gözal.").text, "Ўзбекистон гўзал.");
    }
}
