//! What a model is asked about a meeting: its summary, and questions. Apart from the running app, so
//! that it can be tried against a backend on this computer.

use crate::{CloudLink, ErrorKind};
use std::pin::pin;
use yozma_cloud::{CloudError, MeetingAnswer, MeetingSummary, MeetingWords, SummaryTurn};
use yozma_core::Locale;
use yozma_store::{Meeting, MeetingFix, Store, StoreError};

/// As many earlier questions as the backend takes.
const EARLIER: usize = 10;
const MAX_QUESTION_CHARS: usize = 1_000;
/// Less than this said is not worth a summary nobody asked for. Anarlog's limits.
const MIN_WORDS: usize = 5;
const MIN_CHARS: usize = 160;

fn unkept(error: StoreError) -> &'static str {
    log::error!("meeting: {error}");
    "failed"
}

fn refused(error: CloudError) -> &'static str {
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

fn words(meeting: &Meeting, until_ms: u64, locale: Locale) -> MeetingWords {
    let turns = meeting.turns.iter().map(|turn| SummaryTurn { side: turn.side.as_str(), start_ms: turn.start_ms, text: turn.text.clone() });
    MeetingWords {
        id: meeting.uid.clone(),
        seconds: until_ms.saturating_sub(meeting.started_at_ms) / 1_000,
        locale,
        notes: meeting.notes.clone(),
        turns: turns.collect(),
    }
}

/// The meeting, once something was said in it.
fn with_words(store: &Store, id: i64) -> Result<Meeting, &'static str> {
    store.meeting(id).map_err(unkept)?.filter(|meeting| !meeting.turns.is_empty()).ok_or("not_ready")
}

fn kept(meeting: &Meeting) -> Option<MeetingSummary> {
    serde_json::from_str(meeting.summary.as_deref()?).ok()
}

/// Whether a summary may be asked for without the person asking: enough was said, and there is none.
pub fn worth_summing(meeting: &Meeting) -> bool {
    let said = |count: fn(&str) -> usize| meeting.turns.iter().map(|turn| count(&turn.text)).sum::<usize>();
    let (words, chars) = (said(|text| text.split_whitespace().count()), said(|text| text.chars().count()));
    meeting.ended_at_ms.is_some() && meeting.summary.is_none() && words >= MIN_WORDS && chars >= MIN_CHARS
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
    let mut whole = pin!(link.summarize_meeting(words.clone(), template.into(), false));
    let answer = if kept(&meeting).is_some_and(|summary| !summary.draft) {
        whole.await
    } else {
        tokio::select! {
            biased;
            answer = &mut whole => answer,
            draft = link.summarize_meeting(words, template.into(), true) => {
                match draft {
                    Ok(draft) => {
                        store.save_meeting_summary(id, &serde_json::to_string(&draft).expect("a summary is plain data"), &[]).map_err(unkept)?;
                        drafted();
                    }
                    Err(error) => log::info!("meeting: no draft: {error}"),
                }
                whole.await
            }
        }
    };
    let summary = answer.map_err(refused)?;
    let fixes: Vec<MeetingFix> =
        summary.corrections.iter().map(|fix| MeetingFix { turn: fix.turn, wrong: fix.wrong.clone(), right: fix.right.clone() }).collect();
    let json = serde_json::to_string(&summary).expect("a summary is plain data");
    let done = store.save_meeting_summary(id, &json, &fixes).map_err(unkept)?;
    log::info!("meeting summary: kept, {done} of {} corrections made", fixes.len());
    if meeting.title.is_empty() {
        store.set_meeting_title(id, &summary.title).map_err(unkept)?;
    }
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
    let question: String = question.trim().chars().take(MAX_QUESTION_CHARS).collect();
    let answer = link.ask_meeting(words(&meeting, until, locale), question, command, earlier).await.map_err(refused)?;
    let json = serde_json::to_string(&answer).expect("an answer is plain data");
    store.add_meeting_answer(id, &json).map_err(unkept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_store::{MeetingSide, MeetingTurn};

    fn meeting(texts: &[&str]) -> Meeting {
        let turn = |text: &&str| MeetingTurn { side: MeetingSide::You, start_ms: 0, text: (*text).into() };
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
        }
    }

    #[test]
    fn only_a_meeting_with_something_said_is_summed_up_by_itself() {
        let long = "Yangi versiyani juma kuni chiqaramiz, sinov esa payshanba kuni tugaydi.";
        assert!(worth_summing(&meeting(&[long, long, long])));
        assert!(!worth_summing(&meeting(&["Alo, eshityapsizmi?", "Ha."])));
        assert!(!worth_summing(&meeting(&[&"a".repeat(400)])));
        assert!(!worth_summing(&Meeting { ended_at_ms: None, ..meeting(&[long, long, long]) }));
        assert!(!worth_summing(&Meeting { summary: Some("{}".into()), ..meeting(&[long, long, long]) }));
    }
}
