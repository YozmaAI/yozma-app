//! News and questions the owner sends to the app, shown there in a window of their own. The words
//! come from the backend, already in the person's language, so this copy may be older than what is
//! asked of it: whatever it cannot read is passed over, and the account is read all the same.

use crate::client::{Cloud, CloudError, ErrorKind, REQUEST_TIMEOUT};
use serde::{Deserialize, Deserializer, Serialize};
use std::time::Duration;

const MAX_BUTTONS: usize = 2;
const MAX_OPTIONS: usize = 6;
/// Far longer than the backend lets through: only so that nothing absurd is drawn.
const MAX_CHARS: usize = 2_000;
const MAX_PICTURE_BYTES: usize = 512 * 1024;
/// What is told about a news item is worth a few tries, and no more: the backend asks again next time.
const TRIES: [Duration; 4] = [Duration::ZERO, Duration::from_secs(5), Duration::from_secs(30), Duration::from_secs(180)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsKind {
    News,
    Question,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsLook {
    #[default]
    Green,
    Paper,
    Clay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsAction {
    Close,
    /// Opens the Hub on the page named in `target`.
    Page,
    /// Opens the address in `target` in the browser.
    Link,
    /// Opens Yozma's bot, on this account's own link.
    Telegram,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsButton {
    pub id: String,
    pub label: String,
    pub action: NewsAction,
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    pub id: String,
    pub kind: NewsKind,
    /// A look this copy does not know is drawn as the usual one.
    #[serde(default, deserialize_with = "known_look")]
    pub look: NewsLook,
    #[serde(default)]
    pub over: Option<String>,
    /// `*These words*` are set in italics.
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// `Cloud::news_picture` has one.
    #[serde(default)]
    pub picture: bool,
    #[serde(default)]
    pub buttons: Vec<NewsButton>,
    /// A question's answers.
    #[serde(default)]
    pub options: Vec<NewsOption>,
    /// The question can be answered in one's own words too.
    #[serde(default)]
    pub write: bool,
}

fn known_look<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NewsLook, D::Error> {
    let look = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(look).unwrap_or_default())
}

/// For `Account::news`: nothing rather than an account that cannot be read.
pub(crate) fn readable<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<News>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.is_null() {
        return Ok(None);
    }
    let news = serde_json::from_value::<News>(value).ok().filter(News::makes_sense);
    if news.is_none() {
        log::warn!("news this copy cannot show is passed over");
    }
    Ok(news)
}

/// It goes into an address, so it is only what the backend makes ids of.
fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

impl NewsButton {
    fn makes_sense(&self) -> bool {
        let target = self.target.as_deref().unwrap_or_default();
        is_id(&self.id)
            && !self.label.trim().is_empty()
            && match self.action {
                NewsAction::Close | NewsAction::Telegram => true,
                NewsAction::Page => !target.is_empty(),
                NewsAction::Link => target.starts_with("https://"),
            }
    }
}

impl News {
    fn makes_sense(&self) -> bool {
        let answers = self.options.len() <= MAX_OPTIONS && self.options.iter().all(|one| is_id(&one.id) && !one.label.trim().is_empty());
        let asks = self.kind == NewsKind::News || self.options.len() >= 2 || self.write;
        is_id(&self.id)
            && !self.title.trim().is_empty()
            && self.title.chars().count() + self.body.chars().count() <= MAX_CHARS
            && self.buttons.len() <= MAX_BUTTONS
            && self.buttons.iter().all(NewsButton::makes_sense)
            && answers
            && asks
    }
}

/// What the person did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsEvent {
    /// The window is up.
    Shown,
    /// Answered or closed: a button's id, an option's id, or "close"; and what was written, if anything.
    Done { choice: Option<String>, text: Option<String> },
}

impl NewsEvent {
    fn body(&self) -> String {
        match self {
            Self::Shown => serde_json::json!({ "event": "shown" }),
            Self::Done { choice, text: None } => serde_json::json!({ "event": "done", "choice": choice }),
            Self::Done { choice, text: Some(text) } => serde_json::json!({ "event": "done", "choice": choice, "text": text }),
        }
        .to_string()
    }
}

/// By its first bytes, whatever the backend calls it.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

impl Cloud {
    /// As a `data:` address, the only kind the page may draw from.
    pub async fn news_picture(&self, id: &str) -> Result<String, CloudError> {
        self.picture_at(&format!("/v1/news/{id}/picture")).await
    }

    pub(crate) async fn picture_at(&self, path: &str) -> Result<String, CloudError> {
        use base64::Engine as _;
        let url = self.url(path);
        let bytes = self.authorized(|http| http.get(&url).timeout(REQUEST_TIMEOUT)).await?;
        let kind = picture_type(&bytes).filter(|_| bytes.len() <= MAX_PICTURE_BYTES);
        let kind = kind.ok_or_else(|| CloudError::new(ErrorKind::Server, "not a picture the app can show"))?;
        Ok(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
    }

    /// Tries a few times. Not getting through costs the person nothing.
    pub async fn tell_news(&self, id: &str, event: &NewsEvent) -> Result<(), CloudError> {
        let url = self.url(&format!("/v1/news/{id}"));
        let body = event.body();
        let mut last = Ok(());
        for wait in TRIES {
            tokio::time::sleep(wait).await;
            let answer = self
                .authorized(|http| http.post(&url).header("content-type", "application/json").body(body.clone()).timeout(REQUEST_TIMEOUT))
                .await;
            match answer {
                Ok(_) => return Ok(()),
                // Its own answer, and it will not be another one in a minute.
                Err(error) if matches!(error.kind, ErrorKind::NotFound | ErrorKind::AuthExpired) => return Err(error),
                Err(error) => last = Err(error),
            }
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    struct Holder {
        plan: String,
        #[serde(default, deserialize_with = "readable")]
        news: Option<News>,
    }

    fn read(news: Value) -> Option<News> {
        let holder: Holder =
            serde_json::from_value(json!({ "news": news, "plan": "free" })).expect("the account is read whatever the news is");
        assert_eq!(holder.plan, "free");
        holder.news
    }

    fn question() -> Value {
        json!({
            "id": "abc-1", "kind": "question", "look": "clay", "over": null, "title": "Yozma *qanday*?", "body": "Bir\n\nikki", "picture": true,
            "buttons": [{ "id": "later", "label": "Keyin", "action": "close", "target": null }],
            "options": [{ "id": "1", "label": "Zör" }, { "id": "2", "label": "Yomon" }], "write": true, "later": { "field": 1 }
        })
    }

    #[test]
    fn a_question_is_read_whole_and_fields_of_a_later_version_do_not_matter() {
        let news = read(question()).unwrap();
        assert_eq!((news.kind, news.look, news.write, news.picture), (NewsKind::Question, NewsLook::Clay, true, true));
        assert_eq!(news.buttons[0].action, NewsAction::Close);
        assert_eq!(news.options.len(), 2);
    }

    #[test]
    fn the_least_there_can_be_is_enough() {
        let news = read(json!({ "id": "a", "kind": "news", "title": "Salom" })).unwrap();
        assert_eq!((news.look, news.body.as_str(), news.buttons.len()), (NewsLook::Green, "", 0));
        let unknown_look = read(json!({ "id": "a", "kind": "news", "title": "Salom", "look": { "night": true } })).unwrap();
        assert_eq!(unknown_look.look, NewsLook::Green);
    }

    #[test]
    fn a_button_may_open_the_bot_with_no_address_of_its_own() {
        let mut news = question();
        news["buttons"] = json!([{ "id": "a", "label": "Oç", "action": "telegram", "target": null }]);
        assert_eq!(read(news).unwrap().buttons[0].action, NewsAction::Telegram);
    }

    #[test]
    fn what_this_copy_cannot_show_is_passed_over_and_the_account_is_still_read() {
        assert_eq!(read(Value::Null), None);
        assert!(serde_json::from_value::<Holder>(json!({ "plan": "pro" })).unwrap().news.is_none());
        for (field, value) in [
            ("kind", json!("game")),
            ("id", json!("../me")),
            ("id", json!(7)),
            ("title", json!("  ")),
            ("title", json!("a".repeat(2_001))),
            ("body", json!(["a"])),
            ("buttons", json!([{ "id": "a", "label": "Oç", "action": "install", "target": "x" }])),
            ("buttons", json!([{ "id": "a", "label": "Oç", "action": "link", "target": "http://yozma.app" }])),
            ("buttons", json!([{ "id": "a", "label": "Oç", "action": "page" }])),
            ("options", json!([{ "id": "1" }])),
        ] {
            let mut wrong = question();
            wrong[field] = value.clone();
            assert_eq!(read(wrong), None, "{field}: {value}");
        }
        let mut nothing_to_answer = question();
        nothing_to_answer["options"] = json!([]);
        nothing_to_answer["write"] = json!(false);
        assert_eq!(read(nothing_to_answer), None);
        assert_eq!(read(json!("text")), None);
        assert_eq!(read(json!([1, 2])), None);
    }

    #[test]
    fn what_is_told_is_what_the_backend_expects() {
        let body = |event: NewsEvent| serde_json::from_str::<Value>(&event.body()).unwrap();
        assert_eq!(body(NewsEvent::Shown), json!({ "event": "shown" }));
        assert_eq!(body(NewsEvent::Done { choice: Some("a".into()), text: None }), json!({ "event": "done", "choice": "a" }));
        assert_eq!(
            body(NewsEvent::Done { choice: None, text: Some("Yaxşi".into()) }),
            json!({ "event": "done", "choice": null, "text": "Yaxşi" })
        );
    }

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(picture_type(b"\x89PNG\r\n\x1a\n123"), Some("image/png"));
        assert_eq!(picture_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(picture_type(b"RIFF\x01\x02\x03\x04WEBPVP8 "), Some("image/webp"));
        assert_eq!(picture_type(b"<svg xmlns="), None);
        assert_eq!(picture_type(b"RIFF"), None);
    }
}
