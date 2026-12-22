//! What a model is asked about a meeting: its summary, and questions. Apart from the running app, so
//! that it can be tried against a backend on this computer.

use crate::{CloudLink, ErrorKind};
use yozma_cloud::{CloudError, MeetingAnswer, MeetingWords, SummaryTurn};
use yozma_core::Locale;
use yozma_store::{Meeting, MeetingFix, Store, StoreError};

/// As many earlier questions as the backend takes.
const EARLIER: usize = 10;
const MAX_QUESTION_CHARS: usize = 1_000;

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

pub async fn summarize(store: &Store, link: &CloudLink, id: i64, locale: Locale) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    // Its last sentences may still be on their way, and they often hold what was agreed.
    let ended = meeting.ended_at_ms.ok_or("not_ready")?;
    let summary = link.summarize_meeting(words(&meeting, ended, locale)).await.map_err(refused)?;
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

pub async fn ask(store: &Store, link: &CloudLink, id: i64, question: &str, locale: Locale) -> Result<(), &'static str> {
    let meeting = with_words(store, id)?;
    let until = meeting.ended_at_ms.unwrap_or_else(yozma_store::now_ms);
    let mut earlier: Vec<MeetingAnswer> = meeting.answers.iter().filter_map(|said| serde_json::from_str(said).ok()).collect();
    earlier.drain(..earlier.len().saturating_sub(EARLIER));
    let question: String = question.trim().chars().take(MAX_QUESTION_CHARS).collect();
    let answer = link.ask_meeting(words(&meeting, until, locale), question, earlier).await.map_err(refused)?;
    let json = serde_json::to_string(&answer).expect("an answer is plain data");
    store.add_meeting_answer(id, &json).map_err(unkept)
}
