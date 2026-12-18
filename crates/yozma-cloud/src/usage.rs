//! Tells the backend how much was dictated: numbers only, never any text. A dictation stays in
//! the outbox until the backend has confirmed it. Sending one twice is harmless, because each
//! carries its own id and the backend counts an id once.

use crate::client::{Cloud, CloudError};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;

const REPORT_EVERY: Duration = Duration::from_secs(30);
/// The most the backend takes in one request.
const BATCH: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsentEvent {
    pub id: String,
    pub seconds: u32,
    pub words: u32,
}

pub trait UsageOutbox: Send + Sync + 'static {
    fn unsent(&self, limit: u32) -> Vec<UnsentEvent>;
    fn mark_sent(&self, ids: &[String]);
}

#[derive(Deserialize)]
struct Accepted {
    accepted: u32,
}

/// Sends everything waiting. Returns how many the backend had not seen before.
pub async fn flush_usage(cloud: &Cloud, outbox: &dyn UsageOutbox) -> Result<u32, CloudError> {
    let mut total = 0;
    loop {
        let events = outbox.unsent(BATCH);
        if events.is_empty() {
            return Ok(total);
        }
        let body = serde_json::json!({
            "events": events.iter().map(|event| serde_json::json!({
                "id": event.id,
                "seconds": event.seconds,
                "words": event.words,
            })).collect::<Vec<_>>(),
        })
        .to_string();
        let answer: Accepted = cloud.post_json("/v1/usage", body).await?;
        total += answer.accepted;
        let ids: Vec<String> = events.iter().map(|event| event.id.clone()).collect();
        outbox.mark_sent(&ids);
        if events.len() < BATCH as usize {
            return Ok(total);
        }
    }
}

/// Runs for the life of the app. A failed attempt just waits for the next round.
pub async fn report_usage_forever(cloud: Arc<Cloud>, outbox: Arc<dyn UsageOutbox>) {
    loop {
        tokio::time::sleep(REPORT_EVERY).await;
        if cloud.is_signed_in()
            && let Err(error) = flush_usage(&cloud, outbox.as_ref()).await
        {
            log::warn!("usage report failed: {error}");
        }
    }
}
