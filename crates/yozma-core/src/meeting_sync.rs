//! What the sync of Kotib's meetings needs from the local database. The sealing and the backend are
//! yozma-cloud's, with the same key as the dictation history (`history_sync.rs`).
//!
//! A meeting goes whole, but its parts change apart: a note typed on one computer must not undo a
//! question asked on another. So each part says when it was last changed, the later one stays, and
//! answers only add up. A deletion wins over everything: what was deleted never comes back.

use serde::{Deserialize, Serialize};

/// `at` is when it was last changed, in milliseconds since 1970; 0 for as it was first kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part<T> {
    pub at: u64,
    pub value: T,
}

/// One meeting as it travels between computers, sealed. Only they read it. Times within it are
/// milliseconds: since 1970, or for what was said, since it began.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MeetingCopy {
    pub started_at: u64,
    pub ended_at: u64,
    pub title: Part<String>,
    pub notes: Part<String>,
    /// Those the calendar says were invited, as the store keeps them: JSON.
    pub guests: Part<Option<String>>,
    pub turns: Part<Vec<CopiedTurn>>,
    /// The names given to the others, by number.
    pub people: Part<Vec<(u32, String)>>,
    /// JSON, as the store keeps it.
    pub summary: Part<Option<String>>,
    pub answers: Vec<CopiedAnswer>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedTurn {
    /// The person at the computer it was recorded on, or the others.
    pub you: bool,
    pub start_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<u32>,
    /// What the recogniser wrote, where the summary put a word right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedAnswer {
    /// The same on every computer.
    pub id: String,
    pub at: u64,
    /// JSON, as the store keeps it.
    pub said: String,
}

/// `meeting` is `None` for a deletion. `id` is the meeting's uid, the same everywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedMeeting {
    pub id: String,
    pub updated_at: u64,
    pub meeting: Option<MeetingCopy>,
}

pub trait MeetingStore: Send + Sync {
    /// Whether the person wants their meetings on their other computers. `None`: not asked yet.
    fn meetings_synced(&self, account: &str) -> Option<bool>;
    fn set_meetings_synced(&self, account: &str, on: bool);
    /// Where reading the account's meetings got to.
    fn meeting_cursor(&self, account: &str) -> u64;
    fn set_meeting_cursor(&self, account: &str, cursor: u64);
    /// Finished meetings of `account` with something the backend does not have, and deletions.
    fn pending_meetings(&self, account: &str, limit: usize) -> Vec<SyncedMeeting>;
    /// The backend has these. One changed again meanwhile stays pending.
    fn mark_meetings_sent(&self, items: &[SyncedMeeting]);
    /// From the account's other computers, joined with what is here. Where this one knows more, the
    /// meeting is pending again. Returns how many changed anything here.
    fn apply_meetings(&self, account: &str, items: &[SyncedMeeting]) -> Result<usize, String>;
    /// The account's synced meetings are gone from the backend: all of them have to go up again.
    fn send_meetings_again(&self, account: &str);
}
