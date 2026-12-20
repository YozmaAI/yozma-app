//! Learning words from corrections: after a dictation is inserted, the person fixes a word in the
//! same field, and the fixed spelling joins the dictionary with what was heard as its mishearing.
//!
//! Careful on purpose. Only the part Yozma inserted is looked at, the rest of the field must be
//! unchanged, and only small fixes count: a word misheard (`peymi` → `Payme`), a name heard in two
//! pieces (`Abdu rahmon` → `Abdurahmon`), a brand's own capitals (`iphone` → `iPhone`). Rewriting a
//! sentence, choosing another word, changing a word's ending (`kelaman` → `kelamiz`), deleting or
//! adding words: none of that is a mishearing, and none of it is learned.
//!
//! The two texts are lined up word by word, so words the person added or deleted around a fix do
//! not hide it. Each fix found is rated: a name or brand fixed to something that sounds the same is
//! learned at once, anything else only once the same fix has been seen twice (`learns_now`).
//!
//! A dictation may span lines (a list, a letter), and a field reads its line breaks back in its own
//! way: CR LF in Notepad, CR in rich edit boxes, a paragraph sign in some apps. Some fields turn a
//! typed apostrophe into a curly one. So everything here compares text with every run of white
//! space taken as one space and every apostrophe as one apostrophe.
//!
//! Pure on purpose: the desktop's field reader, the phone's accessibility service and the phone's
//! own keyboard all feed the same functions.

use crate::dictionary::{ENDINGS, key};
use crate::is_apostrophe_like;

/// How many fixes one dictation may teach. More than that is rewriting.
const MAX_FIXES: usize = 3;
/// The most words a name may have on either side of a fix: `Abdu rahmon` → `Abdurahmon`.
const MAX_PHRASE: usize = 3;
/// A run of more changed words than this is rewritten, not fixed.
const LONGEST_HUNK: usize = 4;
/// Same as the dictionary's own limit.
const MAX_TERM_CHARS: usize = 64;

/// How sure a fix is a mishearing. Compared as `Medium < High`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    /// A plausible fix, learned when it has been seen twice.
    Medium,
    /// A name or brand fixed to what sounds the same, or the same fix twice in one dictation.
    High,
}

impl Confidence {
    /// How many times the same fix has to be seen before it is learned.
    pub fn sightings_needed(self) -> u32 {
        match self {
            Confidence::High => 1,
            Confidence::Medium => 2,
        }
    }
}

/// Whether a fix seen `seen` times, the strongest of them rated `confidence`, should be learned.
pub fn learns_now(confidence: Confidence, seen: u32) -> bool {
    seen >= confidence.sightings_needed()
}

/// One fix: what Yozma wrote and what the person made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// What was heard, as Yozma wrote it, without punctuation or a case ending both share.
    pub heard: String,
    /// The person's spelling, which becomes the dictionary word.
    pub written: String,
    pub confidence: Confidence,
}

/// Every fix the person made inside the inserted text. `before` is the field right after
/// insertion, `after` the same field a little later. Empty whenever unsure.
pub fn find_corrections(inserted: &str, before: &str, after: &str) -> Vec<Correction> {
    let Some(edited) = edited_span(inserted, before, after) else { return Vec::new() };
    corrections_between(&one_space(inserted), &edited)
}

/// The fixes that turn `heard`, the text Yozma put in, into `written`, the same stretch of text as
/// it is now. For a caller that already knows the stretch, such as a keyboard of its own.
pub fn corrections_between(heard: &str, written: &str) -> Vec<Correction> {
    let heard = words_of(heard);
    let written = words_of(written);
    if heard.is_empty() || written.is_empty() {
        return Vec::new();
    }
    let ops = align(&heard, &written);
    let kept = ops.iter().filter(|op| matches!(op, Op::Same(..))).count();
    // Most of the dictation has to stay as it was, or it was rewritten. A word or two dictated
    // on its own has no rest to keep.
    if heard.len() >= 3 && kept * 2 < heard.len() {
        return Vec::new();
    }
    let hunks = hunks(&ops);
    let replaced: Vec<&Hunk> = hunks.iter().filter(|hunk| !hunk.heard.is_empty() && !hunk.written.is_empty()).collect();
    let replaced_words: usize = replaced.iter().map(|hunk| hunk.heard.len()).sum();
    if replaced.len() > MAX_FIXES || replaced_words > MAX_FIXES.max(heard.len() / 3) {
        return Vec::new();
    }

    // Words that stayed the same to the dictionary but not to the eye: a brand's own capitals.
    let recapitalized = ops.iter().filter_map(|op| match *op {
        Op::Same(i, j) if heard[i].text != written[j].text => {
            judge(heard[i].text, written[j].text, written[j].starts_sentence).map(|(fix, _)| fix)
        }
        _ => None,
    });
    let mut found: Vec<(Correction, u32)> = Vec::new();
    for fix in replaced.iter().flat_map(|hunk| fixes_in(hunk, &heard, &written)).chain(recapitalized) {
        {
            match found.iter_mut().find(|(seen, _)| seen.written == fix.written && key(&seen.heard) == key(&fix.heard)) {
                Some((seen, count)) => {
                    *count += 1;
                    seen.confidence = seen.confidence.max(fix.confidence);
                }
                None => found.push((fix, 1)),
            }
        }
    }
    let unchanged: Vec<&str> =
        ops.iter().filter_map(|op| if let Op::Same(index, _) = op { Some(heard[*index].key.as_str()) } else { None }).collect();
    found
        .into_iter()
        .map(|(mut fix, count)| {
            if count >= 2 {
                // Fixed the same way twice in one go: no doubt about it.
                fix.confidence = Confidence::High;
            } else if unchanged.contains(&key(&fix.heard).as_str()) {
                // The same word was left alone elsewhere in the dictation: it may be a word after all.
                fix.confidence = Confidence::Medium;
            }
            fix
        })
        .take(MAX_FIXES)
        .collect()
}

/// Pairs of (heard, written) for each fix inside the inserted text, however sure. See
/// `find_corrections` for how sure each one is.
pub fn corrections(inserted: &str, before: &str, after: &str) -> Vec<(String, String)> {
    find_corrections(inserted, before, after).into_iter().map(|fix| (fix.heard, fix.written)).collect()
}

/// What the inserted text became, when everything around it in the field stayed the same, with
/// white space evened out. `None` when unsure, or when nothing changed.
pub fn edited_span(inserted: &str, before: &str, after: &str) -> Option<String> {
    let (inserted, before, after) = (spaced(inserted), spaced(before), spaced(after));
    let (inserted_cmp, before_cmp, after_cmp) = (comparable(&inserted), comparable(&before), comparable(&after));
    if inserted.is_empty() || before_cmp == after_cmp {
        return None;
    }
    // The last place it occurs: a dictation lands where the cursor was, usually the end.
    let at = rfind(&before_cmp, &inserted_cmp)?;
    let (prefix, suffix) = (&before_cmp[..at], &before_cmp[at + inserted.len()..]);
    if after.len() < prefix.len() + suffix.len() || !after_cmp.starts_with(prefix) || !after_cmp.ends_with(suffix) {
        return None;
    }
    Some(after[prefix.len()..after.len() - suffix.len()].iter().collect::<String>().trim().to_string())
}

/// Whether a field still holds the dictation, however it writes its line breaks and apostrophes.
pub fn holds_dictation(field: &str, inserted: &str) -> bool {
    let inserted = comparable(&spaced(inserted));
    !inserted.is_empty() && rfind(&comparable(&spaced(field)), &inserted).is_some()
}

/// Every run of white space (spaces, tabs, any line break or paragraph sign) as one space.
fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn spaced(text: &str) -> Vec<char> {
    one_space(text).chars().collect()
}

/// One character for one character, so that positions found here hold in the text as written.
fn comparable(text: &[char]) -> Vec<char> {
    text.iter()
        .map(|&ch| match ch {
            ch if is_apostrophe_like(ch) => '\'',
            '“' | '”' | '„' | '«' | '»' => '"',
            '\u{00A0}' => ' ',
            ch => ch,
        })
        .collect()
}

fn rfind(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).rev().find(|&at| haystack[at..at + needle.len()] == *needle)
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
    let unchanged = comparable(&spaced(before));
    for _ in 0..looks {
        match next() {
            Look::Stop => return None,
            Look::Field(None) => break,
            Look::Field(Some(now)) if now.trim().is_empty() => break,
            Look::Field(Some(now)) if comparable(&spaced(&now)) == unchanged => {}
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

// ---- Words -------------------------------------------------------------------------------------

#[derive(Debug)]
struct Word<'a> {
    text: &'a str,
    key: String,
    /// A capital here says nothing about the word: every sentence starts with one.
    starts_sentence: bool,
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || is_apostrophe_like(ch) || ch == '-'
}

fn words_of(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut at_start = true;
    for raw in text.split_whitespace() {
        let word = trim_word(raw);
        if !word.is_empty() && word.chars().any(char::is_alphanumeric) {
            out.push(Word { text: word, key: key(word), starts_sentence: at_start });
            at_start = false;
        }
        let tail = raw.trim_end_matches(['"', ')', ']', '»', '”', '’', '\'']);
        if tail.ends_with(['.', '!', '?', '…', ':']) {
            at_start = true;
        }
    }
    out
}

/// Punctuation off both ends. An apostrophe stays at the end only where Uzbek writes one there
/// (`bogʻ`), never at the start, where it is a quotation mark.
fn trim_word(raw: &str) -> &str {
    let word = raw.trim_matches(|ch: char| !is_word_char(ch));
    let word = word.trim_start_matches(|ch: char| is_apostrophe_like(ch) || ch == '-');
    let mut end = word.len();
    for (index, ch) in word.char_indices().rev() {
        if ch == '-' {
            end = index;
            continue;
        }
        if is_apostrophe_like(ch) {
            let before = word[..index].chars().next_back();
            if before.is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'o' | 'g')) {
                break;
            }
            end = index;
            continue;
        }
        break;
    }
    &word[..end]
}

// ---- Lining the texts up -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Same(usize, usize),
    Changed(usize, usize),
    Removed(usize),
    Added(usize),
}

/// Word by word, cheapest first. A change between words that look alike costs less than one
/// between different words, so `klarion` lines up with `Clarion` and not with a word typed next to it.
fn align(heard: &[Word<'_>], written: &[Word<'_>]) -> Vec<Op> {
    const GAP: u32 = 2;
    let (n, m) = (heard.len(), written.len());
    let change = |i: usize, j: usize| -> u32 {
        if heard[i].key == written[j].key {
            0
        } else if looks_alike(&heard[i].key, &written[j].key) {
            1
        } else {
            3
        }
    };
    let mut cost = vec![vec![0u32; m + 1]; n + 1];
    for (i, row) in cost.iter_mut().enumerate() {
        row[0] = i as u32 * GAP;
    }
    for (j, cell) in cost[0].iter_mut().enumerate() {
        *cell = j as u32 * GAP;
    }
    for i in 1..=n {
        for j in 1..=m {
            cost[i][j] = (cost[i - 1][j - 1] + change(i - 1, j - 1)).min(cost[i - 1][j] + GAP).min(cost[i][j - 1] + GAP);
        }
    }
    let mut ops = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && cost[i][j] == cost[i - 1][j - 1] + change(i - 1, j - 1) {
            let same = heard[i - 1].key == written[j - 1].key;
            ops.push(if same { Op::Same(i - 1, j - 1) } else { Op::Changed(i - 1, j - 1) });
            i -= 1;
            j -= 1;
        } else if i > 0 && cost[i][j] == cost[i - 1][j] + GAP {
            ops.push(Op::Removed(i - 1));
            i -= 1;
        } else {
            ops.push(Op::Added(j - 1));
            j -= 1;
        }
    }
    ops.reverse();
    ops
}

/// A run of changed words between words that stayed: the heard words and what took their place.
#[derive(Debug, Default)]
struct Hunk {
    heard: Vec<usize>,
    written: Vec<usize>,
}

fn hunks(ops: &[Op]) -> Vec<Hunk> {
    let mut out = Vec::new();
    let mut current = Hunk::default();
    for op in ops {
        match *op {
            Op::Same(..) => {
                if !current.heard.is_empty() || !current.written.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            Op::Changed(i, j) => {
                current.heard.push(i);
                current.written.push(j);
            }
            Op::Removed(i) => current.heard.push(i),
            Op::Added(j) => current.written.push(j),
        }
    }
    if !current.heard.is_empty() || !current.written.is_empty() {
        out.push(current);
    }
    out
}

/// The fixes inside one run of changed words. Word for word where the counts agree; otherwise the
/// best pair of short stretches, so a name heard in two pieces or a word typed beside a fix is found.
fn fixes_in(hunk: &Hunk, heard: &[Word<'_>], written: &[Word<'_>]) -> Vec<Correction> {
    if hunk.heard.len() > LONGEST_HUNK || hunk.written.len() > LONGEST_HUNK {
        return Vec::new();
    }
    if hunk.heard.len() == hunk.written.len() {
        let pairwise: Vec<Correction> = hunk
            .heard
            .iter()
            .zip(&hunk.written)
            .filter_map(|(&i, &j)| judge(heard[i].text, written[j].text, written[j].starts_sentence).map(|(fix, _)| fix))
            .collect();
        if !pairwise.is_empty() || hunk.heard.len() == 1 {
            return pairwise;
        }
    }
    let mut best: Option<(Correction, u32, usize)> = None;
    for heard_range in stretches(&hunk.heard) {
        for written_range in stretches(&hunk.written) {
            let said = join(heard, heard_range);
            let wrote = join(written, written_range);
            let Some((fix, distance)) = judge(&said, &wrote, written[written_range[0]].starts_sentence) else { continue };
            let covered = heard_range.len() + written_range.len();
            let better = best.as_ref().is_none_or(|(kept, kept_distance, kept_covered)| {
                (fix.confidence, std::cmp::Reverse(distance), covered) > (kept.confidence, std::cmp::Reverse(*kept_distance), *kept_covered)
            });
            if better {
                best = Some((fix, distance, covered));
            }
        }
    }
    best.map(|(fix, ..)| vec![fix]).unwrap_or_default()
}

/// Every run of one to `MAX_PHRASE` neighbouring words.
fn stretches(indexes: &[usize]) -> impl Iterator<Item = &[usize]> {
    (0..indexes.len()).flat_map(move |start| (start + 1..=indexes.len().min(start + MAX_PHRASE)).map(move |end| &indexes[start..end]))
}

fn join(words: &[Word<'_>], indexes: &[usize]) -> String {
    indexes.iter().map(|&index| words[index].text).collect::<Vec<_>>().join(" ")
}

// ---- Is it a mishearing? -----------------------------------------------------------------------

/// Whether `written` is `heard` spelt right, rather than another word: close in letters or in
/// sound, a word at all, and not the same word with another ending. Also how far apart they are,
/// in letters, to choose between ways of reading one run of changes.
fn judge(heard: &str, written: &str, at_sentence_start: bool) -> Option<(Correction, u32)> {
    let (heard, written) = without_shared_ending(heard, written);
    let letters = written.chars().filter(|ch| ch.is_alphabetic()).count();
    if letters < 3 || written.chars().count() > MAX_TERM_CHARS || heard.chars().count() > MAX_TERM_CHARS {
        return None;
    }
    // Numbers are said one way and written many: `3` and `uch` are both right.
    if written.chars().chain(heard.chars()).any(|ch| ch.is_numeric()) {
        return None;
    }
    let name_like = own_capitals(written) || (starts_upper(written) && !at_sentence_start);
    let (heard_key, written_key) = (compact(&key(heard)), compact(&key(written)));
    let fix = |confidence| Correction { heard: heard.to_string(), written: written.to_string(), confidence };

    if heard_key == written_key {
        // The same letters. Joined or split differently, it is a name heard in pieces.
        if word_count(heard) != word_count(written) || heard.contains('-') != written.contains('-') {
            return Some((fix(if name_like { Confidence::High } else { Confidence::Medium }), 0));
        }
        // Capitals of its own, like iPhone or SMS, are worth learning; a sentence's capital is not.
        if own_capitals(written) && !own_capitals(heard) {
            return Some((fix(Confidence::Medium), 0));
        }
        if starts_upper(written) && !at_sentence_start && !starts_upper(heard) {
            return Some((fix(Confidence::Medium), 0));
        }
        // Only the script, the alphabet or the apostrophe changed: the dictionary does that already.
        return None;
    }
    if same_stem(&heard_key, &written_key) {
        return None;
    }

    let (a, b): (Vec<char>, Vec<char>) = (heard_key.chars().collect(), written_key.chars().collect());
    let distance = levenshtein(&a, &b);
    let longest = a.len().max(b.len());
    let (heard_sound, written_sound) = (sound(&heard_key), sound(&written_key));
    let sound_distance = levenshtein(&heard_sound, &written_sound);
    let sound_longest = heard_sound.len().max(written_sound.len());
    let sounds_same = sound_distance == 0 && longest >= 4;

    // At most two letters in five differ (peymi and Payme yes, qolaman and kasalman no), or it
    // sounds the same, or nearly the same with at most half the letters changed.
    let nearly_sounds_same = sound_distance <= 1 && sound_distance * 4 <= sound_longest && distance * 2 <= longest;
    if !(distance * 5 <= longest * 2 || sounds_same || nearly_sounds_same) {
        return None;
    }
    // Short words change meaning with one letter: `bor` and `bir` are both words. Only a name is
    // worth learning there.
    if longest <= 4 && (!name_like || (distance > 1 && !sounds_same)) {
        return None;
    }
    let confident = name_like && longest >= 4 && (sounds_same || distance * 4 <= longest);
    Some((fix(if confident { Confidence::High } else { Confidence::Medium }), distance as u32))
}

/// `klarionga` fixed to `Clariongа` teaches `Clarion`: the case ending is not part of the name.
fn without_shared_ending<'a>(heard: &'a str, written: &'a str) -> (&'a str, &'a str) {
    let (heard_lower, written_lower) = (heard.to_lowercase(), written.to_lowercase());
    if heard_lower.len() != heard.len() || written_lower.len() != written.len() {
        return (heard, written);
    }
    for ending in ENDINGS {
        if !heard_lower.ends_with(ending) || !written_lower.ends_with(ending) {
            continue;
        }
        let cut = |word: &'a str| {
            let stem = &word[..word.len() - ending.len()];
            stem.trim_end_matches(|ch| is_apostrophe_like(ch) || ch == '-')
        };
        let (heard_stem, written_stem) = (cut(heard), cut(written));
        if heard_stem.chars().count() >= 3 && written_stem.chars().count() >= 3 {
            return (heard_stem, written_stem);
        }
        break;
    }
    (heard, written)
}

/// Endings that make another form of the same word. Changing one is grammar, not a mishearing.
const FORMS: &[&str] = &[
    "larning", "lardan", "larni", "larga", "larda", "lari", "dingiz", "ingiz", "imiz", "gacha", "moqda", "yapti", "ning", "dagi", "dan",
    "dek", "lar", "gan", "kan", "qan", "man", "miz", "san", "siz", "dim", "ding", "dik", "moq", "ish", "di", "ga", "ka", "qa", "da", "ni",
    "mi", "im", "ing", "si", "sa", "ib", "b", "i",
];

fn same_stem(a: &str, b: &str) -> bool {
    let (a_stems, b_stems) = (stems(a), stems(b));
    a_stems.iter().any(|stem| b_stems.contains(stem))
}

/// The word and what is left of it with one or two endings taken off.
fn stems(word: &str) -> Vec<String> {
    let mut out = vec![word.to_string()];
    let mut layer = vec![word.to_string()];
    for _ in 0..2 {
        let mut next = Vec::new();
        for stem in &layer {
            for form in FORMS {
                if let Some(shorter) = stem.strip_suffix(form)
                    && shorter.chars().count() >= 2
                {
                    next.push(shorter.to_string());
                }
            }
        }
        out.extend(next.iter().cloned());
        layer = next;
    }
    out
}

/// Without the spaces and hyphens: `Abdu rahmon` and `Abdurahmon` have the same letters.
fn compact(key: &str) -> String {
    key.chars().filter(|ch| !ch.is_whitespace() && *ch != '-').collect()
}

fn word_count(text: &str) -> usize {
    text.split(|ch: char| ch.is_whitespace() || ch == '-').filter(|part| !part.is_empty()).count()
}

fn starts_upper(text: &str) -> bool {
    text.chars().next().is_some_and(char::is_uppercase)
}

/// Capitals a word has whatever the sentence: `iPhone`, `YouTube`, `SMS`.
fn own_capitals(text: &str) -> bool {
    text.split(|ch: char| ch.is_whitespace() || ch == '-').any(|word| {
        let letters: Vec<char> = word.chars().filter(|ch| ch.is_alphabetic()).collect();
        let all_upper = letters.len() >= 2 && letters.iter().all(|ch| ch.is_uppercase());
        all_upper || letters.iter().skip(1).any(|ch| ch.is_uppercase())
    })
}

fn is_vowel(ch: char) -> bool {
    matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u')
}

/// A rough sound of a word, from its comparison key: the consonants as they sound in Uzbek and
/// English (`c` and `q` as `k`, `x` as `h`, `ph` as `f`), any run of vowels as one vowel, doubled
/// letters once. `peymi` and `Payme`, `yozmo` and `Yozma`, `Brokkoli` and `Brokoli` sound alike.
fn sound(key: &str) -> Vec<char> {
    let letters: Vec<char> = key.chars().filter(|ch| ch.is_alphabetic()).collect();
    let mut out: Vec<char> = Vec::with_capacity(letters.len());
    let mut index = 0;
    while index < letters.len() {
        let (ch, next) = (letters[index], letters.get(index + 1).copied());
        let previous_vowel = index > 0 && (is_vowel(letters[index - 1]));
        let (code, step) = match (ch, next) {
            ('s', Some('h')) => ('S', 2),
            ('c', Some('h')) => ('C', 2),
            ('z', Some('h')) | ('d', Some('j')) => ('j', 2),
            ('k', Some('h')) => ('h', 2),
            ('g', Some('h')) => ('g', 2),
            ('p', Some('h')) => ('f', 2),
            ('t', Some('h')) => ('t', 2),
            ('c', Some('k')) => ('k', 2),
            ('c', Some('e' | 'i' | 'y')) => ('s', 1),
            ('c' | 'q', _) => ('k', 1),
            ('x', _) => ('h', 1),
            ('w', _) => ('v', 1),
            (vowel, _) if is_vowel(vowel) => ('V', 1),
            // `ey`, `ay`: the y belongs to the vowel unless another vowel follows.
            ('y', next) if previous_vowel && !next.is_some_and(is_vowel) => ('V', 1),
            (other, _) => (other, 1),
        };
        if out.last() != Some(&code) {
            out.push(code);
        }
        index += step;
    }
    out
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

/// Cheap first look for lining words up: half the letters or the sound in common.
fn looks_alike(a: &str, b: &str) -> bool {
    let (a, b) = (compact(a), compact(b));
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    levenshtein(&x, &y) * 2 <= x.len().max(y.len()) || sound(&a) == sound(&b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(heard: &str, written: &str) -> (String, String) {
        (heard.to_string(), written.to_string())
    }

    fn found(heard: &str, written: &str) -> Vec<(String, String, Confidence)> {
        corrections_between(heard, written).into_iter().map(|fix| (fix.heard, fix.written, fix.confidence)).collect()
    }

    fn one(heard: &str, written: &str) -> Option<(String, String, Confidence)> {
        let all = found(heard, written);
        assert!(all.len() <= 1, "{all:?}");
        all.into_iter().next()
    }

    #[test]
    fn a_misheard_name_fixed_in_place_is_learned() {
        let inserted = "Ertaga klarion bilan uchrashamiz.";
        let before = format!("Salom!\n{inserted} ");
        let after = "Salom!\nErtaga Clarion bilan uchrashamiz. ";
        assert_eq!(corrections(inserted, &before, after), vec![pair("klarion", "Clarion")]);
        let fixes = find_corrections(inserted, &before, after);
        assert_eq!(fixes[0].confidence, Confidence::High, "a name mid-sentence that sounds the same");
    }

    #[test]
    fn capitals_alone_are_not_a_fix() {
        let inserted = "toshkentga boraman";
        assert!(corrections(inserted, inserted, "Toshkentga boraman").is_empty());
        assert!(found("bugun keldim. salom", "bugun keldim. Salom").is_empty(), "a sentence's own capital");
    }

    #[test]
    fn a_brands_own_capitals_are_learned_but_only_when_seen_again() {
        assert_eq!(one("yangi iphone oldim", "yangi iPhone oldim"), Some(("iphone".into(), "iPhone".into(), Confidence::Medium)));
        assert_eq!(one("sms keldi", "SMS keldi"), Some(("sms".into(), "SMS".into(), Confidence::Medium)));
        assert_eq!(one("men telegramda yozdim", "men Telegramda yozdim"), Some(("telegram".into(), "Telegram".into(), Confidence::Medium)));
    }

    #[test]
    fn a_different_word_chosen_is_not_learned() {
        assert!(found("bugun kelaman", "ertaga kelaman").is_empty());
        assert!(found("men uyga boraman", "men ishga boraman").is_empty());
        assert!(found("bu bor gap", "bu bir gap").is_empty(), "short words change meaning with a letter");
    }

    #[test]
    fn another_ending_is_grammar_not_a_mishearing() {
        assert!(found("biz ertaga kelaman", "biz ertaga kelamiz").is_empty());
        assert!(found("men Toshkent boraman", "men Toshkentga boraman").is_empty());
        assert!(found("kitob oldim", "kitoblar oldim").is_empty());
        assert!(found("u kecha keldi", "u kecha kelgan").is_empty());
    }

    #[test]
    fn a_rewritten_sentence_teaches_nothing() {
        let inserted = "men bugun ishga kech qolaman";
        assert!(corrections(inserted, inserted, "Men bugun ishga kelolmayman, kasalman").is_empty());
        assert!(corrections(inserted, inserted, "sen kecha uyga erta qolding").is_empty(), "too many words changed");
        assert!(found(inserted, "Iltimos, ertaga qayta yozing").is_empty(), "retyped completely");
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
        assert_eq!(corrections(inserted, inserted, "Payme orqali toʻlab qoʻydim"), vec![pair("peymi", "Payme")]);
        // At the start of a sentence its capital proves nothing, so it waits to be seen again.
        assert_eq!(find_corrections(inserted, inserted, "Payme orqali toʻlab qoʻydim")[0].confidence, Confidence::Medium);
        assert_eq!(one("men peymi orqali toʻladim", "men Payme orqali toʻladim").unwrap().2, Confidence::High);
    }

    #[test]
    fn numbers_and_one_letter_words_are_not_learned() {
        assert!(corrections("soat 3 da", "soat 3 da", "soat 4 da").is_empty());
        assert!(corrections("a yaxshi", "a yaxshi", "e yaxshi").is_empty());
        assert!(found("uch kishi keldi", "3 kishi keldi").is_empty());
    }

    #[test]
    fn punctuation_around_the_word_does_not_matter() {
        let inserted = "Salom, yozmo!";
        assert_eq!(corrections(inserted, inserted, "Salom, Yozma!"), vec![pair("yozmo", "Yozma")]);
        assert_eq!(one("dedi: «klarion» zoʻr", "dedi: «Clarion» zoʻr").unwrap().1, "Clarion");
    }

    // ---- Uzbek spelling --------------------------------------------------------------------

    #[test]
    fn only_the_apostrophe_or_alphabet_changing_is_not_a_fix() {
        assert!(found("oʻzbek tili", "o'zbek tili").is_empty());
        assert!(found("oʻzbek tili", "özbek tili").is_empty(), "the 2026 alphabet");
        assert!(found("shahar markazi", "şahar markazi").is_empty());
        assert!(found("Ali keldi", "Али келди").is_empty(), "another script");
    }

    #[test]
    fn a_word_in_the_new_alphabet_is_learned_as_written() {
        assert_eq!(one("men Shoxruh bilan", "men Şohruh bilan"), Some(("Shoxruh".into(), "Şohruh".into(), Confidence::High)));
        // A name given its capital mid-sentence, in the new alphabet: learned once seen again.
        assert_eq!(
            one("ertaga gʻulomjon keladi", "ertaga Ğulomjon keladi"),
            Some(("gʻulomjon".into(), "Ğulomjon".into(), Confidence::Medium))
        );
        assert!(found("Gʻulomjon keladi", "Ğulomjon keladi").is_empty(), "only the alphabet");
    }

    #[test]
    fn an_apostrophe_at_the_end_of_a_word_is_part_of_it() {
        assert_eq!(trim_word("bogʻ,"), "bogʻ");
        assert_eq!(trim_word("‘Clarion’"), "Clarion");
        assert_eq!(trim_word("Payme'"), "Payme");
    }

    #[test]
    fn a_curly_apostrophe_from_the_field_still_finds_the_dictation() {
        let inserted = "Toʻlovni peymi orqali qildim";
        let field = "Toʼlovni peymi orqali qildim";
        assert!(holds_dictation(field, inserted));
        assert_eq!(corrections(inserted, field, "Toʼlovni Payme orqali qildim"), vec![pair("peymi", "Payme")]);
    }

    #[test]
    fn a_shared_case_ending_is_not_part_of_the_word() {
        assert_eq!(one("men klarionga yozdim", "men Clarionga yozdim").unwrap().1, "Clarion");
        assert_eq!(one("biz peymidan toʻladik", "biz Payme'dan toʻladik"), Some(("peymi".into(), "Payme".into(), Confidence::High)));
    }

    // ---- Names of more than one word -------------------------------------------------------

    #[test]
    fn a_name_heard_in_pieces_is_learned_whole() {
        assert_eq!(
            one("bugun abdu rahmon keldi", "bugun Abdurahmon keldi"),
            Some(("abdu rahmon".into(), "Abdurahmon".into(), Confidence::High))
        );
        assert_eq!(one("biz yangi yoʻlga bordik", "biz Yangiyoʻlga bordik").unwrap().1, "Yangiyoʻl");
    }

    #[test]
    fn a_two_word_name_fixed_word_by_word_teaches_both() {
        let fixes = found("bugun shavqat mirziyoev gapirdi", "bugun Shavkat Mirziyoyev gapirdi");
        let written: Vec<&str> = fixes.iter().map(|fix| fix.1.as_str()).collect();
        assert_eq!(written, ["Shavkat", "Mirziyoyev"]);
    }

    #[test]
    fn a_word_typed_next_to_a_fix_does_not_hide_it() {
        assert_eq!(one("ertaga klarion bilan uchrashamiz", "ertaga Clarion kompaniyasi bilan uchrashamiz").unwrap().1, "Clarion");
        assert_eq!(one("men peymi orqali tez toʻladim", "men Payme orqali toʻladim").unwrap().1, "Payme");
    }

    // ---- Deleting and adding ---------------------------------------------------------------

    #[test]
    fn deleting_or_adding_words_teaches_nothing() {
        assert!(found("bugun men ishga bormayman chunki kasalman", "bugun men ishga bormayman").is_empty());
        assert!(found("salom qalaysan", "salom qalaysan, ertaga koʻrishamizmi?").is_empty());
        assert!(found("bir ikki uch toʻrt besh olti", "bir").is_empty());
    }

    #[test]
    fn a_fix_with_text_typed_after_the_dictation_is_still_learned() {
        let inserted = "peymi orqali toʻladim";
        let after = "peymi orqali toʻladim".replace("peymi", "Payme") + " va chekni yubordim";
        assert_eq!(corrections(inserted, inserted, &after), vec![pair("peymi", "Payme")]);
    }

    // ---- How sure -------------------------------------------------------------------------

    #[test]
    fn a_plain_word_needs_to_be_seen_twice() {
        let fix = one("bozordan brokkoli oldim", "bozordan brokoli oldim").unwrap();
        assert_eq!(fix, ("brokkoli".into(), "brokoli".into(), Confidence::Medium));
        assert!(!learns_now(Confidence::Medium, 1));
        assert!(learns_now(Confidence::Medium, 2));
        assert!(learns_now(Confidence::High, 1));
    }

    #[test]
    fn the_same_fix_twice_in_one_dictation_is_sure() {
        let fixes = found("brokkoli va yana brokkoli oldim", "brokoli va yana brokoli oldim");
        assert_eq!(fixes, vec![("brokkoli".into(), "brokoli".into(), Confidence::High)]);
    }

    #[test]
    fn a_word_left_alone_elsewhere_is_not_sure() {
        let fixes = found("men Klarion haqida, klarion bilan gaplashdim", "men Klarion haqida, Clarion bilan gaplashdim");
        assert_eq!(fixes, vec![("klarion".into(), "Clarion".into(), Confidence::Medium)]);
    }

    #[test]
    fn a_single_word_dictation_can_be_fixed() {
        assert_eq!(one("peymi", "Payme").map(|fix| fix.1), Some("Payme".into()));
        assert!(found("bugun", "ertaga").is_empty());
    }

    #[test]
    fn at_most_three_fixes_come_from_one_dictation() {
        let heard = "alfa beta gamma delta epsilon zeta eta teta yota kappa lyambda";
        let written = "Alpha Betta Gama delta epsilon zeta eta teta yota kappa lyambda";
        assert!(found(heard, written).len() <= MAX_FIXES);
    }

    #[test]
    fn sounds_alike() {
        assert_eq!(sound("peymi"), sound("payme"));
        assert_eq!(sound("yozmo"), sound("yozma"));
        assert_eq!(sound("brokkoli"), sound("brokoli"));
        assert_eq!(sound("klarion"), sound("clarion"));
        assert_ne!(sound("qolaman"), sound("kasalman"));
    }

    // ---- Several lines -------------------------------------------------------------------

    const LETTER: &str = "Assalomu alaykum, Anvar aka,\n\nPeymi orqali toʻlab qoʻydim.\n\nHurmat bilan,\nSamir";

    #[test]
    fn a_fix_inside_a_letter_is_learned_whatever_the_field_does_with_line_breaks() {
        for line_break in ["\n", "\r\n", "\r", "\u{2029}"] {
            let field = LETTER.replace('\n', line_break);
            let fixed = field.replace("Peymi", "Payme");
            assert!(holds_dictation(&field, LETTER), "{line_break:?}");
            assert_eq!(corrections(LETTER, &field, &fixed), vec![pair("Peymi", "Payme")], "{line_break:?}");
        }
    }

    #[test]
    fn a_list_fix_is_learned_and_its_marks_are_not_words() {
        let list = "Bozordan olish kerak:\n- Sabzi\n- Kartoshka\n- Brokkoli";
        let fixed = "Bozordan olish kerak:\r\n- Sabzi\r\n- Kartoshka\r\n- Brokoli";
        assert_eq!(corrections(list, list, fixed), vec![pair("Brokkoli", "Brokoli")]);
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
        assert_eq!(corrections(before, before, &last), vec![pair("Peyme", "Payme")]);
    }

    #[test]
    fn a_fix_then_send_works_for_several_lines_too() {
        let fixed = LETTER.replace("Peymi", "Payme").replace('\n', "\r\n");
        let last = run(LETTER, LETTER, vec![Some(&LETTER.replace('\n', "\r\n")), Some(&fixed), Some("")]).unwrap();
        assert_eq!(corrections(LETTER, LETTER, &last), vec![pair("Peymi", "Payme")]);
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
    fn deleting_the_whole_dictation_teaches_nothing() {
        let before = "Eski gap. peymi orqali toʻladim";
        let last = run(before, "peymi orqali toʻladim", vec![Some("Eski gap. "), Some("")]).unwrap();
        assert!(corrections("peymi orqali toʻladim", before, &last).is_empty());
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
