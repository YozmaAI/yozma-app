//! A question about all the meetings. They are sealed on this computer, so it alone looks through them: a
//! model says which words would stand where the answer is, the places with those words are found here, and
//! only those, with the summaries of a few meetings, go to be answered from.

use crate::CloudLink;
use crate::talks::{EARLIER, MAX_PEOPLE, MAX_QUESTION_CHARS, refused, sent, sent_name, sent_within, shown, unkept};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use yozma_cloud::{FoundLine, FoundMeeting, LookFor, MeetingSummary, QuestionAcross, SummaryTurn};
use yozma_core::Locale;
use yozma_core::ports::SessionStore;
use yozma_store::{Meeting, Store, StoreError, day_at};
use yozma_text::{SearchQuery, answer_to_cyrillic};

/// As many meetings as are looked through, the newest.
const LOOK_THROUGH: u32 = 1_000;
/// The backend takes 90 000 letters and 40 meetings for one question.
const ROOM: usize = 88_000;
const MOST_MEETINGS: usize = 36;
/// Of the room, what is kept for summaries: the last meetings are asked about without a word to find them by.
const ROOM_FOR_SUMMARIES: usize = 24_000;
/// The newest meetings go with their summary even when no word was found in them.
const NEWEST: usize = 8;
/// What is taken around a place that was found, in turns before and after.
const BEFORE: usize = 3;
const AFTER: usize = 5;
/// Words this near each other are found together.
const TOGETHER: usize = 2;
/// A place that tells this much less than the best one is there by chance: with thousands of such lines around it,
/// the model mistakes the one that answers for another.
const WORTH: f32 = 0.45;
/// So many of the best go all the same: a word that is said often may still be the one that was meant.
const ALWAYS: usize = 40;
/// And no more than this, when all of them tell as little.
const MOST_PLACES: usize = 100;
/// One long meeting must not push out the others.
const MOST_OF_ONE: usize = ROOM / 2;
/// As many turns of one meeting as the backend takes.
const MOST_TURNS: usize = 600;
/// As many meetings as are read whole for being about what was asked.
const MOST_WHOLE: usize = 5;
/// Of a meeting without a summary, when nothing in it was looked for: how it began and how it ended.
const FROM_START: usize = 1_500;
const FROM_END: usize = 2_500;
const MOST_NOTES: usize = 1_500;
const MOST_TITLE: usize = 200;
const MOST_LINE: usize = 2_000;
const MOST_ANSWER: usize = 8_000;
/// A question asked this long after another is not about its answer any more.
const TOGETHER_MS: u64 = 30 * 60 * 1_000;

/// A question about all the meetings and its answer, as they are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recalled {
    pub question: String,
    pub answer: String,
    pub sources: Vec<RecalledFrom>,
}

/// Where an answer comes from: the meeting's uid, and the moment, if it rests on something said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecalledFrom {
    pub uid: String,
    pub start_ms: Option<u64>,
}

/// Those asked shortly before, one after another, that this one may refer to. The oldest first.
fn earlier(store: &Store, now_ms: u64) -> Result<Vec<(String, String)>, StoreError> {
    let mut earlier = Vec::new();
    let mut after = now_ms;
    for one in store.recalls()?.into_iter().rev().take(EARLIER) {
        if after.saturating_sub(one.created_at_ms) > TOGETHER_MS {
            break;
        }
        after = one.created_at_ms;
        if let Ok(said) = serde_json::from_str::<Recalled>(&one.said) {
            earlier.push((sent_within(&said.question, MAX_QUESTION_CHARS), sent_within(&said.answer, MOST_ANSWER)));
        }
    }
    earlier.reverse();
    Ok(earlier)
}

/// The question's own words, their beginnings, for when no model says what to look for.
fn own_words(question: &str) -> LookFor {
    let words = words_of(question).filter(|word| word.chars().count() >= 4);
    LookFor { words: words.map(beginning).collect(), ..LookFor::default() }
}

/// Names in the question, their beginnings. The model is told to put them first and does not always.
fn names_in(question: &str) -> Vec<String> {
    let mut begins = true;
    let mut names = Vec::new();
    for word in question.split_whitespace() {
        let bare = words_of(word).next().unwrap_or_default();
        if !begins && bare.chars().count() >= 3 && bare.starts_with(char::is_uppercase) {
            names.push(beginning(bare));
        }
        begins = word.ends_with(['.', '?', '!', ':']);
    }
    names
}

fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !(letter.is_alphanumeric() || "'’‘ʻʼ".contains(letter))).filter(|word| !word.is_empty())
}

/// Without what may be an ending: `Рустамом` was written down as `Rustam`.
fn beginning(word: &str) -> String {
    let count = word.chars().count();
    word.chars().take((count * 2 / 3).max(4)).collect()
}

/// Asks about all the meetings and keeps the answer.
pub async fn ask(store: &Store, link: &CloudLink, question: &str, locale: Locale, utc_offset_minutes: i32) -> Result<(), &'static str> {
    let (asked, wanted) = look_for(store, link, question, locale, utc_offset_minutes).await?;
    let looked = {
        // Hundreds of meetings are opened for it: not where the app's other work waits its turn.
        let (store, wanted) = (store.clone(), wanted.clone());
        tokio::task::spawn_blocking(move || gather(&store, &wanted, utc_offset_minutes)).await
    };
    let found = looked.map_err(|_| "failed")?.map_err(unkept)?;
    let turns: usize = found.iter().map(|one| one.words.turns.len()).sum();
    log::info!("recall: {} words, {} meetings and {turns} turns of them", wanted.words.len(), found.len());
    answer(store, link, question, locale, asked, found).await
}

/// What to look for, for this question.
pub async fn look_for(
    store: &Store,
    link: &CloudLink,
    question: &str,
    locale: Locale,
    utc_offset_minutes: i32,
) -> Result<(QuestionAcross, LookFor), &'static str> {
    let now = yozma_store::now_ms();
    let asked = QuestionAcross {
        id: uuid::Uuid::new_v4().to_string(),
        question: sent_within(question, MAX_QUESTION_CHARS),
        // In Cyrillic the model gets letters of Uzbek numbers wrong, `сакксон` for `саккиз`: it answers in
        // Latin, and the app has rules for the rest.
        locale: if locale == Locale::UzCyrillic { Locale::UzLatin } else { locale },
        today: day_at(now, utc_offset_minutes),
        earlier: earlier(store, now).map_err(unkept)?,
    };
    let mut wanted = match link.look_for(asked.clone()).await.map_err(refused) {
        Err("failed") => own_words(question),
        wanted => wanted?,
    };
    wanted.words.splice(0..0, names_in(question));
    Ok((asked, wanted))
}

/// Answers from what was found, and keeps it.
pub async fn answer(
    store: &Store,
    link: &CloudLink,
    question: &str,
    locale: Locale,
    asked: QuestionAcross,
    found: Vec<Found>,
) -> Result<(), &'static str> {
    if found.is_empty() {
        return Err("none");
    }
    let (uids, meetings): (Vec<String>, Vec<FoundMeeting>) = found.into_iter().map(|one| (one.uid, one.words)).unzip();
    let answer = link.answer_across(asked, meetings).await.map_err(refused)?;
    let from =
        answer.sources.iter().filter_map(|source| Some(RecalledFrom { uid: uids.get(source.meeting)?.clone(), start_ms: source.start_ms }));
    let kept = Recalled {
        question: question.trim().chars().take(MAX_QUESTION_CHARS).collect(),
        answer: match locale {
            Locale::UzCyrillic => answer_to_cyrillic(&answer.answer),
            _ => shown(&answer.answer, locale, store.settings().apostrophe),
        },
        sources: from.collect(),
    };
    let json = serde_json::to_string(&kept).expect("an answer is plain data");
    let rests_on: Vec<&str> = kept.sources.iter().map(|source| source.uid.as_str()).collect();
    store.add_recall(&json, &rests_on).map_err(unkept)
}

/// A meeting that goes with the question, and what of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub uid: String,
    pub words: FoundMeeting,
}

/// Where the words stand in a meeting, a bit for each, without its text.
struct Looked {
    id: i64,
    /// In each turn.
    turns: Vec<u32>,
    /// In who and what it was with.
    with: u32,
    /// In that, the notes and the summary.
    about: u32,
}

/// How much each word tells: one that stands everywhere tells nothing. The first are the most telling.
struct Weights(Vec<f32>);

impl Weights {
    fn of(words: usize, looked: &[Looked]) -> Self {
        let turns = looked.iter().map(|meeting| meeting.turns.len()).sum::<usize>() as f32;
        let weight = |bit: usize| {
            let with = looked.iter().flat_map(|meeting| &meeting.turns).filter(|bits| *bits & (1 << bit) != 0).count() as f32;
            (1.0 + turns / (1.0 + with)).ln().powf(1.5) * (1.0 - 0.4 * bit as f32 / words as f32)
        };
        Self((0..words).map(weight).collect())
    }

    fn sum(&self, bits: u32) -> f32 {
        self.0.iter().enumerate().filter(|(bit, _)| bits & (1 << bit) != 0).map(|(_, weight)| weight).sum()
    }
}

/// A turn worth taking, with what stands around it.
struct Place {
    /// In the list of the meetings looked through.
    meeting: usize,
    turn: usize,
    score: f32,
}

fn places(looked: &[Looked], weights: &Weights) -> Vec<Place> {
    let mut places = Vec::new();
    for (index, meeting) in looked.iter().enumerate() {
        let about = weights.sum(meeting.about) * 0.5;
        // A little ahead of an older one that says as much: what was settled last is what holds.
        let newer = 1.0 + 0.15 * (1.0 - index as f32 / looked.len() as f32);
        for (turn, &own) in meeting.turns.iter().enumerate().filter(|(_, bits)| **bits != 0) {
            let near = &meeting.turns[turn.saturating_sub(TOGETHER)..(turn + TOGETHER + 1).min(meeting.turns.len())];
            let together = near.iter().fold(0, |bits, one| bits | one);
            places.push(Place { meeting: index, turn, score: (weights.sum(together) + 0.5 * weights.sum(own) + about) * newer });
        }
    }
    places.sort_by(|a, b| b.score.total_cmp(&a.score));
    let worth = places.first().map_or(0.0, |best| best.score * WORTH);
    let good = places.iter().take_while(|place| place.score >= worth).count();
    places.truncate(good.clamp(ALWAYS, MOST_PLACES));
    places
}

fn summary_of(meeting: &Meeting) -> Option<MeetingSummary> {
    serde_json::from_str(meeting.summary.as_deref()?).ok()
}

/// What a summary says, the outcome first, a line for each thing.
fn summary_lines(summary: &MeetingSummary) -> Vec<FoundLine> {
    let line = |text: &str, start_ms| FoundLine { text: sent_within(text, MOST_LINE), start_ms };
    let mut lines = vec![line(&summary.tldr, None)];
    lines.extend(summary.decisions.iter().map(|point| line(&point.text, Some(point.start_ms))));
    lines.extend(summary.next_steps.iter().map(|step| {
        let whose = [step.owner.as_deref(), step.due.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        line(&if whose.is_empty() { step.action.clone() } else { format!("{} ({whose})", step.action) }, Some(step.start_ms))
    }));
    lines.extend(summary.open_questions.iter().map(|point| line(&point.text, Some(point.start_ms))));
    lines.retain(|line| !line.text.is_empty());
    lines
}

/// As the backend counts them, in the spelling it gets.
fn letters(text: &str) -> usize {
    sent(text).encode_utf16().count()
}

/// What of the meetings goes with the question: the places with the words, whole meetings where the question is
/// about the meeting itself, and the summaries of all those and of the newest. Empty when there is no meeting
/// in those days.
pub fn gather(store: &Store, wanted: &LookFor, utc_offset_minutes: i32) -> Result<Vec<Found>, StoreError> {
    let query = SearchQuery::new(&wanted.words.join(" "));
    let bits = |text: &str| query.as_ref().map_or(0, |query| query.words_in(text));
    let limited = wanted.from.is_some() || wanted.to.is_some();
    let in_days = |day: &str| wanted.from.as_deref().is_none_or(|from| day >= from) && wanted.to.as_deref().is_none_or(|to| day <= to);
    let mut looked = Vec::new();
    for id in store.meeting_ids(LOOK_THROUGH)? {
        // One at a time, so that a sentence being written down never waits for all of them.
        let Some(meeting) = store.meeting(id)?.filter(|meeting| !meeting.turns.is_empty()) else { continue };
        if !in_days(&day_at(meeting.started_at_ms, utc_offset_minutes)) {
            continue;
        }
        let with = with(&meeting).iter().fold(0, |found, text| found | bits(text));
        let summary = summary_of(&meeting).map_or(0, |summary| {
            let topics = summary.topics.iter().flat_map(|topic| topic.points.iter().map(|point| &point.text).chain([&topic.title]));
            topics.fold(0, |found, text| found | bits(text))
                | summary_lines(&summary).iter().fold(0, |found, line| found | bits(&line.text))
        });
        let turns = meeting.turns.iter().map(|turn| bits(&turn.text)).collect();
        looked.push(Looked { id, turns, with, about: with | bits(&meeting.notes) | summary });
    }
    let weights = Weights::of(query.as_ref().map_or(0, SearchQuery::len), &looked);
    let places = places(&looked, &weights);

    // Read whole, as far as they fit: the last ones, when asked about those; then, after the places, the ones
    // with the person or the subject in their name, and all of the days that were asked about.
    let last = 0..(wanted.latest.unwrap_or(0) as usize).min(MOST_WHOLE).min(looked.len());
    let mut named: Vec<usize> = (0..looked.len()).filter(|&index| looked[index].with != 0).collect();
    named.sort_by(|&a, &b| weights.sum(looked[b].with).total_cmp(&weights.sum(looked[a].with)));
    named.truncate(MOST_WHOLE);
    let of_days = 0..if limited { looked.len() } else { 0 };

    let mut order: Vec<usize> = Vec::new();
    let mut by_subject: Vec<usize> = (0..looked.len()).filter(|&index| looked[index].about != 0).collect();
    by_subject.sort_by(|&a, &b| weights.sum(looked[b].about).total_cmp(&weights.sum(looked[a].about)));
    by_subject.truncate(NEWEST);
    let newest = 0..looked.len().min(NEWEST);
    let in_places = places.iter().map(|place| place.meeting);
    for index in last.clone().chain(named.iter().copied()).chain(in_places).chain(by_subject).chain(of_days.clone()).chain(newest) {
        if !order.contains(&index) && order.len() < MOST_MEETINGS {
            order.push(index);
        }
    }

    let mut opened: BTreeMap<usize, Opened> = BTreeMap::new();
    let (mut room, mut for_summaries) = (ROOM, ROOM_FOR_SUMMARIES);
    for &index in &order {
        let Some(meeting) = store.meeting(looked[index].id)? else { continue };
        let mut words = FoundMeeting {
            title: sent_within(&meeting.title, MOST_TITLE),
            day: day_at(meeting.started_at_ms, utc_offset_minutes),
            ..FoundMeeting::default()
        };
        let mut take = |length: usize| {
            let fits = length <= for_summaries;
            if fits {
                for_summaries -= length;
                room -= length;
            }
            fits
        };
        let summary = summary_of(&meeting).map(|summary| summary_lines(&summary)).unwrap_or_default();
        words.summary = summary.into_iter().take_while(|line| take(letters(&line.text))).take(80).collect();
        let notes = sent_within(&meeting.notes, MOST_NOTES);
        if !notes.is_empty() && take(letters(&notes)) {
            words.notes = notes;
        }
        opened.insert(index, Opened { meeting, words, turns: BTreeSet::new(), taken: 0 });
    }

    for index in last {
        if let Some(one) = opened.get_mut(&index) {
            let half = room.min(MOST_OF_ONE) / 2;
            one.take(one.both_ends(half, half), &mut room);
        }
    }
    for place in &places {
        if let Some(one) = opened.get_mut(&place.meeting) {
            one.take(place.turn.saturating_sub(BEFORE)..(place.turn + AFTER + 1).min(one.meeting.turns.len()), &mut room);
        }
    }
    for index in named.into_iter().chain(of_days) {
        if let Some(one) = opened.get_mut(&index) {
            one.take(0..one.meeting.turns.len(), &mut room);
        }
    }
    // Nothing in it was looked for, and nothing shorter says what it was about.
    for one in opened.values_mut().filter(|one| one.turns.is_empty() && one.words.summary.is_empty()) {
        one.take(one.both_ends(FROM_START, FROM_END), &mut room);
    }
    Ok(opened.into_values().map(Opened::into_found).filter(|found| !is_empty(&found.words)).collect())
}

/// Who and what the meeting was with: its name, those named in it and those invited.
fn with(meeting: &Meeting) -> Vec<String> {
    let guests = meeting.guests.as_deref().and_then(|guests| serde_json::from_str::<Vec<String>>(guests).ok()).unwrap_or_default();
    let named = meeting.people.iter().map(|one| one.name.clone());
    [meeting.title.clone()].into_iter().chain(named).chain(guests).collect()
}

fn is_empty(words: &FoundMeeting) -> bool {
    words.turns.is_empty() && words.summary.is_empty() && words.notes.is_empty()
}

/// A meeting that goes with the question, while what of it is being chosen.
struct Opened {
    meeting: Meeting,
    words: FoundMeeting,
    turns: BTreeSet<usize>,
    /// Letters of its turns so far.
    taken: usize,
}

impl Opened {
    /// All of these turns or none of them.
    fn take(&mut self, turns: impl IntoIterator<Item = usize>, room: &mut usize) {
        let new: Vec<usize> = turns.into_iter().filter(|turn| !self.turns.contains(turn)).collect();
        let length = new.iter().map(|&turn| letters(&self.meeting.turns[turn].text)).sum::<usize>();
        if length <= *room && self.taken + length <= MOST_OF_ONE && self.turns.len() + new.len() <= MOST_TURNS {
            *room -= length;
            self.taken += length;
            self.turns.extend(new);
        }
    }

    /// As many turns from each end as fit, all of them when they do.
    fn both_ends(&self, from_start: usize, from_end: usize) -> Vec<usize> {
        let count = self.meeting.turns.len();
        let fitting = |turns: &mut dyn Iterator<Item = usize>, mut room: usize| {
            turns
                .take_while(|&turn| {
                    let left = room.checked_sub(letters(&self.meeting.turns[turn].text));
                    room = left.unwrap_or(0);
                    left.is_some()
                })
                .take(MOST_TURNS / 2)
                .count()
        };
        let first = fitting(&mut (0..count), from_start);
        let last = fitting(&mut (first..count).rev(), from_end);
        (0..first).chain(count - last..count).collect()
    }

    fn into_found(self) -> Found {
        let Self { meeting, mut words, turns, .. } = self;
        words.turns = turns
            .iter()
            .map(|&turn| &meeting.turns[turn])
            .map(|turn| SummaryTurn {
                side: turn.side.as_str(),
                person: turn.person.filter(|person| (1..=MAX_PEOPLE).contains(person)),
                start_ms: turn.start_ms,
                text: sent(&turn.text),
            })
            .filter(|turn| !turn.text.trim().is_empty())
            .collect();
        let named = meeting.people.iter().filter(|one| words.turns.iter().any(|turn| turn.person == Some(one.person)));
        words.people = named.map(|one| (one.person, sent_name(&one.name))).filter(|(_, name)| !name.is_empty()).collect();
        Found { uid: meeting.uid, words }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_cloud::SummaryPoint;
    use yozma_store::{MeetingSide, MeetingTurn, TextKey};

    /// The database closes before its files go: fields are dropped in this order.
    struct Kept(Store, #[allow(dead_code, reason = "held for its drop")] Files);

    struct Files(std::path::PathBuf);

    impl Kept {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("yozma-recall-{name}-{}.db", std::process::id()));
            let _ = std::fs::remove_file(&path);
            Self(Store::open(&path, Some(TextKey::from_bytes([7; 32]))).unwrap(), Files(path))
        }

        /// Its uid. What is said is five seconds apart.
        fn meeting(&self, title: &str, said: &[String]) -> String {
            let id = self.0.start_meeting().unwrap().unwrap();
            self.0.set_meeting_title(id, title).unwrap();
            for (index, text) in said.iter().enumerate() {
                let side = if index % 2 == 0 { MeetingSide::You } else { MeetingSide::Them };
                self.0
                    .add_meeting_turn(id, &MeetingTurn { side, start_ms: index as u64 * 5_000, text: text.clone(), person: Some(1) })
                    .unwrap();
            }
            self.0.end_meeting(id).unwrap();
            self.0.meeting(id).unwrap().unwrap().uid
        }

        fn gather(&self, words: &[&str]) -> Vec<Found> {
            gather(&self.0, &LookFor { words: words.iter().map(ToString::to_string).collect(), ..LookFor::default() }, 300).unwrap()
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    #[test]
    fn only_what_was_just_asked_goes_with_a_question() {
        let kept = Kept::new("earlier");
        let said = |question: &str| Recalled { question: question.into(), answer: "Ön ikki million.".into(), sources: vec![] };
        for question in ["Narx?", "Kim aytdi?"] {
            kept.0.add_recall(&serde_json::to_string(&said(question)).unwrap(), &[]).unwrap();
        }
        let now = yozma_store::now_ms();
        let asked = |at| earlier(&kept.0, at).unwrap().into_iter().map(|(question, _)| question).collect::<Vec<_>>();
        assert_eq!(asked(now), ["Narx?", "Kim aytdi?"]);
        assert!(asked(now + TOGETHER_MS + 60_000).is_empty());
        assert_eq!(own_words("Narx, to'lov muddati nima bo'ldi?").words, ["Narx", "to'l", "mudd", "nima", "bo'l"]);
        assert_eq!(names_in("На чём сошлись с Рустамом? Кто был, Азиз?"), ["Руста", "Азиз"]);
    }

    #[test]
    fn a_meeting_with_the_person_in_its_name_is_read_whole() {
        let kept = Kept::new("named");
        let mut long = talk(120);
        long[60] = "Ön ikki million, yarmi oldindan.".into();
        let uid = kept.meeting("Rustam aka", &long);
        for _ in 0..12 {
            kept.meeting("", &talk(120));
        }
        // The price was said without the word, and without his name.
        let found = kept.gather(&["Рустам", "narx"]);
        assert_eq!(said(&found, &uid).len(), 120);
        let others: usize = found.iter().filter(|one| one.uid != uid).map(|one| one.words.turns.len()).sum();
        assert!(others < 1_000, "{others}");
    }

    #[test]
    fn the_last_meeting_and_the_days_asked_about_are_read_whole() {
        let kept = Kept::new("last");
        kept.meeting("Oldingi", &talk(150));
        let last = kept.meeting("Oxirgi", &talk(150));
        let looked = |wanted: LookFor| gather(&kept.0, &wanted, 300).unwrap();
        assert_eq!(said(&looked(LookFor { latest: Some(1), ..LookFor::default() }), &last).len(), 150);
        let today = Some(day_at(yozma_store::now_ms(), 300));
        let of_today = looked(LookFor { from: today.clone(), to: today, ..LookFor::default() });
        assert_eq!(of_today.iter().map(|one| one.words.turns.len()).collect::<Vec<_>>(), [150, 150]);
    }

    fn talk(turns: usize) -> Vec<String> {
        (0..turns).map(|index| format!("Bugun reja haqida gaplaşamiz, {index}-gap.")).collect()
    }

    fn said(found: &[Found], uid: &str) -> Vec<String> {
        found
            .iter()
            .find(|one| one.uid == uid)
            .map(|one| one.words.turns.iter().map(|turn| turn.text.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_place_with_the_words_is_found_in_a_long_meeting_with_what_is_around_it() {
        let kept = Kept::new("place");
        let mut long = talk(400);
        long[200] = "Şartnomaning narxi ön ikki million boladi.".into();
        let uid = kept.meeting("Uzun", &long);
        for _ in 0..3 {
            kept.meeting("Boşqa", &talk(30));
        }
        let found = kept.gather(&["narx", "shartnoma", "цен"]);
        let turns = said(&found, &uid);
        assert_eq!(turns.len(), BEFORE + AFTER + 1);
        assert_eq!(turns[BEFORE], "Shartnomaning narxi oʻn ikki million boladi.");
        // The others go too, for "the last meeting": how they began and ended, having no summary.
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].words.day, day_at(yozma_store::now_ms(), 300));
    }

    #[test]
    fn a_word_that_stands_everywhere_does_not_hide_the_one_that_tells() {
        let kept = Kept::new("telling");
        let common = kept.meeting("", &talk(300));
        let mut other = talk(300);
        other[150] = "Reja: Aziz logotipni juma kuni yuboradi.".into();
        let telling = kept.meeting("", &other);
        for _ in 0..20 {
            kept.meeting("", &talk(200));
        }
        let found = kept.gather(&["reja", "logotip"]);
        assert!(said(&found, &telling).iter().any(|text| text.contains("logotip")));
        let all: usize = found.iter().flat_map(|one| &one.words.turns).map(|turn| letters(&turn.text)).sum();
        assert!(all <= ROOM, "{all}");
        assert!(said(&found, &common).len() < 300);
    }

    #[test]
    fn a_question_about_days_or_nothing_in_particular_gets_the_newest_with_their_summaries() {
        let kept = Kept::new("newest");
        let uid = kept.meeting("Dizayn", &talk(100));
        let id = kept.0.meeting_ids(1).unwrap()[0];
        let point = |text: &str| SummaryPoint { text: text.into(), start_ms: 5_000 };
        let summary =
            MeetingSummary {
                tldr: "Dizayn tasdiqlandi.".into(), decisions: vec![point("Yaşil rang qoladi")], ..MeetingSummary::default()
            };
        kept.0.save_meeting_summary(id, &serde_json::to_string(&summary).unwrap(), &[]).unwrap();
        kept.0.set_meeting_notes(id, "Şriftni söraş").unwrap();
        let found = kept.gather(&[]);
        assert_eq!(found.len(), 1);
        let words = &found[0].words;
        assert_eq!((found[0].uid.as_str(), words.title.as_str(), words.notes.as_str()), (uid.as_str(), "Dizayn", "Shriftni soʻrash"));
        assert_eq!(
            words.summary.iter().map(|line| (line.text.as_str(), line.start_ms)).collect::<Vec<_>>(),
            [("Dizayn tasdiqlandi.", None), ("Yashil rang qoladi", Some(5_000))]
        );
        assert!(words.turns.is_empty(), "the summary says it shorter");
        let on = |from: &str, to: &str| {
            gather(&kept.0, &LookFor { words: vec![], from: Some(from.into()), to: Some(to.into()), ..LookFor::default() }, 300)
                .unwrap()
                .len()
        };
        let today = day_at(yozma_store::now_ms(), 300);
        assert_eq!((on(&today, &today), on("2020-01-01", "2020-12-31")), (1, 0));
    }
}
