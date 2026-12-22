//! Kotib's summaries and answers. The text of a meeting goes to the backend for one request, which passes it to
//! a model and keeps nothing of it. The sound never leaves the computer.

use crate::client::{Cloud, CloudError};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use yozma_core::Locale;

/// The model reads the whole meeting first. The backend itself gives up after two minutes.
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(150);
/// Someone waits for this in the middle of a meeting. The backend gives up after 45 seconds.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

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

/// What goes to the backend about a meeting.
#[derive(Debug, Clone, Serialize)]
pub struct MeetingWords {
    /// The meeting's own uuid: asked about again, it is not counted twice.
    #[serde(skip)]
    pub id: String,
    pub seconds: u64,
    /// The language to answer in.
    #[serde(serialize_with = "as_code")]
    pub locale: Locale,
    pub notes: String,
    pub turns: Vec<SummaryTurn>,
}

fn as_code<S: serde::Serializer>(locale: &Locale, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(locale.as_str())
}

/// A question about a meeting and its answer. An empty question is "what did I miss?".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingAnswer {
    #[serde(default)]
    pub question: String,
    pub answer: String,
    /// When what it rests on was said, in milliseconds from the start.
    pub moments: Vec<u64>,
}

impl Cloud {
    pub async fn summarize_meeting(&self, words: &MeetingWords) -> Result<MeetingSummary, CloudError> {
        #[derive(Deserialize)]
        struct Answer {
            summary: MeetingSummary,
        }
        let body = serde_json::to_string(words).expect("words are plain data");
        let bytes = self.about_meeting(&words.id, "summary", body, SUMMARY_TIMEOUT).await?;
        crate::client::parse::<Answer>(&bytes).map(|answer| answer.summary)
    }

    /// Also in the middle of a meeting. `earlier`, oldest first, is what the question may refer to.
    pub async fn ask_meeting(&self, words: &MeetingWords, question: &str, earlier: &[MeetingAnswer]) -> Result<MeetingAnswer, CloudError> {
        #[derive(Serialize)]
        struct Asked<'a> {
            #[serde(flatten)]
            words: &'a MeetingWords,
            question: &'a str,
            earlier: Vec<serde_json::Value>,
        }
        let earlier = earlier.iter().map(|item| serde_json::json!({ "question": item.question, "answer": item.answer })).collect();
        let body = serde_json::to_string(&Asked { words, question, earlier }).expect("words are plain data");
        let bytes = self.about_meeting(&words.id, "ask", body, ANSWER_TIMEOUT).await?;
        crate::client::parse::<MeetingAnswer>(&bytes).map(|answer| MeetingAnswer { question: question.into(), ..answer })
    }

    async fn about_meeting(&self, id: &str, what: &str, body: String, timeout: Duration) -> Result<Vec<u8>, CloudError> {
        let url = self.url(&format!("/v1/kotib/meetings/{id}/{what}"));
        self.authorized(|http| http.post(&url).header("content-type", "application/json").body(body.clone()).timeout(timeout)).await
    }
}
