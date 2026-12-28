//! What a model is asked about a meeting: its summary, and questions. Apart from the running app, so
//! that it can be tried against a backend on this computer.

use crate::{CloudLink, ErrorKind, LENGTH_SETTING, WISHES_SETTING};
use std::collections::BTreeMap;
use std::pin::pin;
use yozma_cloud::{CloudError, MeetingAnswer, MeetingSummary, MeetingWords, SummaryStyle, SummaryTurn};
use yozma_core::Locale;
use yozma_core::ports::SessionStore;
use yozma_store::{Meeting, MeetingFix, Store, StoreError};
use yozma_text::{
    ApostropheStyle, answer_to_cyrillic, cyrillic_to_latin, legacy_to_new_latin, mend_mixed_cyrillic, mend_mixed_words,
    new_to_legacy_latin, normalize_apostrophes,
};

/// As many earlier questions as the backend takes.
pub(crate) const EARLIER: usize = 10;
pub(crate) const MAX_QUESTION_CHARS: usize = 1_000;
/// As the backend takes them.
const MAX_WISHES_CHARS: usize = 500;
/// The backend refuses a whole meeting for a higher number or a longer name.
pub(crate) const MAX_PEOPLE: u32 = 50;
const MAX_NAME_CHARS: usize = 60;
/// Less than this said is not worth a summary nobody asked for. Anarlog's limits.
const MIN_WORDS: usize = 5;
const MIN_CHARS: usize = 160;
/// Of a long meeting a name needs how it began and how it ended. The backend takes 16 000.
const NAME_FROM_START: usize = 8_000;
const NAME_FROM_END: usize = 4_000;

pub(crate) fn unkept(error: StoreError) -> &'static str {
    log::error!("meeting: {error}");
    "failed"
}

pub(crate) fn refused(error: CloudError) -> &'static str {
    log::warn!("meeting: {error}");
    match error.kind {
        ErrorKind::PlanRequired | ErrorKind::AccessRestricted => "plan",
        ErrorKind::QuotaExceeded => "quota",
        ErrorKind::RateLimited => "limit",
        ErrorKind::Offline | ErrorKind::Timeout => "offline",
        ErrorKind::AuthExpired => "signed_out",
        _ => "failed",
    }
}

/// As it goes to the model: Uzbek in the 1995 spelling. In the letters of the 2026 alphabet the model
/// took `ön million`, ten million, for one million.
pub(crate) fn sent(text: &str) -> String {
    new_to_legacy_latin(text, ApostropheStyle::Official)
}

/// As `sent`, no longer than the backend takes: a text gets longer in the older spelling, and the
/// backend counts as JavaScript does, in UTF-16.
pub(crate) fn sent_within(text: &str, mut room: usize) -> String {
    let fits = |letter: &char| {
        let left = room.checked_sub(letter.len_utf16());
        room = left.unwrap_or(0);
        left.is_some()
    };
    sent(text).trim().chars().take_while(fits).collect::<String>().trim_end().into()
}

pub(crate) fn sent_name(name: &str) -> String {
    sent_within(name, MAX_NAME_CHARS)
}

/// As it is shown: in the alphabet the person writes in. Cyrillic, Russian and English come as they
/// should be read.
pub(crate) fn shown(text: &str, locale: Locale, style: ApostropheStyle) -> String {
    match locale {
        Locale::UzLatin => normalize_apostrophes(&mend_mixed_words(text), style),
        Locale::UzCyrillic => mend_mixed_cyrillic(text),
        _ => text.into(),
    }
}

fn shown_summary(mut summary: MeetingSummary, locale: Locale, style: ApostropheStyle) -> MeetingSummary {
    let show = |text: &mut String| *text = shown(text, locale, style);
    show(&mut summary.title);
    show(&mut summary.tldr);
    for topic in &mut summary.topics {
        show(&mut topic.title);
        topic.points.iter_mut().for_each(|point| show(&mut point.text));
    }
    summary.decisions.iter_mut().chain(&mut summary.open_questions).for_each(|point| show(&mut point.text));
    for step in &mut summary.next_steps {
        show(&mut step.action);
        step.owner.iter_mut().chain(&mut step.due).for_each(show);
    }
    summary
}

/// A correction of what was sent, as one of what is kept.
fn fix_of(meeting: &Meeting, turn: usize, wrong: &str, right: &str) -> Option<MeetingFix> {
    let kept = &meeting.turns.get(turn)?.text;
    let spell = |word: &str| if *kept == sent(kept) { word.into() } else { legacy_to_new_latin(word) };
    Some(MeetingFix { turn, wrong: spell(wrong), right: spell(right) })
}

fn words(meeting: &Meeting, until_ms: u64, locale: Locale) -> MeetingWords {
    let turns = meeting.turns.iter().map(|turn| SummaryTurn {
        side: turn.side.as_str(),
        person: turn.person.filter(|person| (1..=MAX_PEOPLE).contains(person)),
        start_ms: turn.start_ms,
        text: sent(&turn.text),
    });
    let named = meeting.people.iter().filter(|one| (1..=MAX_PEOPLE).contains(&one.person));
    MeetingWords {
        id: meeting.uid.clone(),
        seconds: until_ms.saturating_sub(meeting.started_at_ms) / 1_000,
        locale,
        notes: sent(&meeting.notes),
        turns: turns.collect(),
        people: named.map(|one| (one.person, sent_name(&one.name))).filter(|(_, name)| !name.is_empty()).collect(),
    }
}

/// The meeting, once something was said in it.
fn with_words(store: &Store, id: i64) -> Result<Meeting, &'static str> {
    store.meeting(id).map_err(unkept)?.filter(|meeting| !meeting.turns.is_empty()).ok_or("not_ready")
}

fn kept(meeting: &Meeting) -> Option<MeetingSummary> {
    serde_json::from_str(meeting.summary.as_deref()?).ok()
}

/// Whether enough was said for a model to be asked without the person asking.
fn enough_said(meeting: &Meeting) -> bool {
    let said = |count: fn(&str) -> usize| meeting.turns.iter().map(|turn| count(&turn.text)).sum::<usize>();
    let (words, chars) = (said(|text| text.split_whitespace().count()), said(|text| text.chars().count()));
    meeting.ended_at_ms.is_some() && words >= MIN_WORDS && chars >= MIN_CHARS
}

/// Whether to sum the meeting up without being asked.
pub fn worth_summing(meeting: &Meeting) -> bool {
    meeting.summary.is_none() && enough_said(meeting)
}

/// Whether to name it without being asked. A name from the calendar or typed by the person stays.
pub fn worth_naming(meeting: &Meeting) -> bool {
    meeting.title.is_empty() && enough_said(meeting)
}

/// How it began and how it ended, whole sentences, when all of it is longer than the two.
fn both_ends(mut turns: Vec<SummaryTurn>) -> Vec<SummaryTurn> {
    let fitting = |turns: &mut dyn Iterator<Item = &SummaryTurn>, mut room: usize| {
        turns
            .take_while(|turn| {
                let left = room.checked_sub(turn.text.encode_utf16().count());
                room = left.unwrap_or(0);
                left.is_some()
            })
            .count()
    };
    let first = fitting(&mut turns.iter(), NAME_FROM_START);
    let last = fitting(&mut turns[first..].iter().rev(), NAME_FROM_END);
    turns.drain(first..turns.len() - last);
    turns
}

/// Keeps a model's name for the meeting unless it got one while that was thought of.
fn keep_name(store: &Store, id: i64, title: &str) -> Result<(), &'static str> {
    if store.meeting(id).map_err(unkept)?.is_some_and(|meeting| meeting.title.is_empty()) {
        store.set_meeting_title(id, title).map_err(unkept)?;
    }
    Ok(())
}

/// Fails as `summarize` does, and with "failed" when the backend has no summary to rate.
pub async fn rate(store: &Store, link: &CloudLink, id: i64, useful: bool) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    link.rate_summary(meeting.uid, useful).await.map_err(refused)
}

/// Asks for a name and keeps it.
pub async fn name(store: &Store, link: &CloudLink, id: i64, locale: Locale) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    let ended = meeting.ended_at_ms.ok_or("not_ready")?;
    let whole = words(&meeting, ended, locale);
    let part = MeetingWords { notes: String::new(), turns: both_ends(whole.turns), ..whole };
    if part.turns.is_empty() {
        return Err("not_ready");
    }
    let title = link.title_meeting(part).await.map_err(refused)?;
    keep_name(store, id, &shown(&title, locale, store.settings().apostrophe))
}

/// Asks for the summary and, while there is none to read, for a draft of it as well: `drafted` is
/// called when that is kept. The whole one takes its place; if it does not come, the draft stays.
pub async fn summarize(
    store: &Store,
    link: &CloudLink,
    id: i64,
    template: &str,
    locale: Locale,
    drafted: impl Fn(),
) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    // Its last sentences may still be on their way, and they often hold what was agreed.
    let ended = meeting.ended_at_ms.ok_or("not_ready")?;
    let words = words(&meeting, ended, locale);
    let style = store.settings().apostrophe;
    let set = |key: &str| store.hub_setting(key).ok().flatten().unwrap_or_default();
    let length = Some(set(LENGTH_SETTING)).filter(|length| !length.is_empty()).unwrap_or("normal".into());
    let wanted = SummaryStyle { template: template.into(), length, wishes: sent_within(&set(WISHES_SETTING), MAX_WISHES_CHARS) };
    let mut whole = pin!(link.summarize_meeting(words.clone(), wanted.clone(), false));
    let answer = if kept(&meeting).is_some_and(|summary| !summary.draft) {
        whole.await
    } else {
        tokio::select! {
            biased;
            answer = &mut whole => answer,
            draft = link.summarize_meeting(words, wanted, true) => {
                match draft {
                    Ok(draft) => {
                        let draft = shown_summary(draft, locale, style);
                        store.save_meeting_summary(id, &serde_json::to_string(&draft).expect("a summary is plain data"), &[]).map_err(unkept)?;
                        keep_name(store, id, &draft.title)?;
                        drafted();
                    }
                    Err(error) => log::info!("meeting: no draft: {error}"),
                }
                whole.await
            }
        }
    };
    let summary = shown_summary(answer.map_err(refused)?, locale, style);
    let fixes: Vec<MeetingFix> = summary.corrections.iter().filter_map(|fix| fix_of(&meeting, fix.turn, &fix.wrong, &fix.right)).collect();
    let json = serde_json::to_string(&summary).expect("a summary is plain data");
    let done = store.save_meeting_summary(id, &json, &fixes).map_err(unkept)?;
    log::info!("meeting summary: kept, {done} of {} corrections made", fixes.len());
    keep_name(store, id, &summary.title)
}

/// Keeps the summary in another language beside it, unless it is there already. Between the two alphabets
/// of Uzbek nothing is sent. Only a whole summary: fails with "not_ready" for a draft.
pub async fn translate(store: &Store, link: Option<&CloudLink>, id: i64, to: Locale) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    let summary = kept(&meeting).filter(|summary| !summary.draft).ok_or("not_ready")?;
    let code = to.as_str();
    if summary.language.as_deref() == Some(code) || summary.translations.contains_key(code) {
        return Ok(());
    }
    let apostrophe = store.settings().apostrophe;
    let mut told = MeetingSummary { language: Some(code.into()), translations: BTreeMap::new(), ..summary.clone() };
    let mut written = summary.language.as_deref().and_then(Locale::parse);
    if !matches!(written, Some(Locale::UzLatin | Locale::UzCyrillic)) || !matches!(to, Locale::UzLatin | Locale::UzCyrillic) {
        // In Cyrillic the model gets the letters of Uzbek numbers wrong.
        let into = if to == Locale::UzCyrillic { Locale::UzLatin } else { to };
        let texts: Vec<String> = told.texts().into_iter().map(|text| sent(text)).collect();
        let back = link.ok_or("signed_out")?.translate_summary(meeting.uid.clone(), into, texts).await.map_err(refused)?;
        let places = told.texts();
        if places.len() != back.len() {
            return Err("failed");
        }
        for (place, text) in places.into_iter().zip(back) {
            *place = shown(&text, into, apostrophe);
        }
        written = Some(into);
    }
    for text in told.texts() {
        match (written, to) {
            (Some(Locale::UzLatin), Locale::UzCyrillic) => *text = answer_to_cyrillic(&sent(text)),
            (Some(Locale::UzCyrillic), Locale::UzLatin) => *text = cyrillic_to_latin(text, apostrophe),
            _ => {}
        }
    }
    // It may have been written again meanwhile, and another translation may have come.
    let meeting = with_words(store, id)?;
    let mut now = kept(&meeting).ok_or("not_ready")?;
    if (MeetingSummary { translations: BTreeMap::new(), ..now.clone() }) != (MeetingSummary { translations: BTreeMap::new(), ..summary }) {
        return Err("failed");
    }
    now.translations.insert(code.into(), told);
    let json = serde_json::to_string(&now).expect("a summary is plain data");
    store.save_meeting_summary(id, &json, &[]).map_err(unkept)?;
    Ok(())
}

/// A `command`, by its name, takes the question's place. Without either: what was missed.
pub async fn ask(
    store: &Store,
    link: &CloudLink,
    id: i64,
    question: &str,
    command: Option<String>,
    locale: Locale,
) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    let until = meeting.ended_at_ms.unwrap_or_else(yozma_store::now_ms);
    let mut earlier: Vec<MeetingAnswer> = meeting.answers.iter().filter_map(|said| serde_json::from_str(said).ok()).collect();
    earlier.drain(..earlier.len().saturating_sub(EARLIER));
    for item in &mut earlier {
        (item.question, item.answer) = (sent(&item.question), sent(&item.answer));
    }
    let question: String = question.trim().chars().take(MAX_QUESTION_CHARS).collect();
    let answer = link.ask_meeting(words(&meeting, until, locale), sent(&question), command, earlier).await.map_err(refused)?;
    let answer = MeetingAnswer { answer: shown(&answer.answer, locale, store.settings().apostrophe), question, ..answer };
    let json = serde_json::to_string(&answer).expect("an answer is plain data");
    store.add_meeting_answer(id, &json).map_err(unkept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_cloud::SummaryStep;
    use yozma_store::{MeetingPerson, MeetingSide, MeetingTurn};

    fn meeting(texts: &[&str]) -> Meeting {
        let turn = |text: &&str| MeetingTurn { side: MeetingSide::You, start_ms: 0, text: (*text).into(), person: None };
        Meeting {
            id: 1,
            uid: String::new(),
            title: String::new(),
            notes: String::new(),
            started_at_ms: 0,
            ended_at_ms: Some(60_000),
            turns: texts.iter().map(turn).collect(),
            summary: None,
            answers: Vec::new(),
            people: Vec::new(),
            guests: None,
        }
    }

    #[test]
    fn the_model_gets_the_older_spelling_and_the_person_their_own() {
        let meeting = meeting(&["Ön million söm, Dilşot aytdi."]);
        assert_eq!(words(&meeting, 60_000, Locale::UzLatin).turns[0].text, "Oʻn million soʻm, Dilshot aytdi.");
        let answer = "Oʻn million so'm kecha ajratildi, Dilshod aytdi: «Хорошо».";
        assert_eq!(shown(answer, Locale::UzLatin, ApostropheStyle::New), "Ön million söm keça ajratildi, Dilşod aytdi: «Хорошо».");
        assert_eq!(shown("Javob keча keldi", Locale::UzLatin, ApostropheStyle::Official), "Javob kecha keldi");
        assert_eq!(shown("Аziz Telegramга ёзди, Zoom", Locale::UzCyrillic, ApostropheStyle::New), "Азиз Telegramга ёзди, Zoom");
        assert_eq!(shown("API-интеграция, oʻn", Locale::Russian, ApostropheStyle::New), "API-интеграция, oʻn");
    }

    #[test]
    fn between_the_two_alphabets_a_summary_is_translated_here_and_a_new_one_drops_it() {
        let path = std::env::temp_dir().join(format!("yozma-translate-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path, Some(yozma_store::TextKey::from_bytes([7; 32]))).unwrap();
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &MeetingTurn { side: MeetingSide::You, start_ms: 0, text: "Salom".into(), person: None }).unwrap();
        let summary = MeetingSummary {
            tldr: "Narx sakkiz million söm, Word şart emas.".into(),
            next_steps: vec![SummaryStep { action: "Şartnoma tuziş".into(), owner: Some("Siz".into()), due: None, start_ms: 7 }],
            language: Some("uz-Latn".into()),
            ..MeetingSummary::default()
        };
        let keep = |summary: &MeetingSummary| store.save_meeting_summary(id, &serde_json::to_string(summary).unwrap(), &[]).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let translate = |to| runtime.block_on(super::translate(&store, None, id, to));
        assert_eq!(translate(Locale::UzCyrillic), Err("not_ready"));
        keep(&MeetingSummary { draft: true, ..summary.clone() });
        assert_eq!(translate(Locale::UzCyrillic), Err("not_ready"));
        keep(&summary);
        assert_eq!((translate(Locale::UzLatin), translate(Locale::UzCyrillic), translate(Locale::UzCyrillic)), (Ok(()), Ok(()), Ok(())));
        assert_eq!(translate(Locale::Russian), Err("signed_out"), "that one needs the backend");
        let now = kept(&store.meeting(id).unwrap().unwrap()).unwrap();
        assert_eq!((now.tldr.as_str(), now.translations.len()), (summary.tldr.as_str(), 1));
        let told = &now.translations["uz-Cyrl"];
        assert_eq!(told.tldr, "Нарх саккиз миллион сўм, Word шарт эмас.");
        assert_eq!(
            (told.next_steps[0].action.as_str(), told.next_steps[0].owner.as_deref(), told.next_steps[0].start_ms),
            ("Шартнома тузиш", Some("Сиз"), 7)
        );
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_others_go_by_number_and_by_the_name_they_were_given() {
        let mut meeting = meeting(&["Kim yozadi?", "Men.", "Mayli."]);
        for (turn, person) in meeting.turns.iter_mut().zip([Some(1), None, Some(51)]) {
            (turn.side, turn.person) = (MeetingSide::Them, person);
        }
        let named = |person, name: &str| MeetingPerson { person, name: name.into() };
        meeting.people = vec![named(1, "Şahnoza Ğaniyeva"), named(2, &"ş".repeat(60)), named(3, &"😀".repeat(60)), named(51, "Ali")];
        let words = words(&meeting, 60_000, Locale::UzLatin);
        assert_eq!(words.turns.iter().map(|turn| turn.person).collect::<Vec<_>>(), [Some(1), None, None]);
        assert_eq!(words.people.keys().copied().collect::<Vec<_>>(), [1, 2, 3], "one refused number would refuse the meeting");
        assert_eq!(words.people[&1], "Shahnoza Gʻaniyeva");
        assert_eq!((words.people[&2].len(), words.people[&3].encode_utf16().count()), (60, 60));
        assert_eq!(shown(&words.people[&1], Locale::UzLatin, ApostropheStyle::New), "Şahnoza Ğaniyeva");
    }

    #[test]
    fn a_correction_is_made_in_the_letters_the_meeting_is_kept_in() {
        let fix = |kept: &str| fix_of(&meeting(&[kept]), 0, "Dilshot", "Dilshod").unwrap();
        assert_eq!((fix("Dilşot keldi").wrong.as_str(), fix("Dilşot keldi").right.as_str()), ("Dilşot", "Dilşod"));
        assert_eq!(fix("Dilshot keldi").wrong, "Dilshot");
        assert_eq!(fix_of(&meeting(&[]), 3, "a", "b"), None);
    }

    #[test]
    fn only_a_meeting_with_something_said_is_summed_up_by_itself() {
        let long = "Yangi versiyani juma kuni chiqaramiz, sinov esa payshanba kuni tugaydi.";
        assert!(worth_summing(&meeting(&[long, long, long])));
        assert!(!worth_summing(&meeting(&["Alo, eshityapsizmi?", "Ha."])));
        assert!(!worth_summing(&meeting(&[&"a".repeat(400)])));
        assert!(!worth_summing(&Meeting { ended_at_ms: None, ..meeting(&[long, long, long]) }));
        assert!(!worth_summing(&Meeting { summary: Some("{}".into()), ..meeting(&[long, long, long]) }));
        assert!(worth_naming(&Meeting { summary: Some("{}".into()), ..meeting(&[long, long, long]) }));
        assert!(!worth_naming(&Meeting { title: "Reja".into(), ..meeting(&[long, long, long]) }));
    }

    #[test]
    fn a_name_is_asked_for_with_how_the_meeting_began_and_ended() {
        let short = words(&meeting(&["bir", "ikki"]), 60_000, Locale::UzLatin).turns;
        assert_eq!(both_ends(short.clone()), short);
        let said: Vec<String> = (0..60).map(|n| format!("{n:02}{}", "a".repeat(498))).collect();
        let said: Vec<&str> = said.iter().map(String::as_str).collect();
        let kept = both_ends(words(&meeting(&said), 60_000, Locale::English).turns);
        let numbers: Vec<&str> = kept.iter().map(|turn| &turn.text[..2]).collect();
        assert_eq!((numbers.len(), numbers[0], numbers[15], numbers[16], numbers[23]), (24, "00", "15", "52", "59"));
        assert!(both_ends(words(&meeting(&[&"a".repeat(9_000)]), 60_000, Locale::English).turns).is_empty());
    }
}
