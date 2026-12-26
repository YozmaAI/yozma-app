//! Tells the backend how the app is used: how many times each thing on a short list happened on a
//! day, and nothing else. A day's totals go again whenever they grew, so sending twice is harmless.

use crate::client::{Cloud, CloudError, ErrorKind, REQUEST_TIMEOUT};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

/// Time for the start, or a sign-in, to be over.
const SETTLE: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(5 * 60);
/// A backend older than this has nowhere to put them, and will not have for a while.
const NOT_TAKEN: Duration = Duration::from_secs(6 * 60 * 60);

/// A day in Tashkent, YYYY-MM-DD, and the totals the account does not know yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCounts {
    pub day: String,
    pub counts: BTreeMap<String, u64>,
}

pub trait ActivityOutbox: Send + Sync + 'static {
    /// This installation's name for its own numbers.
    fn device(&self) -> Option<String>;
    /// Whether anything is new at all, for whichever account.
    fn waiting(&self) -> bool;
    /// As much as one request may carry. Empty when there is nothing new, or it is turned off.
    fn pending(&self, account: &str) -> Vec<DayCounts>;
    fn mark_sent(&self, account: &str, days: &[DayCounts]);
}

/// Sends everything waiting. Returns how many requests it took.
pub async fn flush_activity(cloud: &Cloud, outbox: &dyn ActivityOutbox) -> Result<u32, CloudError> {
    // Asked first: finding out who is signed in can take a request of its own.
    if !outbox.waiting() {
        return Ok(0);
    }
    let Some(device) = outbox.device() else { return Ok(0) };
    let account = cloud.identity().await?.account;
    let url = cloud.url("/v1/activity");
    let mut sent = 0;
    // Each request carries less than what is waiting, so this ends; the bound is for a store that cannot note it.
    while sent < 10 {
        let days = outbox.pending(&account);
        if days.is_empty() {
            break;
        }
        let days_json: Vec<_> = days.iter().map(|day| serde_json::json!({ "day": day.day, "counts": day.counts })).collect();
        let body = serde_json::json!({ "device": device, "days": days_json }).to_string();
        cloud
            .authorized(|http| http.put(&url).header("content-type", "application/json").body(body.clone()).timeout(REQUEST_TIMEOUT))
            .await?;
        outbox.mark_sent(&account, &days);
        sent += 1;
    }
    Ok(sent)
}

/// Runs for the life of the app. `soon` asks for a round without the wait, as after a sign-in.
pub async fn report_activity_forever(cloud: Arc<Cloud>, outbox: Arc<dyn ActivityOutbox>, soon: Arc<Notify>) {
    let mut wait = Duration::ZERO;
    loop {
        let _ = tokio::time::timeout(wait, soon.notified()).await;
        tokio::time::sleep(SETTLE).await;
        wait = EVERY;
        if !cloud.is_signed_in() {
            continue;
        }
        if let Err(error) = flush_activity(&cloud, outbox.as_ref()).await {
            if error.kind == ErrorKind::NotFound {
                wait = NOT_TAKEN;
            }
            log::warn!("the numbers of use wait: {error}");
        }
    }
}
