//! Kotib's summaries. The text of a meeting goes to the backend for one request, which passes it to
//! a model and keeps nothing of it. The sound never leaves the computer.

use crate::client::{Cloud, CloudError};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use yozma_core::Locale;

/// The model reads the whole meeting first. The backend itself gives up after two minutes.
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(150);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryTurn {
    /// `you` or `them`.
    pub side: &'static str,
    pub start_ms: u64,
    pub text: String,
}

/// Something said, and when in the meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPoint {
    pub text: String,
    pub start_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryTopic {
    pub title: String,
    pub points: Vec<SummaryPoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryStep {
    pub action: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    pub start_ms: u64,
}

/// In the turn with this number, `wrong` was misheard for `right`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SummaryCorrection {
    pub turn: usize,
    pub wrong: String,
    pub right: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSummary {
    pub title: String,
    pub tldr: String,
    pub topics: Vec<SummaryTopic>,
    pub decisions: Vec<SummaryPoint>,
    pub next_steps: Vec<SummaryStep>,
    pub open_questions: Vec<SummaryPoint>,
    /// Go into the transcript, so they are not kept with the summary.
    #[serde(default, skip_serializing)]
    pub corrections: Vec<SummaryCorrection>,
}

impl Cloud {
    /// `id` is the meeting's own uuid: asked again for the same one, it is not counted twice.
    pub async fn summarize_meeting(
        &self,
        id: &str,
        seconds: u64,
        locale: Locale,
        notes: &str,
        turns: &[SummaryTurn],
    ) -> Result<MeetingSummary, CloudError> {
        #[derive(Deserialize)]
        struct Answer {
            summary: MeetingSummary,
        }
        let url = self.url(&format!("/v1/kotib/meetings/{id}/summary"));
        let body = serde_json::json!({ "seconds": seconds, "locale": locale.as_str(), "notes": notes, "turns": turns }).to_string();
        let bytes = self
            .authorized(|http| http.post(&url).header("content-type", "application/json").body(body.clone()).timeout(SUMMARY_TIMEOUT))
            .await?;
        crate::client::parse::<Answer>(&bytes).map(|answer| answer.summary)
    }
}
