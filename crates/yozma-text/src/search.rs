//! Finding words in what was said, however each side is spelled: "uçraşuv", "uchrashuv" and "учрашув"
//! are one word here. A typed word finds those that begin with it, which in Uzbek is the word with
//! any ending, and all that was typed must be found. This and the choice of excerpt follow
//! OpenWhispr's note search (MIT, see NOTICE.md).

use crate::{ApostropheStyle, cyrillic_to_latin, has_cyrillic, is_apostrophe_like};

/// More than anyone types; each is a bit of [`Query::words_in`].
const MAX_WORDS: usize = 16;
/// How much of the text an excerpt shows before the found word, and in all.
const EXCERPT_LEAD: usize = 24;
const EXCERPT_CHARS: usize = 120;

/// Latin and Cyrillic letters are below this.
const KNOWN_LETTERS: u32 = 0x500;

/// What was typed in the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    words: Vec<String>,
    /// The letters a found word can begin with, by their number up to [`KNOWN_LETTERS`]. Most words
    /// of a meeting are passed over by this alone, without being folded.
    first: Vec<bool>,
}

/// A run of an excerpt: a found word, or what stands between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcerptPart {
    pub text: String,
    pub found: bool,
}

/// One spelling for all: the 1995 letters without their signs, which many leave out.
fn fold(word: &str) -> String {
    if word.is_ascii() && !word.contains(['\'', '`']) {
        return word.to_ascii_lowercase();
    }
    let lower = word.to_lowercase();
    let latin = if has_cyrillic(&lower) { cyrillic_to_latin(&lower, ApostropheStyle::Official) } else { lower };
    let mut out = String::with_capacity(latin.len());
    for ch in latin.chars() {
        match ch {
            'ş' | 'ș' => out.push_str("sh"),
            'ç' => out.push_str("ch"),
            'ö' => out.push('o'),
            'ğ' => out.push('g'),
            _ if is_apostrophe_like(ch) => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Where each word begins and ends. A sign inside a word belongs to it, and so does one after
/// o and g, where it is part of the letter; quotes around a word do not.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|ch: char| !ch.is_alphanumeric() && !is_apostrophe_like(ch)).filter_map(move |run| {
        let word = run.trim_start_matches(is_apostrophe_like);
        let bare = word.trim_end_matches(is_apostrophe_like);
        let sign = if bare.ends_with(['o', 'g', 'O', 'G']) { word[bare.len()..].chars().next().map_or(0, char::len_utf8) } else { 0 };
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        (!bare.is_empty()).then(|| (start, &word[..bare.len() + sign]))
    })
}

impl Query {
    /// `None` when there is nothing in it to look for.
    pub fn new(typed: &str) -> Option<Self> {
        let mut found: Vec<String> = Vec::new();
        for (_, word) in words(typed) {
            let word = fold(word);
            if !word.is_empty() && !found.contains(&word) && found.len() < MAX_WORDS {
                found.push(word);
            }
        }
        if found.is_empty() {
            return None;
        }
        let can_begin = |letter: u32| {
            let folded = fold(&char::from_u32(letter).map(String::from).unwrap_or_default());
            // One that leaves nothing, as ъ, says nothing about the word.
            folded.is_empty() || found.iter().any(|word| word.chars().next() == folded.chars().next())
        };
        let first = (0..KNOWN_LETTERS).map(can_begin).collect();
        Some(Self { words: found, first })
    }

    /// Which of the typed words this one begins with, a bit for each.
    fn bits(&self, word: &str) -> u32 {
        let first = word.chars().next().map_or(0, u32::from);
        if self.first.get(first as usize) == Some(&false) {
            return 0;
        }
        let word = fold(word);
        self.words.iter().enumerate().filter(|(_, typed)| word.starts_with(typed.as_str())).fold(0, |bits, (index, _)| bits | 1 << index)
    }

    /// Which of the typed words are in the text, a bit for each.
    pub fn words_in(&self, text: &str) -> u32 {
        words(text).fold(0, |bits, (_, word)| bits | self.bits(word))
    }

    /// How many words are looked for: the bits that `words_in` can have.
    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// Never: a query has at least one word.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether these bits, put together from anywhere, are all that was typed.
    pub fn is_all(&self, bits: u32) -> bool {
        bits == (1 << self.words.len()) - 1
    }

    /// The whole text, with the found words apart from the rest.
    pub fn mark(&self, text: &str) -> Vec<ExcerptPart> {
        let mut parts = Vec::new();
        let mut done = 0;
        for (start, word) in words(text).filter(|(_, word)| self.bits(word) != 0) {
            if start > done {
                parts.push(ExcerptPart { text: text[done..start].into(), found: false });
            }
            parts.push(ExcerptPart { text: word.into(), found: true });
            done = start + word.len();
        }
        if done < text.len() {
            parts.push(ExcerptPart { text: text[done..].into(), found: false });
        }
        parts
    }

    /// The text around the first found word, or its beginning, cut between words.
    pub fn excerpt(&self, text: &str) -> Vec<ExcerptPart> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (hit, hit_end) =
            words(&text).find(|(_, word)| self.bits(word) != 0).map_or((0, 0), |(start, word)| (start, start + word.len()));
        let mut start = text[..hit].char_indices().rev().nth(EXCERPT_LEAD - 1).map_or(0, |(at, _)| at);
        if start > 0 {
            start = text[start..hit].find(' ').map_or(start, |space| start + space + 1);
        }
        let mut end = text[start..].char_indices().nth(EXCERPT_CHARS).map_or(text.len(), |(at, _)| start + at).max(hit_end);
        if end < text.len() {
            end = text[..end].rfind(' ').filter(|&space| space > hit_end.max(start)).unwrap_or(end);
        }
        let mut parts = self.mark(&text[start..end]);
        if start > 0 {
            parts.insert(0, ExcerptPart { text: "…".into(), found: false });
        }
        if end < text.len() {
            parts.push(ExcerptPart { text: "…".into(), found: false });
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finds(typed: &str, text: &str) -> bool {
        let query = Query::new(typed).unwrap();
        query.is_all(query.words_in(text))
    }

    /// Found words in brackets.
    fn shown(parts: &[ExcerptPart]) -> String {
        parts.iter().map(|part| if part.found { format!("[{}]", part.text) } else { part.text.clone() }).collect()
    }

    #[test]
    fn a_word_is_found_in_every_spelling() {
        for typed in ["uçraşuv", "uchrashuv", "учрашув", "UCHRASHUV"] {
            for text in ["Ertangi uçraşuvda", "Ertangi uchrashuvda", "Эртанги учрашувда"] {
                assert!(finds(typed, text), "{typed} in {text}");
            }
        }
        for typed in ["o'zbek", "oʻzbek", "özbek", "ўзбек", "ozbek"] {
            for text in ["O‘zbekiston", "Özbekiston", "Ўзбекистон"] {
                assert!(finds(typed, text), "{typed} in {text}");
            }
        }
        assert!(finds("договор", "Подписали договором"));
        assert!(finds("maʼno", "ma'nosi"));
        for (typed, text) in [
            ("yer", "Ер"),
            ("yolka", "Ёлка"),
            ("choy", "Чой"),
            ("shahar", "ŞAHAR"),
            ("sirk", "Цирк"),
            ("gʻalaba", "ҒАЛАБА"),
            ("yurak", "Юрак"),
            ("ҳафта", "hafta"),
        ] {
            assert!(finds(typed, text), "{typed} in {text}");
        }
    }

    #[test]
    fn a_word_is_found_from_its_beginning_only() {
        assert!(finds("narx", "Narxlarni kelishdik"));
        assert!(!finds("arx", "Narxlarni kelishdik"));
        assert!(!finds("narxlar", "Narx baland"));
    }

    #[test]
    fn every_typed_word_must_be_there_in_any_order() {
        assert!(finds("juma narx", "Narxni juma kuni aytaman."));
        assert!(!finds("juma reklama", "Narxni juma kuni aytaman."));
        let query = Query::new("juma narx").unwrap();
        assert!(query.is_all(query.words_in("Juma kuni.") | query.words_in("Narx qancha?")));
    }

    #[test]
    fn nothing_to_look_for_is_no_query() {
        for typed in ["", "  ", "?!", "'"] {
            assert_eq!(Query::new(typed), None, "{typed:?}");
        }
        assert!(finds("a b c d e f g h i j k l m n o p q r", "a b c d e f g h i j k l m n o p"));
    }

    #[test]
    fn found_words_are_marked_whole_and_quotes_are_not() {
        let query = Query::new("reja tog'").unwrap();
        assert_eq!(shown(&query.mark("“Rejalar” va 'reja', togʻ tomonda.")), "“[Rejalar]” va '[reja]', [togʻ] tomonda.");
    }

    #[test]
    fn an_excerpt_is_cut_between_words_around_the_find() {
        let query = Query::new("shartnoma").unwrap();
        let text = format!("{}shartnomani juma kuni imzolaymiz {}", "gap ".repeat(60), "keyin ".repeat(60));
        let excerpt = shown(&query.excerpt(&text));
        assert!(excerpt.starts_with("…gap gap") && excerpt.ends_with("keyin…"), "{excerpt}");
        assert!(excerpt.contains(" [shartnomani] juma "), "{excerpt}");
        assert!(excerpt.chars().count() < EXCERPT_CHARS + 6, "{excerpt}");
        assert_eq!(shown(&query.excerpt("Шартнома\n тайёр")), "[Шартнома] тайёр");
        assert_eq!(shown(&query.excerpt("Boshqa gap")), "Boshqa gap");
        assert_eq!(query.excerpt(""), []);
        // One word longer than an excerpt.
        query.excerpt(&format!("{} shartnoma{}", "ў".repeat(300), "ў".repeat(300)));
    }
}
