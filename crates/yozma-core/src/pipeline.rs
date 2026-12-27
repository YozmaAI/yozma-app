//! Turns a raw transcript into the text the user sees. Everything here is deterministic and
//! offline; the only step that needs a model happens between `prepare` and `finish`.

use crate::settings::{Cleanup, Settings};
use yozma_text::{
    ApostropheStyle, DictionaryEntry, Options, Script, Snippet, TextStyle, apply_dictionary, apply_snippets, apply_style, clean_up_light,
    clean_up_plain, normalize_transcript, one_line,
};

/// What dictation is working with and where it is going.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub settings: &'a Settings,
    pub dictionary: &'a [DictionaryEntry],
    pub snippets: &'a [Snippet],
    pub style: TextStyle,
    /// A terminal: one line, no capital added. A line break there would run the command.
    pub plain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processed {
    pub normalized: String,
    /// Corrected and cleaned, but not yet dressed for where it is going: what a model would edit.
    pub cleaned: String,
    pub final_text: String,
    /// Some words could not be attributed to a language; the text is still usable.
    pub ambiguous: bool,
    /// A snippet was said. Its body was written with care, so no model may touch it.
    pub snippet_fired: bool,
    /// Words the dictionary put right, for the statistics.
    pub dictionary_fixes: u32,
}

fn options(settings: &Settings) -> Options {
    Options { script: settings.script, apostrophe: settings.apostrophe, russian_words: settings.russian_words }
}

/// Spelling and cleanup, which come before anything else can read the text.
fn corrected(text: &str, context: Context) -> String {
    clean(&spelled(text, context), context)
}

fn spelled(text: &str, context: Context) -> String {
    apply_dictionary(text, context.dictionary, options(context.settings))
}

fn clean(text: &str, context: Context) -> String {
    match context.settings.cleanup {
        Cleanup::None if context.plain => one_line(text),
        Cleanup::None => text.to_string(),
        Cleanup::Light | Cleanup::Medium if context.plain => clean_up_plain(text),
        Cleanup::Light | Cleanup::Medium => clean_up_light(text),
    }
}

/// Snippets go last, so a body comes out exactly as it was written, line breaks included.
fn dressed(cleaned: &str, context: Context) -> (String, bool) {
    apply_snippets(&apply_style(cleaned, context.style), context.snippets)
}

pub fn process(raw: &str, context: Context) -> Processed {
    let normalized = normalize_transcript(raw.trim(), options(context.settings));
    let spelled = spelled(&normalized.text, context);
    let dictionary_fixes = count_fixes(&normalized.text, &spelled);
    let cleaned = clean(&spelled, context);
    let (final_text, snippet_fired) = dressed(&cleaned, context);
    Processed { normalized: normalized.text, cleaned, final_text, ambiguous: normalized.ambiguous, snippet_fired, dictionary_fixes }
}

/// What the bar shows while words are still coming: the alphabet and the dictionary, so it reads
/// like what will land, but no cleanup or snippets, which only make sense on the whole text.
pub fn preview(raw: &str, context: Context) -> String {
    spelled(&normalize_transcript(raw.trim(), options(context.settings)).text, context)
}

/// The same as it is written in place while the words are coming: cleaned and dressed like the text that
/// will take over from it, so that little has to change then. Without the last mark, which moves on with
/// each word, and without snippets.
pub fn written_so_far(raw: &str, context: Context) -> String {
    let normalized = normalize_transcript(raw.trim(), options(context.settings));
    let text = apply_style(&corrected(&normalized.text, context), context.style);
    text.trim_end_matches(|ch: char| ch.is_whitespace() || matches!(ch, '.' | ',' | '!' | '?' | '…' | ':' | ';' | '-' | '–' | '—'))
        .to_string()
}

/// A model's answer goes through the same rules again: it may have ignored the script or a name.
pub fn after_rewrite(rewritten: &str, context: Context) -> String {
    let normalized = normalize_transcript(rewritten.trim(), options(context.settings));
    dressed(&corrected(&normalized.text, context), context).0
}

/// Selected text, in whichever alphabet most of it is not written in. Russian words stay as they
/// are, and the dictionary keeps a brand in its own spelling on the way.
pub fn in_other_script(text: &str, settings: &Settings, dictionary: &[DictionaryEntry]) -> String {
    let cyrillic = text.chars().filter(|ch| matches!(ch, '\u{0400}'..='\u{04FF}')).count();
    let latin = text.chars().filter(|ch| ch.is_alphabetic() && !matches!(ch, '\u{0400}'..='\u{04FF}')).count();
    let script = if cyrillic > latin { Script::Latin } else { Script::Cyrillic };
    let options = Options { script, ..options(settings) };
    apply_dictionary(&normalize_transcript(text, options).text, dictionary, options)
}

/// Latin text in the other Uzbek alphabet: written with ö ğ ş ç, it goes to oʻ gʻ sh ch, and anything
/// else goes to the 2026 letters. Cyrillic in it becomes Latin on the way. No model, so for everyone.
pub fn in_other_latin(text: &str, settings: &Settings, dictionary: &[DictionaryEntry]) -> String {
    let new_letters = text.chars().any(|ch| matches!(ch, 'ö' | 'ğ' | 'ş' | 'ç' | 'Ö' | 'Ğ' | 'Ş' | 'Ç'));
    let apostrophe = if new_letters { ApostropheStyle::Official } else { ApostropheStyle::New };
    let options = Options { script: Script::Latin, apostrophe, ..options(settings) };
    apply_dictionary(&normalize_transcript(text, options).text, dictionary, options)
}

/// How many words differ between two versions of a text, counted once whichever way they moved.
pub fn count_fixes(before: &str, after: &str) -> u32 {
    let mut left: Vec<String> = comparable_words(after);
    let mut removed = 0;
    for word in comparable_words(before) {
        match left.iter().position(|other| *other == word) {
            Some(found) => {
                left.swap_remove(found);
            }
            None => removed += 1,
        }
    }
    removed.max(left.len() as u32)
}

fn comparable_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|ch: char| !ch.is_alphanumeric()).to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Consecutive dictations should read as one passage, so what is inserted ends in a space.
/// History keeps the text without it.
pub fn for_insertion(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    out.push_str(text);
    if !text.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out
}

/// Words as a person counts them: a list's "-" or "2." is not a word, and neither is a lone sign.
pub fn word_count(text: &str) -> u32 {
    text.lines()
        .flat_map(|line| {
            let line = line.trim_start();
            let without_mark = match line.split_once(char::is_whitespace) {
                Some((mark, rest)) if is_list_mark(mark) => rest,
                _ => line,
            };
            without_mark.split_whitespace()
        })
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count() as u32
}

fn is_list_mark(token: &str) -> bool {
    matches!(token, "-" | "•" | "*")
        || (token.len() <= 3
            && token.ends_with(['.', ')'])
            && token[..token.len() - 1].chars().all(|ch| ch.is_ascii_digit())
            && token.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_text::TermKind;

    fn entry(term: &str, sounds_like: &[&str]) -> DictionaryEntry {
        DictionaryEntry { term: term.into(), sounds_like: sounds_like.iter().map(ToString::to_string).collect(), kind: TermKind::User }
    }

    fn run(raw: &str, settings: &Settings) -> Processed {
        process(raw, Context { settings, dictionary: &[], snippets: &[], style: TextStyle::Formal, plain: false })
    }

    #[test]
    fn uzbek_cyrillic_from_the_model_comes_out_in_latin_by_default() {
        assert_eq!(run("Ўзбекистон гўзал.", &Settings::default()).final_text, "Özbekiston gözal.");
        let old = Settings { apostrophe: ApostropheStyle::Official, ..Settings::default() };
        assert_eq!(run("Ўзбекистон гўзал.", &old).final_text, "Oʻzbekiston goʻzal.");
    }

    #[test]
    fn russian_and_english_are_left_in_the_words_they_were_spoken_in() {
        let settings = Settings::default();
        assert_eq!(run("Интернет сегодня работает очень медленно.", &settings).final_text, "Интернет сегодня работает очень медленно.");
        assert_eq!(run("Send me the report.", &settings).final_text, "Send me the report.");
    }

    #[test]
    fn dictionary_runs_after_normalisation() {
        let settings = Settings::default();
        let dictionary = [entry("Payme", &["peymi"])];
        let result = process(
            "Peymi orqali to'ladim.",
            Context { settings: &settings, dictionary: &dictionary, snippets: &[], style: TextStyle::Formal, plain: false },
        );
        assert_eq!(result.normalized, "Peymi orqali töladim.");
        assert_eq!(result.final_text, "Payme orqali töladim.");
    }

    #[test]
    fn the_chosen_script_and_apostrophe_are_respected() {
        let cyrillic = Settings { script: Script::Cyrillic, ..Settings::default() };
        assert_eq!(run("O'zbekiston", &cyrillic).final_text, "Ўзбекистон");
        let ascii = Settings { apostrophe: ApostropheStyle::Ascii, ..Settings::default() };
        assert_eq!(run("Oʻzbekiston", &ascii).final_text, "O'zbekiston");
    }

    #[test]
    fn surrounding_whitespace_from_the_model_is_dropped() {
        assert_eq!(run("  Salom.\n", &Settings::default()).final_text, "Salom.");
    }

    #[test]
    fn cleanup_can_be_turned_off_and_is_on_by_default() {
        assert_eq!(run("ee salom salom", &Settings::default()).final_text, "Salom");
        let off = Settings { cleanup: Cleanup::None, ..Settings::default() };
        assert_eq!(run("ee salom salom", &off).final_text, "ee salom salom");
    }

    #[test]
    fn a_snippet_body_keeps_its_own_script_and_lines_whatever_the_settings() {
        let settings = Settings { script: yozma_text::Script::Cyrillic, ..Settings::default() };
        let snippets = [Snippet {
            trigger: "imzo".into(),
            body: "Hurmat bilan,
Samir"
                .into(),
        }];
        let context = Context { settings: &settings, dictionary: &[], snippets: &snippets, style: TextStyle::Formal, plain: false };
        let processed = process("имзо", context);
        assert!(processed.snippet_fired);
        assert_eq!(
            processed.final_text,
            "Hurmat bilan,
Samir"
        );
    }

    #[test]
    fn style_dresses_the_text_and_a_snippet_body_stays_untouched() {
        let settings = Settings::default();
        let snippets = [Snippet { trigger: "manzilim".into(), body: "Navoiy koʻchasi 12.\nToshkent.".into() }];
        let context = Context { settings: &settings, dictionary: &[], snippets: &snippets, style: TextStyle::VeryCasual, plain: false };
        let said = process("Manzilim.", context);
        assert_eq!(said.final_text, "Navoiy koʻchasi 12.\nToshkent.");
        assert!(said.snippet_fired);
        let plain = process("Bugun keldim.", context);
        assert_eq!(plain.final_text, "bugun keldim");
        assert!(!plain.snippet_fired);
    }

    #[test]
    fn a_snippet_said_a_little_differently_still_fires_and_a_sentence_near_it_does_not() {
        let settings = Settings::default();
        let snippets = [Snippet { trigger: "ish manzilim".into(), body: "Amir Temur 1".into() }];
        let context = Context { settings: &settings, dictionary: &[], snippets: &snippets, style: TextStyle::Casual, plain: false };
        let said = process("ee ish manzilimni yozing", context);
        assert!(said.snippet_fired);
        assert_eq!(said.final_text, "Amir Temur 1");
        let sentence = process("ish manzilimni keyin aytaman, hozir band", context);
        assert!(!sentence.snippet_fired, "{}", sentence.final_text);
    }

    #[test]
    fn what_a_model_answers_goes_through_the_same_rules() {
        let settings = Settings::default();
        let dictionary = [entry("Payme", &["peymi"])];
        let context = Context { settings: &settings, dictionary: &dictionary, snippets: &[], style: TextStyle::Casual, plain: false };
        assert_eq!(after_rewrite("Пейми орқали тўладим.", context), "Payme orqali töladim");
    }

    #[test]
    fn selected_text_goes_to_the_alphabet_it_is_not_in() {
        let settings = Settings::default();
        assert_eq!(in_other_script("Özbekiston gözal", &settings, &[]), "Ўзбекистон гўзал");
        assert_eq!(in_other_script("Oʻzbekiston goʻzal", &settings, &[]), "Ўзбекистон гўзал");
        assert_eq!(in_other_script("Ўзбекистон гўзал", &settings, &[]), "Özbekiston gözal");
    }

    #[test]
    fn a_brand_keeps_its_own_spelling_when_the_alphabet_changes() {
        let settings = Settings::default();
        let dictionary = [DictionaryEntry { term: "Payme".into(), sounds_like: vec![], kind: TermKind::Brand }];
        assert_eq!(in_other_script("Payme orqali töladim", &settings, &dictionary), "Payme орқали тўладим");
        assert_eq!(in_other_script("Payme орқали тўладим", &settings, &dictionary), "Payme orqali töladim");
    }

    #[test]
    fn fixes_count_each_changed_word_once() {
        assert_eq!(count_fixes("Salom dunyo.", "Salom, dunyo!"), 0, "punctuation is not a word");
        assert_eq!(count_fixes("Peymi orqali", "Payme orqali"), 1);
        assert_eq!(count_fixes("ee salom salom", "Salom"), 2);
    }

    #[test]
    fn inserted_text_ends_in_exactly_one_space() {
        assert_eq!(for_insertion("Salom."), "Salom. ");
        assert_eq!(for_insertion("Salom. "), "Salom. ");
    }

    #[test]
    fn words_are_counted_across_scripts() {
        assert_eq!(word_count("Salom, бугун meeting bor"), 4);
        assert_eq!(word_count("   "), 0);
    }

    #[test]
    fn a_list_counts_its_words_and_not_its_marks() {
        assert_eq!(word_count("Bozordan olish kerak:\n- Sabzi\n- Piyoz\n- Kartoshka"), 6);
        assert_eq!(word_count("1. Hisobot\n2. Bank\n10) Uchrashuv"), 3);
        assert_eq!(word_count("Soat 3 da, narxi 15 000 so'm — tamom"), 8, "numbers are words, a dash is not");
    }

    #[test]
    fn a_dictated_layout_reaches_the_field_and_a_terminal_gets_one_line() {
        let settings = Settings::default();
        let email = "Assalomu alaykum, Anvar aka,\n\nErtaga soat 10 da keling.\n\nHurmat bilan,\nSamir";
        assert_eq!(run(email, &settings).final_text, email);
        let list = "Bozordan oliş kerak:\n- Sabzi\n- Piyoz";
        assert_eq!(run(list, &settings).final_text, list);
        let terminal = process(
            "git status\ngit log",
            Context { settings: &settings, dictionary: &[], snippets: &[], style: TextStyle::Formal, plain: true },
        );
        assert_eq!(terminal.final_text, "git status git log");
    }
}
