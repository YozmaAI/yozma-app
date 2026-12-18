//! Learning words from corrections: after a dictation is inserted, the person fixes a word in the
//! same field, and the fixed spelling joins the dictionary with what was heard as its mishearing.
//!
//! Careful on purpose. Only the part Yozma inserted is looked at, the rest of the field must be
//! unchanged, and only small word-for-word fixes count: rewriting a sentence is not a correction.
//!
//! A dictation may span lines (a list, a letter), and a field reads its line breaks back in its own
//! way: CR LF in Notepad, CR in rich edit boxes, a paragraph sign in some apps. So everything here
//! compares text with every run of white space taken as one space.

/// How many words may change before it is a rewrite rather than a fix.
const MAX_FIXES: usize = 2;

/// Pairs of (heard, written) for each word fixed inside the inserted text. `before` is the field
/// right after insertion, `after` the same field a little later. Empty whenever unsure.
pub fn corrections(inserted: &str, before: &str, after: &str) -> Vec<(String, String)> {
    let Some(edited) = edited_span(inserted, before, after) else { return Vec::new() };
    let inserted = one_space(inserted);

    let heard: Vec<&str> = words(&inserted);
    let written: Vec<&str> = words(&edited);
    if heard.len() != written.len() {
        return Vec::new();
    }
    let changed: Vec<(&str, &str)> =
        heard.iter().zip(&written).filter(|(a, b)| a.to_lowercase() != b.to_lowercase()).map(|(a, b)| (*a, *b)).collect();
    // A fix touches a word or two; changing a third of the words is rewriting.
    if changed.is_empty() || changed.len() > MAX_FIXES.min((heard.len() / 3).max(1)) {
        return Vec::new();
    }
    changed
        .into_iter()
        .filter(|(heard, written)| looks_like_a_fix(heard, written))
        .map(|(heard, written)| (heard.to_string(), written.to_string()))
        .collect()
}

/// What the inserted text became, when everything around it in the field stayed the same, with
/// white space evened out. `None` when unsure, or when nothing changed.
pub fn edited_span(inserted: &str, before: &str, after: &str) -> Option<String> {
    let (inserted, before, after) = (one_space(inserted), one_space(before), one_space(after));
    if inserted.is_empty() || before == after {
        return None;
    }
    // The last place it occurs: a dictation lands where the cursor was, usually the end.
    let at = before.rfind(&inserted)?;
    let (prefix, suffix) = (&before[..at], &before[at + inserted.len()..]);
    if after.len() < prefix.len() + suffix.len() || !after.starts_with(prefix) || !after.ends_with(suffix) {
        return None;
    }
    Some(after[prefix.len()..after.len() - suffix.len()].trim().to_string())
}

/// Whether a field still holds the dictation, however it writes its line breaks.
pub fn holds_dictation(field: &str, inserted: &str) -> bool {
    let inserted = one_space(inserted);
    !inserted.is_empty() && one_space(field).contains(&inserted)
}

/// Every run of white space (spaces, tabs, any line break or paragraph sign) as one space.
fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One reading of the field while a dictation is being watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// The field's text, or `None` when it cannot be read: focus went elsewhere, or it turned
    /// into a field that is never read, such as a password box.
    Field(Option<String>),
    /// A newer dictation took over.
    Stop,
}

/// Follows the field until the message is sent (the field empties), focus leaves it, it changes
/// beyond the inserted text, or `looks` run out. Returns the last text in which the dictation could
/// still be found, or `None` when a newer insertion took over. Pure, so every platform's watch is
/// the same loop around its own way of reading a field.
pub fn follow(before: &str, inserted: &str, looks: u32, mut next: impl FnMut() -> Look) -> Option<String> {
    let mut last = before.to_string();
    for _ in 0..looks {
        match next() {
            Look::Stop => return None,
            Look::Field(None) => break,
            Look::Field(Some(now)) if now.trim().is_empty() => break,
            Look::Field(Some(now)) if one_space(&now) == one_space(before) => {}
            Look::Field(Some(now)) => {
                if edited_span(inserted, before, &now).is_none() {
                    break;
                }
                last = now;
            }
        }
    }
    Some(last)
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|ch: char| !ch.is_alphanumeric() && !crate::is_apostrophe_like(ch) && ch != '-'))
        .filter(|word| !word.is_empty() && *word != "-")
        .collect()
}

/// A misheard spelling, not a different word chosen: close in letters, and a word at all.
fn looks_like_a_fix(heard: &str, written: &str) -> bool {
    let written_chars = written.chars().count();
    if !(2..=64).contains(&written_chars) || written.chars().all(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let a: Vec<char> = heard.to_lowercase().chars().collect();
    let b: Vec<char> = written.to_lowercase().chars().collect();
    // At most two letters in five differ: peymi and Payme yes, qolaman and kasalman no.
    levenshtein(&a, &b) * 5 <= a.len().max(b.len()) * 2
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_misheard_name_fixed_in_place_is_learned() {
        let inserted = "Ertaga klarion bilan uchrashamiz.";
        let before = format!("Salom!\n{inserted} ");
        let after = "Salom!\nErtaga Clarion bilan uchrashamiz. ";
        assert_eq!(corrections(inserted, &before, after), vec![("klarion".to_string(), "Clarion".to_string())]);
    }

    #[test]
    fn capitals_alone_are_not_a_fix() {
        let inserted = "toshkentga boraman";
        assert!(corrections(inserted, inserted, "Toshkentga boraman").is_empty());
    }

    #[test]
    fn a_different_word_chosen_is_not_learned() {
        let inserted = "bugun kelaman";
        assert!(corrections(inserted, inserted, "ertaga kelaman").is_empty());
    }

    #[test]
    fn a_rewritten_sentence_teaches_nothing() {
        let inserted = "men bugun ishga kech qolaman";
        assert!(corrections(inserted, inserted, "Men bugun ishga kelolmayman, kasalman").is_empty());
        assert!(corrections(inserted, inserted, "sen kecha uyga erta qolding").is_empty(), "too many words changed");
    }

    #[test]
    fn a_change_outside_what_was_inserted_is_left_alone() {
        let inserted = "peymi orqali toʻlang";
        let before = format!("Hurmatli mijoz, {inserted}");
        assert!(corrections(inserted, &before, "Hurmatli mijozlar, Payme orqali toʻlang").is_empty());
        assert!(corrections(inserted, &before, "boshqa matn").is_empty());
    }

    #[test]
    fn a_brand_heard_the_uzbek_way_is_learned() {
        let inserted = "peymi orqali toʻlab qoʻydim";
        assert_eq!(corrections(inserted, inserted, "Payme orqali toʻlab qoʻydim"), vec![("peymi".to_string(), "Payme".to_string())]);
    }

    #[test]
    fn numbers_and_one_letter_words_are_not_learned() {
        assert!(corrections("soat 3 da", "soat 3 da", "soat 4 da").is_empty());
        assert!(corrections("a yaxshi", "a yaxshi", "e yaxshi").is_empty());
    }

    #[test]
    fn punctuation_around_the_word_does_not_matter() {
        let inserted = "Salom, yozmo!";
        assert_eq!(corrections(inserted, inserted, "Salom, Yozma!"), vec![("yozmo".to_string(), "Yozma".to_string())]);
    }

    // ---- Several lines -------------------------------------------------------------------

    const LETTER: &str = "Assalomu alaykum, Anvar aka,\n\nPeymi orqali toʻlab qoʻydim.\n\nHurmat bilan,\nSamir";

    #[test]
    fn a_fix_inside_a_letter_is_learned_whatever_the_field_does_with_line_breaks() {
        for line_break in ["\n", "\r\n", "\r", "\u{2029}"] {
            let field = LETTER.replace('\n', line_break);
            let fixed = field.replace("Peymi", "Payme");
            assert!(holds_dictation(&field, LETTER), "{line_break:?}");
            assert_eq!(corrections(LETTER, &field, &fixed), vec![("Peymi".to_string(), "Payme".to_string())], "{line_break:?}");
        }
    }

    #[test]
    fn a_list_fix_is_learned_and_its_marks_are_not_words() {
        let list = "Bozordan olish kerak:\n- Sabzi\n- Kartoshka\n- Brokkoli";
        let fixed = "Bozordan olish kerak:\r\n- Sabzi\r\n- Kartoshka\r\n- Brokoli";
        assert_eq!(corrections(list, list, fixed), vec![("Brokkoli".to_string(), "Brokoli".to_string())]);
    }

    // ---- Following the field ---------------------------------------------------------------

    fn run(before: &str, inserted: &str, reads: Vec<Option<&str>>) -> Option<String> {
        let mut reads = reads.into_iter();
        follow(before, inserted, 10, || match reads.next() {
            Some(read) => Look::Field(read.map(str::to_string)),
            None => Look::Field(Some(before.to_string())),
        })
    }

    #[test]
    fn a_fix_then_send_keeps_the_fixed_text_and_teaches_the_word() {
        let before = "Peyme orqali toʻlang";
        let last = run(before, before, vec![Some(before), Some("Payme orqali toʻlang"), Some("")]).unwrap();
        assert_eq!(last, "Payme orqali toʻlang", "the empty field after sending is not what counts");
        assert_eq!(corrections(before, before, &last), vec![("Peyme".to_string(), "Payme".to_string())]);
    }

    #[test]
    fn a_fix_then_send_works_for_several_lines_too() {
        let fixed = LETTER.replace("Peymi", "Payme").replace('\n', "\r\n");
        let last = run(LETTER, LETTER, vec![Some(&LETTER.replace('\n', "\r\n")), Some(&fixed), Some("")]).unwrap();
        assert_eq!(corrections(LETTER, LETTER, &last), vec![("Peymi".to_string(), "Payme".to_string())]);
    }

    #[test]
    fn leaving_the_field_keeps_what_was_read_last() {
        let before = "salom dunyo";
        assert_eq!(run(before, before, vec![Some("salom dunya"), None]).as_deref(), Some("salom dunya"));
    }

    #[test]
    fn a_field_that_may_not_be_read_teaches_nothing() {
        // A password box reads as `None` from the very first look: the watch ends with nothing new.
        let before = "salom dunyo";
        let last = run(before, before, vec![None]).unwrap();
        assert_eq!(last, before);
        assert!(corrections(before, before, &last).is_empty());
    }

    #[test]
    fn a_rewrite_is_followed_but_teaches_nothing() {
        let before = "men bugun ishga kech qolaman";
        let last = run(before, before, vec![Some("Men bugun ishga kelolmayman, kasalman"), Some("")]).unwrap();
        assert!(corrections(before, before, &last).is_empty());
    }

    #[test]
    fn typing_elsewhere_in_the_field_stops_the_watch() {
        let before = "Eski gap. salom dunyo";
        let last = run(before, "salom dunyo", vec![Some("Yangi gap. salom dunyo")]);
        assert_eq!(last.as_deref(), Some(before));
    }

    #[test]
    fn a_newer_insertion_ends_the_watch() {
        assert_eq!(follow("a", "a", 5, || Look::Stop), None);
    }
}
