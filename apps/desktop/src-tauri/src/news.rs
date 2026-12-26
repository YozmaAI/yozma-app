//! News and questions from Yozma, in a window that comes up by itself. What it says and what its
//! buttons do come from the backend, so a new one needs no new version. The page only names a button:
//! where that leads is decided here.

use crate::{gift, kotib_shown, popup};
use std::collections::HashSet;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use yozma_app::{Account, App, News, NewsAction, NewsEvent};

pub const LABEL: &str = "news";
/// As many as the backend takes.
const MAX_TEXT: usize = 500;

#[derive(Default)]
pub struct Desk {
    /// The one in the window.
    now: Mutex<Option<Showing>>,
    /// Those that came up since Yozma started: closed is closed, even if the backend has not heard yet.
    seen: Mutex<HashSet<String>>,
}

struct Showing {
    news: News,
    /// The backend has been told how it ended.
    told: bool,
}

/// On the network's threads, each time the backend describes the account.
pub fn tell(handle: &AppHandle, account: &Account) {
    let Some(news) = &account.news else { return };
    let desk = handle.state::<Desk>();
    // One window at a time, and the gift before the news.
    if gift::comes_first(handle, account) || !popup::may_come_up(handle) {
        return;
    }
    let mut now = desk.now.lock().unwrap();
    if now.is_some() || !desk.seen.lock().unwrap().insert(news.id.clone()) {
        return;
    }
    *now = Some(Showing { news: news.clone(), told: false });
    drop(now);
    popup::show(handle, LABEL, "yozmaNews", |handle| *handle.state::<Desk>().now.lock().unwrap() = None);
}

/// From the moment it was decided, before the window itself is there.
pub fn on_screen(handle: &AppHandle) -> bool {
    handle.state::<Desk>().now.lock().unwrap().is_some()
}

fn say(app: &App, id: &str, event: NewsEvent) {
    if let Some(link) = app.cloud() {
        link.tell_news(id.to_string(), event);
    }
}

/// Only what was offered counts as an answer, and only the first one.
fn end(showing: &mut Showing, choice: Option<String>, text: Option<&str>) -> Option<NewsEvent> {
    if std::mem::replace(&mut showing.told, true) {
        return None;
    }
    let news = &showing.news;
    let offered =
        |id: &String| id == "close" || news.buttons.iter().any(|one| one.id == *id) || news.options.iter().any(|one| one.id == *id);
    let text = text.map(str::trim).filter(|text| news.write && !text.is_empty());
    Some(NewsEvent::Done { choice: choice.filter(offered), text: text.map(|text| text.chars().take(MAX_TEXT).collect()) })
}

#[tauri::command]
pub fn news_card(desk: State<'_, Desk>) -> Option<News> {
    desk.now.lock().unwrap().as_ref().map(|showing| showing.news.clone())
}

/// A `data:` address. Fails when there is none, and the page then draws something of its own.
#[tauri::command]
pub async fn news_picture(app: State<'_, App>, desk: State<'_, Desk>) -> Result<String, String> {
    let id = desk.now.lock().unwrap().as_ref().filter(|showing| showing.news.picture).map(|showing| showing.news.id.clone());
    let id = id.ok_or("no picture")?;
    app.cloud().ok_or("no backend")?.news_picture(id).await.map_err(|error| error.to_string())
}

/// The page has drawn it.
#[tauri::command]
pub fn news_shown(app: State<'_, App>, desk: State<'_, Desk>) {
    if let Some(showing) = desk.now.lock().unwrap().as_ref() {
        say(&app, &showing.news.id, NewsEvent::Shown);
    }
}

/// A question's answer. The window stays, to say thank you.
#[tauri::command]
pub fn news_answer(app: State<'_, App>, desk: State<'_, Desk>, choice: Option<String>, text: Option<String>) {
    if let Some(showing) = desk.now.lock().unwrap().as_mut()
        && let Some(event) = end(showing, choice, text.as_deref())
    {
        say(&app, &showing.news.id, event);
    }
}

/// Closes the window. `button` is the one pressed: what it leads to opens. Off the main thread, see
/// `popup::close`.
#[tauri::command(async)]
pub fn news_close(handle: AppHandle, app: State<'_, App>, desk: State<'_, Desk>, button: Option<String>) {
    let mut page = None;
    if let Some(showing) = desk.now.lock().unwrap().as_mut() {
        if let Some(pressed) = showing.news.buttons.iter().find(|one| Some(&one.id) == button.as_ref()) {
            match (pressed.action, pressed.target.as_deref()) {
                (NewsAction::Page, Some(target)) => page = Some(target.to_string()),
                (NewsAction::Link, Some(target)) if is_safe_link(target) => yozma_win::system::open_uri(target),
                (NewsAction::Telegram, _) => {
                    if let Some(link) = app.cloud() {
                        link.open_telegram();
                    }
                }
                _ => {}
            }
        }
        if let Some(event) = end(showing, Some(button.unwrap_or_else(|| "close".into())), None) {
            say(&app, &showing.news.id, event);
        }
    }
    // Kotib has no page for those it is not open to: the Hub alone, then.
    let page = page.map(|name| if name == "kotib" && !kotib_shown(&handle) { String::new() } else { name });
    popup::close(&handle, LABEL, page);
}

/// The backend's word is not enough for the browser: a page of the web, by its full address.
fn is_safe_link(target: &str) -> bool {
    tauri::Url::parse(target).is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some() && url.username().is_empty())
}

/// The window is gone, however that came about.
pub fn gone(handle: &AppHandle) {
    let Some(mut showing) = handle.state::<Desk>().now.lock().unwrap().take() else { return };
    if let Some(event) = end(&mut showing, Some("close".into()), None) {
        say(&handle.state::<App>(), &showing.news.id, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_app::{NewsButton, NewsKind, NewsLook, NewsOption};

    fn showing(write: bool) -> Showing {
        let news = News {
            id: "n".into(),
            kind: NewsKind::Question,
            look: NewsLook::Green,
            over: None,
            title: "?".into(),
            body: String::new(),
            picture: false,
            buttons: vec![NewsButton { id: "later".into(), label: "Keyin".into(), action: NewsAction::Close, target: None }],
            options: vec![NewsOption { id: "1".into(), label: "Ha".into() }, NewsOption { id: "2".into(), label: "Yöq".into() }],
            write,
        };
        Showing { news, told: false }
    }

    fn done(choice: Option<&str>, text: Option<&str>) -> Option<NewsEvent> {
        Some(NewsEvent::Done { choice: choice.map(String::from), text: text.map(String::from) })
    }

    #[test]
    fn it_ends_once() {
        let mut question = showing(false);
        assert_eq!(end(&mut question, Some("2".into()), None), done(Some("2"), None));
        assert_eq!(end(&mut question, Some("close".into()), None), None, "closing it after an answer changes nothing");
    }

    #[test]
    fn only_what_was_offered_is_an_answer() {
        assert_eq!(end(&mut showing(false), Some("later".into()), None), done(Some("later"), None));
        assert_eq!(end(&mut showing(false), Some("9".into()), Some("matn")), done(None, None), "nobody asked for words");
        assert_eq!(end(&mut showing(true), None, Some("  matn ")), done(None, Some("matn")));
        assert_eq!(end(&mut showing(true), Some("1".into()), Some("  ")), done(Some("1"), None));
        let long = "ş".repeat(600);
        assert_eq!(end(&mut showing(true), None, Some(&long)), done(None, Some(&"ş".repeat(500))));
    }

    #[test]
    fn the_browser_gets_only_pages_of_the_web() {
        assert!(is_safe_link("https://yozma.app/changelog/"));
        for link in ["http://yozma.app", "file:///C:/Windows", "https://", "https://bank.uz@evil.example/", "yozma://hub", "https:"] {
            assert!(!is_safe_link(link), "{link}");
        }
    }
}
