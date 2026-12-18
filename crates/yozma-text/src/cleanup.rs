//! Light cleanup, by rule and offline: filler sounds, words said twice by accident, and the small
//! things a person fixes without thinking. Heavier edits go to a model and can be undone.

use crate::{map_sentence_starts, split_words};

/// Sounds, not words: nothing here means anything when it stands alone. Not `er`, which is a
/// husband, and not `haligi`, which can be "that one": taking those out could change the meaning.
const FILLERS: &[&str] = &[
    "ee", "eee", "eeee", "aa", "aaa", "mm", "mmm", "hm", "hmm", "hmmm", "xm", "xmm", "uh", "uhh", "um", "umm", "erm", "ээ", "эээ", "ээээ",
    "аа", "ааа", "мм", "ммм", "хм", "хмм", "ҳм", "ҳмм", "э", "ээм",
];

/// Said twice on purpose: "sekin sekin", "tez tez". Removing one would change what was meant.
const MEANT_TWICE: &[&str] = &[
    "sekin",
    "asta",
    "tez",
    "katta",
    "kichik",
    "oz",
    "koʻp",
    "ko'p",
    "yaxshi",
    "yana",
    "goh",
    "ba'zi",
    "baʼzi",
    "qator",
    "bir",
    "ikki",
    "uch",
    "uzoq",
    "qora",
    "oq",
    "kam",
    "dam",
    "hali",
    "endi",
    "qayta",
    "very",
    "so",
    "no",
    "да",
    "нет",
    "очень",
    "секин",
    "аста",
    "тез",
    "катта",
    "кичик",
    "оз",
    "кўп",
    "яхши",
    "яна",
    "гоҳ",
    "бир",
    "икки",
    "уч",
    "узоқ",
    "қора",
    "оқ",
    "кам",
    "дам",
    "ҳали",
    "энди",
    "қайта",
];

fn is_filler(word: &str) -> bool {
    let lower = word.to_lowercase();
    FILLERS.contains(&lower.as_str())
}

fn is_meant_twice(word: &str) -> bool {
    let lower = word.to_lowercase();
    MEANT_TWICE.contains(&lower.as_str())
}

/// Drops filler sounds with the space and any comma that came with them.
fn remove_fillers(text: &str) -> String {
    let runs = split_words(text);
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < runs.len() {
        let (run, is_word) = runs[index];
        if is_word && is_filler(run) {
            index += 1;
            // What follows the filler goes with it if it is only there because of the filler.
            if let Some((gap, false)) = runs.get(index) {
                let keeps_end = gap.contains(['.', '!', '?', '…']);
                if !keeps_end {
                    let had_space = gap.chars().any(char::is_whitespace);
                    if had_space && !out.is_empty() && !out.ends_with(char::is_whitespace) {
                        // A line break that came after the filler is the speaker's layout: it stays.
                        out.push(if gap.contains('\n') { '\n' } else { ' ' });
                    }
                    index += 1;
                }
            }
            continue;
        }
        out.push_str(run);
        index += 1;
    }
    out
}

/// "ertaga ertaga keldi" becomes "ertaga keldi". Only with nothing but a space in between.
fn remove_repeats(text: &str) -> String {
    let runs = split_words(text);
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < runs.len() {
        let (run, is_word) = runs[index];
        out.push_str(run);
        index += 1;
        if !is_word || is_meant_twice(run) {
            continue;
        }
        while let (Some((gap, false)), Some((next, true))) = (runs.get(index), runs.get(index + 1)) {
            // Not across a line: the same word ending one line and starting the next was meant.
            if gap.chars().all(char::is_whitespace) && !gap.contains('\n') && next.to_lowercase() == run.to_lowercase() {
                index += 2;
            } else {
                break;
            }
        }
    }
    out
}

/// One space between words and none before punctuation. Line breaks are the speaker's layout
/// (a list, a greeting, paragraphs) and stay, with at most one empty line between paragraphs.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim().split('\n').map(tidy_line) {
        if line.is_empty() && lines.last().is_some_and(String::is_empty) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn tidy_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !matches!(ch, ',' | '.' | '!' | '?' | ':' | ';' | ')') && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.push(ch);
    }
    out
}

pub fn clean_up_light(text: &str) -> String {
    let tidied = tidy(&remove_repeats(&remove_fillers(text)));
    map_sentence_starts(&tidied, |ch, out| out.extend(ch.to_uppercase()))
}

/// For a terminal: the same cleanup, but on one line and with no capital added, since a command
/// is not a sentence and a line break there would run it.
pub fn clean_up_plain(text: &str) -> String {
    one_line(&tidy(&remove_repeats(&remove_fillers(text))))
}

/// Line breaks become spaces.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filler_sounds_go_and_everything_else_stays() {
        assert_eq!(clean_up_light("ee salom hmm bugun soat uchda"), "Salom bugun soat uchda");
        assert_eq!(clean_up_light("ээ, салом, мм, бугун"), "Салом, бугун");
        assert_eq!(clean_up_light("um let me think, uh, yes"), "Let me think, yes");
    }

    #[test]
    fn line_breaks_paragraphs_and_lists_survive() {
        let said = "Assalomu alaykum, Anvar aka,\n\n\nErtaga  keling.\r\nHurmat bilan,\nSamir";
        assert_eq!(clean_up_light(said), "Assalomu alaykum, Anvar aka,\n\nErtaga keling.\nHurmat bilan,\nSamir");
        let list = "Bozordan olish kerak:\n- Sabzi\n- Piyoz \n- Kartoshka";
        assert_eq!(clean_up_light(list), "Bozordan olish kerak:\n- Sabzi\n- Piyoz\n- Kartoshka");
        assert_eq!(clean_up_light("Salom\nee bugun"), "Salom\nbugun");
        assert_eq!(clean_up_light("Ha\nha"), "Ha\nha", "not a stutter across lines");
    }

    #[test]
    fn a_terminal_gets_one_line_and_no_capital() {
        assert_eq!(clean_up_plain("git status\nee git log"), "git status git log");
        assert_eq!(clean_up_plain("npm run build"), "npm run build");
    }

    #[test]
    fn a_word_that_only_looks_like_a_filler_stays() {
        assert_eq!(clean_up_light("Eemaslik kerak"), "Eemaslik kerak");
        assert_eq!(clean_up_light("hmmm"), "");
    }

    #[test]
    fn words_said_twice_by_accident_become_one() {
        assert_eq!(clean_up_light("ertaga ertaga keldi"), "Ertaga keldi");
        assert_eq!(clean_up_light("men men men keldim"), "Men keldim");
        assert_eq!(clean_up_light("Завтра завтра приду"), "Завтра приду");
    }

    #[test]
    fn words_said_twice_on_purpose_stay() {
        assert_eq!(clean_up_light("sekin sekin yur"), "Sekin sekin yur");
        assert_eq!(clean_up_light("tez tez keling"), "Tez tez keling");
    }

    #[test]
    fn a_repeat_across_punctuation_is_not_a_repeat() {
        assert_eq!(clean_up_light("Keldi. Keldi va ketdi"), "Keldi. Keldi va ketdi");
    }

    #[test]
    fn spaces_and_capitals_are_put_right() {
        assert_eq!(clean_up_light("salom ,  bugun   keldim . ertaga kelaman"), "Salom, bugun keldim. Ertaga kelaman");
        assert_eq!(clean_up_light("oʻzbekiston"), "Oʻzbekiston");
        assert_eq!(clean_up_light("ўзбекистон"), "Ўзбекистон");
    }

    #[test]
    fn what_looks_like_a_sentence_end_or_a_capital_is_left_where_it_means_something() {
        assert_eq!(clean_up_light("my.gov.uz sayti"), "My.gov.uz sayti");
        assert_eq!(clean_up_light("bu my.gov.uz va 3.5 ta"), "Bu my.gov.uz va 3.5 ta");
        assert_eq!(clean_up_light("iPhone oldim"), "iPhone oldim");
        assert_eq!(clean_up_light("er va xotin keldi"), "Er va xotin keldi");
    }

    #[test]
    fn nothing_is_invented_and_a_number_starts_nothing() {
        assert_eq!(clean_up_light("12 ta kitob"), "12 ta kitob");
        assert_eq!(clean_up_light(""), "");
    }
}
