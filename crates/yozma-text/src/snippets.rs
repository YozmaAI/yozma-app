//! A word said out loud that stands for a longer text.

use crate::dictionary::{key, split_keys};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub trigger: String,
    pub body: String,
}

/// Replaces each trigger said as whole words, in either script and whatever the capitals, along
/// with the sentence's closing dot if the trigger was all that was said. Returns whether any fired.
pub fn apply_snippets(text: &str, snippets: &[Snippet]) -> (String, bool) {
    let mut triggers: Vec<(Vec<String>, &str)> = snippets
        .iter()
        .map(|snippet| (split_keys(&snippet.trigger), snippet.body.as_str()))
        .filter(|(tokens, _)| !tokens.is_empty())
        .collect();
    if triggers.is_empty() {
        return (text.to_string(), false);
    }
    // Longest first, so "mening manzilim" wins over "manzilim".
    triggers.sort_by_key(|(tokens, _)| std::cmp::Reverse(tokens.len()));

    let runs = crate::split_words(text);
    let keys: Vec<Option<String>> = runs.iter().map(|(run, is_word)| is_word.then(|| key(run))).collect();
    let mut out = String::with_capacity(text.len());
    let mut fired = false;
    let mut index = 0;
    'outer: while index < runs.len() {
        for (tokens, body) in &triggers {
            if let Some(next) = match_spoken(&runs, &keys, index, tokens) {
                let said_alone = runs[..index].iter().all(|(_, is_word)| !is_word);
                out.push_str(body);
                fired = true;
                index = next;
                // Said alone, the dot belonged to the spoken word, not to a card number or an address.
                if said_alone && index + 1 == runs.len() && matches!(runs[index].0.trim(), "." | "!" | "?") {
                    index += 1;
                }
                continue 'outer;
            }
        }
        out.push_str(runs[index].0);
        index += 1;
    }
    (out, fired)
}

/// Like the dictionary's match, but a speech model may put a comma or a dash between the words of
/// a trigger said in one breath, so that is allowed between them too.
fn match_spoken(runs: &[(&str, bool)], keys: &[Option<String>], start: usize, tokens: &[String]) -> Option<usize> {
    let mut index = start;
    for (position, token) in tokens.iter().enumerate() {
        if position > 0 {
            let (between, is_word) = runs.get(index)?;
            if *is_word || !between.chars().all(|ch| ch.is_whitespace() || matches!(ch, ',' | '-' | '–' | '—')) {
                return None;
            }
            index += 1;
        }
        if keys.get(index)?.as_deref() != Some(token.as_str()) {
            return None;
        }
        index += 1;
    }
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(trigger: &str, body: &str) -> Snippet {
        Snippet { trigger: trigger.into(), body: body.into() }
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
    }
}
