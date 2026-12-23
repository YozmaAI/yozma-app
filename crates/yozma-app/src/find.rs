//! Looking for words in Kotib's meetings: titles, notes, summaries, what was said and what was asked.
//!
//! Anarlog keeps a search index on the disk. Here the meetings are sealed, and an index of their
//! words would lie beside them in the open, so each is opened in memory and read instead.

use yozma_cloud::{MeetingAnswer, MeetingSummary};
use yozma_store::{Meeting, Store, StoreError};
use yozma_text::{ExcerptPart, SearchQuery};

/// The part of a meeting the found words are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoundIn {
    Notes,
    Summary,
    Text,
    Answers,
}

impl FoundIn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Notes => "notes",
            Self::Summary => "summary",
            Self::Text => "text",
            Self::Answers => "ask",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingFound {
    pub id: i64,
    pub title: Vec<ExcerptPart>,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    /// `None` when only the title has the words.
    pub found_in: Option<FoundIn>,
    /// The words with what is around them, or the first thing said.
    pub excerpt: Vec<ExcerptPart>,
    /// When it was said, for what was said.
    pub start_ms: Option<u64>,
}

struct Passage {
    place: FoundIn,
    text: String,
    start_ms: Option<u64>,
}

/// Everything there is to look through, in the order it is preferred: the person's own notes, the
/// summary, what was said (as OpenWhispr does), and the answers.
fn passages(meeting: &Meeting) -> Vec<Passage> {
    let mut all = Vec::with_capacity(meeting.turns.len() + 32);
    let mut add = |place, text: &str, start_ms| all.push(Passage { place, text: text.into(), start_ms });
    for line in meeting.notes.lines() {
        add(FoundIn::Notes, line, None);
    }
    if let Some(summary) = meeting.summary.as_deref().and_then(|json| serde_json::from_str::<MeetingSummary>(json).ok()) {
        add(FoundIn::Summary, &summary.tldr, None);
        for point in summary.decisions.iter().chain(&summary.open_questions) {
            add(FoundIn::Summary, &point.text, None);
        }
        for step in &summary.next_steps {
            let whole = [Some(&step.action), step.owner.as_ref(), step.due.as_ref()].into_iter().flatten().cloned().collect::<Vec<_>>();
            add(FoundIn::Summary, &whole.join(", "), None);
        }
        for topic in &summary.topics {
            add(FoundIn::Summary, &topic.title, None);
            topic.points.iter().for_each(|point| add(FoundIn::Summary, &point.text, None));
        }
    }
    for turn in &meeting.turns {
        add(FoundIn::Text, &turn.text, Some(turn.start_ms));
    }
    for answer in meeting.answers.iter().filter_map(|json| serde_json::from_str::<MeetingAnswer>(json).ok()) {
        add(FoundIn::Answers, &answer.question, None);
        add(FoundIn::Answers, &answer.answer, None);
    }
    all
}

/// The meeting, if all the words are somewhere in it, and whether its title has them all.
fn look(meeting: &Meeting, query: &SearchQuery) -> Option<(bool, MeetingFound)> {
    let in_title = query.words_in(&meeting.title);
    let mut everywhere = in_title;
    let mut best: Option<(u32, Passage)> = None;
    for passage in passages(meeting) {
        let bits = query.words_in(&passage.text);
        everywhere |= bits;
        // Where most of the words are together; the first such place.
        if bits != 0 && best.as_ref().is_none_or(|(most, _)| bits.count_ones() > *most) {
            best = Some((bits.count_ones(), passage));
        }
    }
    if !query.is_all(everywhere) {
        return None;
    }
    let excerpt = match &best {
        Some((_, passage)) => query.excerpt(&passage.text),
        None => query.excerpt(&meeting.turns.iter().take(3).map(|turn| turn.text.as_str()).collect::<Vec<_>>().join(" ")),
    };
    let found = MeetingFound {
        id: meeting.id,
        title: query.mark(&meeting.title),
        started_at_ms: meeting.started_at_ms,
        ended_at_ms: meeting.ended_at_ms,
        found_in: best.as_ref().map(|(_, passage)| passage.place),
        excerpt,
        start_ms: best.and_then(|(_, passage)| passage.start_ms),
    };
    Some((query.is_all(in_title), found))
}

/// The meetings with all the typed words in them, however they are spelled: those named so first,
/// as Anarlog does, then the newest.
pub fn find(store: &Store, typed: &str, limit: u32) -> Result<Vec<MeetingFound>, StoreError> {
    let Some(query) = SearchQuery::new(typed) else { return Ok(Vec::new()) };
    let mut found = Vec::new();
    for id in store.meeting_ids(limit)? {
        // One at a time, so that a sentence being written down never waits for the whole search.
        if let Some(meeting) = store.meeting(id)? {
            found.extend(look(&meeting, &query));
        }
    }
    found.sort_by_key(|(named, _)| !named);
    Ok(found.into_iter().map(|(_, meeting)| meeting).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_store::{MeetingSide, MeetingTurn, TextKey};

    struct Kept(Store, std::path::PathBuf);

    impl Kept {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("yozma-find-{name}-{}.db", std::process::id()));
            let _ = std::fs::remove_file(&path);
            Self(Store::open(&path, Some(TextKey::from_bytes([7; 32]))).unwrap(), path)
        }

        fn meeting(&self, title: &str, notes: &str, turns: &[&str]) -> i64 {
            let id = self.0.start_meeting().unwrap().unwrap();
            self.0.set_meeting_title(id, title).unwrap();
            self.0.set_meeting_notes(id, notes).unwrap();
            for (index, text) in turns.iter().enumerate() {
                let turn = MeetingTurn { side: MeetingSide::Them, start_ms: index as u64 * 5_000, text: (*text).into(), person: None };
                self.0.add_meeting_turn(id, &turn).unwrap();
            }
            id
        }

        fn ids(&self, typed: &str) -> Vec<i64> {
            find(&self.0, typed, 500).unwrap().iter().map(|found| found.id).collect()
        }
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.1.display()));
            }
        }
    }

    #[test]
    fn a_meeting_is_found_by_what_was_said_with_the_moment_of_it() {
        let kept = Kept::new("said");
        let id = kept.meeting("Reja", "", &["Salom.", "Shartnomani juma kuni imzolaymiz."]);
        kept.meeting("Boshqa", "", &["Salom."]);
        let found = find(&kept.0, "жума шартнома", 500).unwrap();
        assert_eq!(
            found.iter().map(|one| (one.id, one.found_in, one.start_ms)).collect::<Vec<_>>(),
            [(id, Some(FoundIn::Text), Some(5_000))]
        );
        assert_eq!(
            found[0].excerpt.iter().filter(|part| part.found).map(|part| part.text.as_str()).collect::<Vec<_>>(),
            ["Shartnomani", "juma"]
        );
    }

    #[test]
    fn words_may_be_far_apart_and_all_must_be_there() {
        let kept = Kept::new("apart");
        let id = kept.meeting("Byudjet", "reklama haqida", &["Narx baland."]);
        assert_eq!(kept.ids("byudjet reklama narx"), [id]);
        assert!(kept.ids("byudjet reklama chegirma").is_empty());
        assert!(kept.ids(" ?").is_empty());
    }

    #[test]
    fn a_name_comes_before_a_mention_and_then_the_newest() {
        let kept = Kept::new("order");
        let named = kept.meeting("Dizayn yigʻilishi", "", &["Salom."]);
        let older = kept.meeting("", "", &["Dizayn tayyor."]);
        let newer = kept.meeting("", "", &["Dizaynni koʻrdim."]);
        assert_eq!(kept.ids("dizayn"), [named, newer, older]);
        let first = &find(&kept.0, "dizayn", 500).unwrap()[0];
        assert_eq!((first.found_in, first.excerpt[0].text.as_str()), (None, "Salom."));
    }

    #[test]
    fn notes_come_before_the_summary_and_both_before_what_was_said() {
        let kept = Kept::new("places");
        let id = kept.meeting("", "", &["Narx besh ming."]);
        let place = || find(&kept.0, "narx", 500).unwrap()[0].found_in;
        assert_eq!(place(), Some(FoundIn::Text));
        let summary = r#"{"title":"","tldr":"Narx kelishildi.","topics":[],"decisions":[],"nextSteps":[],"openQuestions":[]}"#;
        kept.0.save_meeting_summary(id, summary, &[]).unwrap();
        assert_eq!(place(), Some(FoundIn::Summary));
        kept.0.set_meeting_notes(id, "Salom\nnarxni soʻrash").unwrap();
        assert_eq!(place(), Some(FoundIn::Notes));
        kept.0.add_meeting_answer(id, r#"{"question":"Kim yozadi?","answer":"Aziz yozadi.","moments":[]}"#).unwrap();
        assert_eq!(find(&kept.0, "aziz", 500).unwrap()[0].found_in, Some(FoundIn::Answers));
    }
}
