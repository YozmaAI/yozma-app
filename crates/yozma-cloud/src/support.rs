//! One conversation with the people behind Yozma, and the places in the code where Yozma failed.

use crate::client::{Cloud, CloudError, REQUEST_TIMEOUT};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A picture goes along, and the line may be slow.
const WITH_PICTURE: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SupportSide {
    Person,
    Owner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportMessage {
    pub id: String,
    pub from: SupportSide,
    pub text: String,
    #[serde(default)]
    pub picture: bool,
    /// Milliseconds since 1970, UTC.
    pub at: u64,
}

/// What waits there for this account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct SupportState {
    #[serde(default)]
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportPicture {
    /// `image/jpeg` or `image/png`.
    pub kind: String,
    pub base64: String,
}

/// Where something failed and how often. A new field here is a privacy decision: never a message, which
/// can quote what somebody said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub kind: FaultKind,
    pub place: String,
    pub version: String,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaultKind {
    /// Yozma stopped.
    Crash,
    /// A page of the Hub.
    Page,
    /// A new version could not be had or installed.
    Update,
}

fn message_body(text: &str, details: Option<&str>, picture: Option<&SupportPicture>) -> String {
    let mut body = serde_json::json!({ "text": text });
    if let Some(details) = details {
        body["details"] = details.into();
    }
    if let Some(picture) = picture {
        body["picture"] = serde_json::json!({ "type": picture.kind, "data": picture.base64 });
    }
    body.to_string()
}

impl Cloud {
    pub async fn support(&self) -> Result<Vec<SupportMessage>, CloudError> {
        #[derive(Deserialize)]
        struct Answer {
            messages: Vec<SupportMessage>,
        }
        let url = self.url("/v1/support");
        let bytes = self.authorized(|http| http.get(&url).timeout(REQUEST_TIMEOUT)).await?;
        Ok(crate::client::parse::<Answer>(&bytes)?.messages)
    }

    pub async fn write_to_support(&self, text: &str, details: Option<&str>, picture: Option<&SupportPicture>) -> Result<(), CloudError> {
        let (url, body) = (self.url("/v1/support"), message_body(text, details, picture));
        let timeout = if picture.is_some() { WITH_PICTURE } else { REQUEST_TIMEOUT };
        self.authorized(|http| http.post(&url).header("content-type", "application/json").body(body.clone()).timeout(timeout)).await?;
        Ok(())
    }

    /// The answers were on the screen.
    pub async fn support_seen(&self) -> Result<(), CloudError> {
        let url = self.url("/v1/support/seen");
        self.authorized(|http| http.post(&url).timeout(REQUEST_TIMEOUT)).await?;
        Ok(())
    }

    /// As a `data:` address.
    pub async fn support_picture(&self, id: &str) -> Result<String, CloudError> {
        self.picture_at(&format!("/v1/support/pictures/{id}")).await
    }

    pub async fn report_faults(&self, faults: &[Fault]) -> Result<(), CloudError> {
        let (url, body) = (self.url("/v1/errors"), serde_json::json!({ "errors": faults }).to_string());
        self.authorized(|http| http.put(&url).header("content-type", "application/json").body(body.clone()).timeout(REQUEST_TIMEOUT))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_person_chose_goes_along() {
        let read = |body: String| serde_json::from_str::<serde_json::Value>(&body).unwrap();
        assert_eq!(read(message_body("Salom", None, None)), serde_json::json!({ "text": "Salom" }));
        let picture = SupportPicture { kind: "image/png".into(), base64: "AAAA".into() };
        assert_eq!(
            read(message_body("Salom", Some("0.6.0"), Some(&picture))),
            serde_json::json!({ "text": "Salom", "details": "0.6.0", "picture": { "type": "image/png", "data": "AAAA" } })
        );
    }

    #[test]
    fn a_fault_says_where_and_how_often_and_nothing_else() {
        let fault = Fault { kind: FaultKind::Crash, place: "engine.rs:42".into(), version: "0.6.0".into(), count: 2 };
        assert_eq!(
            serde_json::to_value(&fault).unwrap(),
            serde_json::json!({ "kind": "crash", "place": "engine.rs:42", "version": "0.6.0", "count": 2 }),
            "a new field is a privacy decision"
        );
    }
}
