//! A word said out loud that stands for a longer text.
//!
//! People do not say a trigger the same way twice: a case ending creeps in (`manzilimni`), an
//! `ee` before it, `yoz` after it, the other alphabet, a letter the model heard differently. So a
//! trigger is matched by how close the utterance comes to it, with a score, and fires only above
//! a threshold. Closeness alone could set it off inside an ordinary sentence, so a loose match
//! must be most of what was said, or follow a lead word such as `shablon`. Said exactly, as
//! whole words, it fires anywhere, as it always has. At most one snippet fires: the best.
//!
//! Everything here is deterministic and on the device.

use crate::dictionary::{key, split_keys};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub trigger: String,
    pub body: String,
}

/// Below this a snippet does not fire.
pub const SNIPPET_THRESHOLD: f32 = 0.8;
/// A trigger word and a said word closer than this count as the same word.
const WORD_MATCH: f32 = 0.75;
/// A stem shorter than this is not a word any more: `uyda` is not a form of `u`.
const MIN_STEM: usize = 3;

/// Sounds that fill a pause. Ignored when comparing, in either script.
const FILLERS: &[&str] = &[
    "e",
    "ee",
    "eee",
    "eeee",
    "aa",
    "aaa",
    "m",
    "mm",
    "mmm",
    "hm",
    "hmm",
    "xm",
    "uh",
    "um",
    "umm",
    "er",
    "erm",
    "haligi",
    "haligiday",
    "haligina",
    "anu",
    "anuv",
    "xullas",
    "э",
    "ээ",
    "эээ",
    "мм",
    "ммм",
    "ну",
    "типа",
    "короче",
    "ҳалиги",
    "халиги",
    "хуллас",
    "ану",
];
/// `mening manzilim` is still `manzilim`.
const POSSESSIVES: &[&str] = &["mening", "meni", "bizning", "o'zimning", "my", "мой", "моя", "мои", "моё", "мою", "менинг", "бизнинг"];
/// What people add to ask for it: `manzilimni yoz`, `вставь адрес`, `paste my address`.
const COMMANDS: &[&str] = &[
    "yoz",
    "yozing",
    "yozib",
    "yozvor",
    "ber",
    "bering",
    "qo'y",
    "qo'ying",
    "joyla",
    "joylang",
    "kirit",
    "kiriting",
    "qo'sh",
    "qo'shing",
    "tashla",
    "iltimos",
    "insert",
    "paste",
    "type",
    "write",
    "please",
    "вставь",
    "вставьте",
    "вставить",
    "напиши",
    "напишите",
    "пожалуйста",
    "ёз",
    "ёзинг",
    "қўй",
    "қўйинг",
    "киритинг",
];
/// Said before a trigger, these say a snippet is meant even in the middle of a sentence.
const LEADS: &[&str] = &["snippet", "snipet", "snippit", "shablon", "qolip", "andoza", "qisqartma", "сниппет", "шаблон", "қолип", "андоза"];

/// Uzbek case endings, then possessive ones, then the plural, as they stack from the end.
const CASE_ENDINGS: &[&str] = &["gacha", "ning", "dagi", "dan", "tan", "ni", "ga", "ka", "qa", "da", "ta", "na"];
const POSSESSIVE_ENDINGS: &[&str] = &["imiz", "ingiz", "ngiz", "miz", "im", "ing", "si", "ng", "m", "i"];
const PLURAL_ENDINGS: &[&str] = &["lar"];

/// Which snippet the text calls for and how sure that is.
#[derive(Debug, Clone, PartialEq)]
pub struct SnippetMatch {
    /// Its place in the list given.
    pub index: usize,
    /// 0 to 1. Only matches at `SNIPPET_THRESHOLD` or above are returned.
    pub score: f32,
    replace: Replace,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Replace {
    /// Everything said becomes the body.
    All,
    /// The runs from `start` up to `end` become the body; the rest stays.
    Span { start: usize, end: usize },
}

/// Replaces the trigger said, or something close enough to it, with its body. Said alone, the
/// sentence's closing dot goes with it. Returns whether a snippet fired.
pub fn apply_snippets(text: &str, snippets: &[Snippet]) -> (String, bool) {
    let Some(found) = find_snippet(text, snippets) else { return (text.to_string(), false) };
    let body = snippets[found.index].body.as_str();
    match found.replace {
        Replace::All => (body.to_string(), true),
        Replace::Span { start, end } => {
            let runs = crate::split_words(text);
            let said_alone = runs[..start].iter().all(|(_, is_word)| !is_word);
            let mut end = end;
            // Said alone, the dot belonged to the spoken word, not to a card number or an address.
            if said_alone && end + 1 == runs.len() && matches!(runs[end].0.trim(), "." | "!" | "?") {
                end += 1;
            }
            let mut out = String::with_capacity(text.len() + body.len());
            runs[..start].iter().for_each(|(run, _)| out.push_str(run));
            out.push_str(body);
            runs[end..].iter().for_each(|(run, _)| out.push_str(run));
            (out, true)
        }
    }
}

/// The one snippet the text calls for, if any is sure enough.
pub fn find_snippet(text: &str, snippets: &[Snippet]) -> Option<SnippetMatch> {
    let runs = crate::split_words(text);
    let words: Vec<Word> = runs
        .iter()
        .enumerate()
        .filter(|(_, (_, is_word))| *is_word)
        .map(|(run, (said, _))| {
            let strict = key(said);
            Word { run, loose: loose(&strict), strict }
        })
        .collect();
    if words.is_empty() {
        return None;
    }
    let mut best: Option<(SnippetMatch, usize, usize)> = None;
    for (index, snippet) in snippets.iter().enumerate() {
        let strict = split_keys(&snippet.trigger);
        if strict.is_empty() {
            continue;
        }
        let trigger: Vec<String> = strict.iter().map(|token| loose(token)).collect();
        let Some((score, replace)) = score_snippet(&runs, &words, &trigger) else { continue };
        if score < SNIPPET_THRESHOLD {
            continue;
        }
        // Ties go to the longer trigger: `ish manzilim` over `manzilim`.
        let size = (trigger.len(), trigger.iter().map(|token| token.chars().count()).sum::<usize>());
        let better = match &best {
            None => true,
            Some((current, words, chars)) => {
                score > current.score + f32::EPSILON || ((score - current.score).abs() <= f32::EPSILON && size > (*words, *chars))
            }
        };
        if better {
            best = Some((SnippetMatch { index, score, replace }, size.0, size.1));
        }
    }
    best.map(|(found, _, _)| found)
}

struct Word {
    /// Its place among the runs.
    run: usize,
    strict: String,
    loose: String,
}

/// The comparison form without apostrophes or hyphens: `ozbek`, `o'zbek`, `özbek` and `ўзбек` meet.
fn loose(strict: &str) -> String {
    strict.chars().filter(|ch| *ch != '\'' && *ch != '-').collect()
}

struct WordLists {
    fillers: Vec<String>,
    possessives: Vec<String>,
    commands: Vec<String>,
    leads: Vec<String>,
}

fn lists() -> &'static WordLists {
    static LISTS: OnceLock<WordLists> = OnceLock::new();
    LISTS.get_or_init(|| {
        let keys = |words: &[&str]| words.iter().map(|word| loose(&key(word))).collect();
        WordLists { fillers: keys(FILLERS), possessives: keys(POSSESSIVES), commands: keys(COMMANDS), leads: keys(LEADS) }
    })
}

/// Said around a trigger without changing what is meant. A word of the trigger itself never is.
fn is_aside(word: &str, trigger: &[String]) -> bool {
    let lists = lists();
    !trigger.iter().any(|token| token == word)
        && (lists.fillers.iter().chain(&lists.possessives).chain(&lists.commands).chain(&lists.leads)).any(|aside| aside == word)
}

fn is_lead(word: &str, trigger: &[String]) -> bool {
    !trigger.iter().any(|token| token == word) && lists().leads.iter().any(|lead| lead == word)
}

/// The best of the three ways the trigger can be in the text.
fn score_snippet(runs: &[(&str, bool)], words: &[Word], trigger: &[String]) -> Option<(f32, Replace)> {
    let content: Vec<usize> = (0..words.len()).filter(|&at| !is_aside(&words[at].loose, trigger)).collect();
    let mut best: Option<(f32, Replace)> = None;
    let mut consider = |score: f32, replace: Replace| {
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((score, replace));
        }
    };

    // Said exactly, as whole words. Anywhere, as before; surer the more of the text it is.
    for start in 0..words.len() {
        if let Some(end) = match_exact(runs, words, start, trigger) {
            let around: Vec<usize> = (0..words.len()).filter(|&at| at < start || at >= start + trigger.len()).collect();
            let outside_content = around.iter().filter(|&&at| content.contains(&at)).count();
            if outside_content == 0 && !around.is_empty() {
                // Only `ee` or `yoz` beside it: what was said was the trigger.
                consider(1.0, Replace::All);
            } else {
                let coverage = trigger.len() as f32 / (trigger.len() + outside_content) as f32;
                consider(0.85 + 0.15 * coverage, Replace::Span { start: words[start].run, end });
            }
            break;
        }
    }

    // Said differently, but it is nearly all that was said, in one sentence.
    if !content.is_empty()
        && content.len() <= trigger.len() + 2
        && !sentence_break(runs, words[content[0]].run, words[content[content.len() - 1]].run)
    {
        let said: Vec<&str> = content.iter().map(|&at| words[at].loose.as_str()).collect();
        if let Some((closeness, matched)) = align(trigger, &said) {
            let coverage = matched as f32 / said.len() as f32;
            consider(closeness * coverage, Replace::All);
        }
    }

    // Said differently, right after a lead word, in the middle of anything.
    for lead in 0..words.len() {
        if !is_lead(&words[lead].loose, trigger) {
            continue;
        }
        let following: Vec<usize> =
            (lead + 1..words.len()).filter(|&at| !lists().fillers.contains(&words[at].loose)).take(trigger.len()).collect();
        if following.len() < trigger.len() {
            continue;
        }
        let said: Vec<&str> = following.iter().map(|&at| words[at].loose.as_str()).collect();
        if let Some((closeness, matched)) = align(trigger, &said)
            && matched == trigger.len()
        {
            let last = *following.last().unwrap_or(&lead);
            consider(closeness * 0.98, Replace::Span { start: words[lead].run, end: words[last].run + 1 });
        }
    }
    best
}

/// A full stop or a new line between two runs: two sentences, so not one trigger said differently.
fn sentence_break(runs: &[(&str, bool)], first: usize, last: usize) -> bool {
    runs[first..last].iter().any(|(run, is_word)| !is_word && run.contains(['.', '!', '?', '\n']))
}

/// The trigger's words in order from word `start`, with only spaces, a comma or a dash between
/// them: a speech model may put one inside a trigger said in one breath. Returns the run after it.
fn match_exact(runs: &[(&str, bool)], words: &[Word], start: usize, trigger: &[String]) -> Option<usize> {
    for (position, token) in trigger.iter().enumerate() {
        let word = words.get(start + position)?;
        if word.loose != *token && word.strict != *token {
            return None;
        }
        if position > 0 {
            let previous = words[start + position - 1].run;
            if word.run != previous + 2 {
                return None;
            }
            let between = runs[previous + 1].0;
            if !between.chars().all(|ch| ch.is_whitespace() || matches!(ch, ',' | '-' | '–' | '—')) {
                return None;
            }
        }
    }
    Some(words[start + trigger.len() - 1].run + 1)
}

/// How close the said words come to the trigger, 0 to 1, and how many of them stand for one of
/// its words. Each said word stands for one trigger word at most; a changed order costs a little.
fn align(trigger: &[String], said: &[&str]) -> Option<(f32, usize)> {
    let mut used = vec![false; said.len()];
    let mut total = 0.0;
    let mut matched = 0;
    // A trigger's `mening` or `мой` need not be said: `адрес` is still `мой адрес`.
    let mut counted = 0;
    let mut positions = Vec::new();
    for token in trigger {
        let best = said
            .iter()
            .enumerate()
            .filter(|(at, _)| !used[*at])
            .map(|(at, word)| (at, word_similarity(token, word)))
            .filter(|(_, similarity)| *similarity >= WORD_MATCH)
            .max_by(|left, right| left.1.total_cmp(&right.1));
        if let Some((at, similarity)) = best {
            used[at] = true;
            total += similarity;
            matched += 1;
            counted += 1;
            positions.push(at);
        } else if !is_aside(token, &[]) {
            counted += 1;
        }
    }
    if matched == 0 {
        return None;
    }
    let mut closeness = total / counted.max(1) as f32;
    if positions.windows(2).any(|pair| pair[1] < pair[0]) {
        closeness *= 0.95;
    }
    Some((closeness, matched))
}

/// 1 for the same word, a little less for another form of it (`manzilim`, `manzilimni`), less
/// again for a close spelling. Short words have to be exact.
fn word_similarity(trigger: &str, said: &str) -> f32 {
    if trigger == said {
        return 1.0;
    }
    let trigger_stems = stems(trigger);
    let said_stems = stems(said);
    if trigger_stems.iter().any(|stem| said_stems.contains(stem)) {
        return 0.92;
    }
    let mut best: f32 = 0.0;
    for (left_index, left) in trigger_stems.iter().enumerate() {
        for (right_index, right) in said_stems.iter().enumerate() {
            let longest = left.chars().count().max(right.chars().count());
            let allowed = longest / 5;
            if allowed == 0 {
                continue;
            }
            let distance = edit_distance(left, right);
            if distance <= allowed {
                let similarity = 1.0 - distance as f32 / longest as f32;
                // Spelled close only after an ending was taken off: a little less sure.
                let penalty = if left_index == 0 && right_index == 0 { 1.0 } else { 0.95 };
                best = best.max(similarity * penalty);
            }
        }
    }
    best
}

/// The word itself first, then what is left with a case ending, a possessive ending or the plural
/// taken off, as long as enough of the word is left.
fn stems(word: &str) -> Vec<String> {
    let mut found = vec![word.to_string()];
    let strip = |from: &str, endings: &[&str], into: &mut Vec<String>| {
        for ending in endings {
            if let Some(stem) = from.strip_suffix(ending)
                && stem.chars().count() >= MIN_STEM
                && !into.iter().any(|known| known == stem)
            {
                into.push(stem.to_string());
            }
        }
    };
    let mut after_case = found.clone();
    strip(word, CASE_ENDINGS, &mut after_case);
    let mut after_possessive = after_case.clone();
    for stem in &after_case {
        strip(stem, POSSESSIVE_ENDINGS, &mut after_possessive);
    }
    let mut after_plural = after_possessive.clone();
    for stem in &after_possessive {
        strip(stem, PLURAL_ENDINGS, &mut after_plural);
    }
    for stem in after_plural {
        if !found.contains(&stem) {
            found.push(stem);
        }
    }
    found
}

/// Levenshtein distance, counted in letters.
fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];
    for (i, a) in left.iter().enumerate() {
        current[0] = i + 1;
        for (j, b) in right.iter().enumerate() {
            let substitute = previous[j] + usize::from(a != b);
            current[j + 1] = substitute.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(trigger: &str, body: &str) -> Snippet {
        Snippet { trigger: trigger.into(), body: body.into() }
    }

    fn fires(said: &str, list: &[Snippet]) -> Option<String> {
        let (out, fired) = apply_snippets(said, list);
        fired.then_some(out)
    }

    #[test]
    fn a_trigger_said_alone_becomes_the_whole_text() {
        let list = [snippet("manzilim", "Toshkent, Navoiy koʻchasi 12")];
        assert_eq!(apply_snippets("Manzilim.", &list), ("Toshkent, Navoiy koʻchasi 12".to_string(), true));
    }

    #[test]
    fn a_trigger_inside_a_sentence_keeps_the_rest() {
        let list = [snippet("manzilim", "Navoiy 12")];
        assert_eq!(apply_snippets("Bu manzilim, keling.", &list), ("Bu Navoiy 12, keling.".to_string(), true));
    }

    #[test]
    fn it_works_in_either_script_and_with_any_apostrophe() {
        let list = [snippet("oʻz manzilim", "Navoiy 12")];
        assert_eq!(apply_snippets("Ўз манзилим", &list).0, "Navoiy 12");
        assert_eq!(apply_snippets("o'z manzilim", &list).0, "Navoiy 12");
        assert_eq!(apply_snippets("öz manzilim", &list).0, "Navoiy 12");
        assert_eq!(apply_snippets("o`z manzilim", &list).0, "Navoiy 12");
        assert_eq!(apply_snippets("oz manzilim", &list).0, "Navoiy 12", "the apostrophe left out");
    }

    #[test]
    fn the_2026_letters_and_the_old_ones_are_the_same_trigger() {
        let list = [snippet("ish jadvali", "Du–Ju, 9:00–18:00"), snippet("gʻisht narxi", "1 dona: 1 200 soʻm")];
        assert_eq!(fires("Iş jadvali", &list).as_deref(), Some("Du–Ju, 9:00–18:00"));
        assert_eq!(fires("ğişt narxi", &list).as_deref(), Some("1 dona: 1 200 soʻm"));
        assert_eq!(fires("ҒИШТ НАРХИ", &list).as_deref(), Some("1 dona: 1 200 soʻm"));
        let chat = [snippet("çat havolasi", "t.me/yozma")];
        assert_eq!(fires("chat havolasi", &chat).as_deref(), Some("t.me/yozma"));
    }

    #[test]
    fn only_whole_words_fire() {
        let list = [snippet("uy", "Navoiy 12")];
        assert_eq!(apply_snippets("uyda qoldim", &list), ("uyda qoldim".to_string(), false));
    }

    #[test]
    fn the_longer_trigger_wins() {
        let list = [snippet("manzilim", "qisqa"), snippet("ish manzilim", "uzun")];
        assert_eq!(apply_snippets("ish manzilim", &list).0, "uzun");
    }

    #[test]
    fn capitals_and_the_other_script_do_not_matter() {
        let list = [snippet("Manzilim", "Navoiy 12")];
        for said in ["MANZILIM", "manzilim", "МАНЗИЛИМ", "Манзилим"] {
            assert_eq!(apply_snippets(said, &list), ("Navoiy 12".to_string(), true), "{said}");
        }
    }

    #[test]
    fn the_punctuation_around_it_is_kept_or_dropped_as_it_should_be() {
        let list = [snippet("manzilim", "Navoiy 12")];
        for said in ["Manzilim.", "Manzilim!", "Manzilim?", "manzilim"] {
            assert_eq!(apply_snippets(said, &list).0, "Navoiy 12", "{said}: said alone, the mark went with the word");
        }
        assert_eq!(apply_snippets("Mana, manzilim.", &list).0, "Mana, Navoiy 12.");
        assert_eq!(apply_snippets("Manzilim, ertaga keling.", &list).0, "Navoiy 12, ertaga keling.");
        assert_eq!(apply_snippets("(manzilim)", &list).0, "(Navoiy 12)");
    }

    #[test]
    fn a_comma_the_model_put_between_its_words_does_not_stop_it() {
        let list = [snippet("ish manzilim", "Amir Temur 1")];
        assert_eq!(apply_snippets("Ish, manzilim.", &list).0, "Amir Temur 1");
        assert_eq!(apply_snippets("ish. Manzilim", &list).0, "ish. Manzilim", "a full stop means two sentences");
    }

    #[test]
    fn a_body_of_several_lines_comes_out_exactly_as_written() {
        let body = "Hurmatli mijoz,

Buyurtmangiz qabul qilindi.
  Rahmat!  ";
        let list = [snippet("javob", body)];
        assert_eq!(apply_snippets("Javob.", &list).0, body);
    }

    #[test]
    fn no_snippets_changes_nothing() {
        assert_eq!(apply_snippets("Salom.", &[]), ("Salom.".to_string(), false));
        assert_eq!(apply_snippets("", &[snippet("manzilim", "x")]), (String::new(), false));
        assert_eq!(apply_snippets("Manzilim", &[snippet("  ", "x")]), ("Manzilim".to_string(), false));
    }

    #[test]
    fn a_case_ending_on_the_trigger_still_fires_when_that_is_all_that_was_said() {
        let list = [snippet("manzilim", "Navoiy 12")];
        for said in ["Manzilimni.", "manzilimga", "Manzilimda", "manzilimizni", "Манзилимни"] {
            assert_eq!(fires(said, &list).as_deref(), Some("Navoiy 12"), "{said}");
        }
        let card = [snippet("karta raqami", "8600 1234 5678 9012")];
        assert_eq!(fires("Karta raqamimni", &card).as_deref(), Some("8600 1234 5678 9012"));
        assert_eq!(fires("karta raqamini", &card).as_deref(), Some("8600 1234 5678 9012"));
    }

    #[test]
    fn fillers_possessives_and_asking_words_around_it_do_not_matter() {
        let list = [snippet("ish manzili", "Amir Temur 1, 3-qavat")];
        for said in [
            "Ee, ish manzilimni yoz.",
            "Mm, ish manzili.",
            "Haligi, ish manzilini yozing.",
            "Mening ish manzilim",
            "Iltimos, ish manzilini qoʻying.",
            "Ээ, иш манзилимни ёз",
        ] {
            assert_eq!(fires(said, &list).as_deref(), Some("Amir Temur 1, 3-qavat"), "{said}");
        }
    }

    #[test]
    fn a_changed_order_still_fires() {
        let list = [snippet("bank rekvizitlari", "INN 123456789")];
        assert_eq!(fires("rekvizitlari bank", &list).as_deref(), Some("INN 123456789"));
        assert_eq!(fires("Bankning rekvizitlari", &list).as_deref(), Some("INN 123456789"));
    }

    #[test]
    fn a_close_spelling_from_the_model_still_fires() {
        let list = [snippet("telefon raqamim", "+998 90 123 45 67")];
        for said in ["telefon raqamm", "Telefon rakamim", "telifon raqamim", "Телефон рақамим", "telefon raqamimni yozing"] {
            assert_eq!(fires(said, &list).as_deref(), Some("+998 90 123 45 67"), "{said}");
        }
    }

    #[test]
    fn russian_and_english_triggers_bend_too() {
        let list = [snippet("мой адрес", "ул. Навои, 12"), snippet("email signature", "Best,\nSamir")];
        assert_eq!(fires("Вставь мой адрес", &list).as_deref(), Some("ул. Навои, 12"));
        assert_eq!(fires("адреса", &list).as_deref(), Some("ул. Навои, 12"));
        assert_eq!(fires("Um, paste my email signature.", &list).as_deref(), Some("Best,\nSamir"));
        assert_eq!(fires("email signatur", &list).as_deref(), Some("Best,\nSamir"));
    }

    #[test]
    fn a_lead_word_lets_a_changed_form_fire_inside_a_sentence() {
        let list = [snippet("manzilim", "Navoiy 12")];
        assert_eq!(fires("Bizga keling, shablon manzilimni, kutamiz.", &list).as_deref(), Some("Bizga keling, Navoiy 12, kutamiz."));
        assert_eq!(fires("Pochtaga yuboring: qolip manzilim", &list).as_deref(), Some("Pochtaga yuboring: Navoiy 12"));
        assert_eq!(fires("Отправьте на шаблон манзилим.", &list).as_deref(), Some("Отправьте на Navoiy 12."));
    }

    #[test]
    fn ordinary_sentences_that_only_come_close_do_not_fire() {
        let list = [snippet("manzilim", "Navoiy 12"), snippet("ish manzilim", "Amir Temur 1"), snippet("salom", "Assalomu alaykum!")];
        for said in [
            "Manzilimni oʻzgartirdim, endi boshqa joyda yashayman.",
            "Ertaga manzilimga kelasizmi?",
            "Ish joyimdan kech chiqdim.",
            "Ishim koʻp, keyinroq gaplashamiz.",
            "Salomatligim yaxshi.",
            "Salomlashdik va ketdik.",
            "Bugun ishda manzilni topolmadim.",
            "Ish manzilimni sizga keyin yuboraman, hozir vaqtim yoʻq.",
        ] {
            assert_eq!(fires(said, &list), None, "{said}");
        }
    }

    #[test]
    fn short_triggers_must_be_said_exactly() {
        let list = [snippet("uy", "Navoiy 12"), snippet("pin", "1234")];
        for said in ["u", "uyim", "uyda", "pul", "Pinni kiriting va kuting"] {
            assert_eq!(fires(said, &list), None, "{said}");
        }
        assert_eq!(fires("Uy.", &list).as_deref(), Some("Navoiy 12"));
        assert_eq!(fires("Pinni.", &list).as_deref(), Some("1234"), "a three-letter stem is still a word");
    }

    #[test]
    fn different_words_of_the_same_length_do_not_count_as_close() {
        let list = [snippet("hisob raqam", "20208000123456789001")];
        for said in ["Hisob kitob", "Kitob raqam", "hisoblar", "Raqam"] {
            assert_eq!(fires(said, &list), None, "{said}");
        }
    }

    #[test]
    fn never_two_at_once() {
        let list = [snippet("manzilim", "A"), snippet("telefonim", "B")];
        let (out, fired) = apply_snippets("manzilim va telefonim", &list);
        assert!(fired);
        assert!(out == "A va telefonim" || out == "manzilim va B", "{out}");
        let (twice, _) = apply_snippets("manzilim, manzilim", &[snippet("manzilim", "A")]);
        assert_eq!(twice.matches('A').count(), 1, "{twice}");
    }

    #[test]
    fn the_best_scoring_snippet_wins() {
        let list = [snippet("manzilim", "uy"), snippet("ish manzili", "ish")];
        assert_eq!(fires("Ish manzilim", &list).as_deref(), Some("ish"), "both words said beats one word said exactly");
        let close = [snippet("telefon raqamim", "+998"), snippet("telefon", "tel")];
        assert_eq!(fires("telefon raqamimni", &close).as_deref(), Some("+998"));
        assert_eq!(fires("Telefon", &close).as_deref(), Some("tel"));
    }

    #[test]
    fn the_score_says_how_sure_it_is() {
        let list = [snippet("ish manzilim", "x")];
        let exact = find_snippet("ish manzilim", &list).unwrap();
        let bent = find_snippet("ish manzilimni", &list).unwrap();
        let spelled = find_snippet("ish manzlimni", &list).unwrap();
        assert!((exact.score - 1.0).abs() < f32::EPSILON);
        assert!(bent.score < exact.score && bent.score >= SNIPPET_THRESHOLD, "{}", bent.score);
        assert!(spelled.score < bent.score && spelled.score >= SNIPPET_THRESHOLD, "{}", spelled.score);
        assert_eq!(find_snippet("ish joyim qayerda", &list), None);
    }

    #[test]
    fn a_trigger_made_of_an_asking_word_is_still_its_own_word() {
        let list = [snippet("yoz", "Yozma — gapiring, yozaman.")];
        assert_eq!(fires("Yoz.", &list).as_deref(), Some("Yozma — gapiring, yozaman."));
    }

    #[test]
    fn endings_come_off_in_the_order_uzbek_stacks_them() {
        assert!(stems("manzillarimizni").contains(&"manzil".to_string()));
        assert!(stems("raqamimni").contains(&"raqam".to_string()));
        assert!(!stems("uyda").contains(&"uy".to_string()), "too little left to be a word");
        assert_eq!(edit_distance("telefon", "telifon"), 1);
        assert_eq!(edit_distance("", "abc"), 3);
    }
}
