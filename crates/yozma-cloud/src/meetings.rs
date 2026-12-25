//! Kotib's summaries and answers. The text of a meeting goes to the backend for one request, which passes it to
//! a model and keeps nothing of it. The sound never leaves the computer.

use crate::client::{Cloud, CloudError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
    /// Which of `them`, from 1, when they were told apart by voice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<u32>,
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
    /// The kind of meeting it was written for. Kept with it here, not said by the backend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Only how it ended: the whole summary takes its place when it is written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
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
    /// The names of those of `them` who have one, by their number.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", serialize_with = "as_people")]
    pub people: BTreeMap<u32, String>,
}

fn as_code<S: serde::Serializer>(locale: &Locale, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(locale.as_str())
}

fn as_people<S: serde::Serializer>(people: &BTreeMap<u32, String>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(people.iter().map(|(person, name)| serde_json::json!({ "person": person, "name": name })))
}

/// A question about a meeting and its answer. Without a question and a command it is "what did I miss?".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingAnswer {
    #[serde(default)]
    pub question: String,
    /// What was to be written from the meeting, by its name, in place of a question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub answer: String,
    /// When what it rests on was said, in milliseconds from the start.
    pub moments: Vec<u64>,
}

impl Cloud {
    /// `template` is the kind of meeting, which decides the headings. A `draft` is only how it ended,
    /// and comes sooner.
    pub async fn summarize_meeting(&self, words: &MeetingWords, template: &str, draft: bool) -> Result<MeetingSummary, CloudError> {
        #[derive(Serialize)]
        struct Wanted<'a> {
            #[serde(flatten)]
            words: &'a MeetingWords,
            template: &'a str,
            draft: bool,
        }
        #[derive(Deserialize)]
        struct Answer {
            summary: MeetingSummary,
        }
        let body = serde_json::to_string(&Wanted { words, template, draft }).expect("words are plain data");
        let timeout = if draft { ANSWER_TIMEOUT } else { SUMMARY_TIMEOUT };
        let bytes = self.about_meeting(&words.id, "summary", body, timeout).await?;
        crate::client::parse::<Answer>(&bytes).map(|answer| MeetingSummary { template: Some(template.into()), draft, ..answer.summary })
    }

    /// A few words for what it was about. Not taken off the plan's meetings, so it needs few words itself.
    pub async fn title_meeting(&self, words: &MeetingWords) -> Result<String, CloudError> {
        #[derive(Deserialize)]
        struct Answer {
            title: String,
        }
        let body = serde_json::to_string(words).expect("words are plain data");
        let bytes = self.about_meeting(&words.id, "title", body, ANSWER_TIMEOUT).await?;
        crate::client::parse::<Answer>(&bytes).map(|answer| answer.title)
    }

    /// Also in the middle of a meeting. `earlier`, oldest first, is what the question may refer to.
    /// A `command` takes the question's place.
    pub async fn ask_meeting(
        &self,
        words: &MeetingWords,
        question: &str,
        command: Option<&str>,
        earlier: &[MeetingAnswer],
    ) -> Result<MeetingAnswer, CloudError> {
        #[derive(Serialize)]
        struct Asked<'a> {
            #[serde(flatten)]
            words: &'a MeetingWords,
            question: &'a str,
            command: Option<&'a str>,
            earlier: Vec<serde_json::Value>,
        }
        let earlier = earlier
            .iter()
            .map(|item| serde_json::json!({ "question": item.question, "command": item.command, "answer": item.answer }))
            .collect();
        let body = serde_json::to_string(&Asked { words, question, command, earlier }).expect("words are plain data");
        let bytes = self.about_meeting(&words.id, "ask", body, ANSWER_TIMEOUT).await?;
        crate::client::parse::<MeetingAnswer>(&bytes).map(|answer| MeetingAnswer {
            question: question.into(),
            command: command.map(String::from),
            ..answer
        })
    }

    /// Whether the last summary of the meeting was of use. The meeting itself is not sent.
    pub async fn rate_summary(&self, id: &str, useful: bool) -> Result<(), CloudError> {
        let body = serde_json::json!({ "useful": useful }).to_string();
        self.about_meeting(id, "rating", body, ANSWER_TIMEOUT).await.map(drop)
    }

    async fn about_meeting(&self, id: &str, what: &str, body: String, timeout: Duration) -> Result<Vec<u8>, CloudError> {
        let url = self.url(&format!("/v1/kotib/meetings/{id}/{what}"));
        self.authorized(|http| http.post(&url).header("content-type", "application/json").body(body.clone()).timeout(timeout)).await
    }
}
