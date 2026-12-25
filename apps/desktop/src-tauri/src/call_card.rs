//! A small card that comes out of the bar: a meeting is about to begin, a call has begun, shall
//! Kotib write it down, or it is over and written down. It never takes the keyboard from the call.

use crate::{MeetingToOpen, bar_card, open_hub};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, LogicalSize, Manager, State};
use yozma_app::{App, CalendarNews, CallNews, MeetingError};

const LABEL: &str = "call";
const SIZE: LogicalSize<f64> = LogicalSize { width: 440.0, height: 60.0 };
/// On unless someone turns it off on the Kotib page.
pub const SETTING: &str = "kotib_detect";

#[derive(Debug, Clone)]
enum Card {
    /// `title` is what the calendar calls it, if it knows.
    Began {
        app: String,
        title: Option<String>,
    },
    Over {
        meeting: i64,
    },
    /// A meeting of the calendar, by its id there.
    Soon {
        event: String,
        title: String,
        can_join: bool,
    },
    /// Begun with the keys: the others are still to be told.
    Started,
    Failed(MeetingError),
}

#[derive(Default)]
pub struct CallCard(Mutex<Option<Card>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallCardDto {
    /// `began`, `over`, `soon`, `started` or `failed`.
    kind: &'static str,
    app: Option<String>,
    title: Option<String>,
    can_join: bool,
    /// Why it did not begin, as `meeting_start` says it.
    problem: Option<&'static str>,
}

/// Alt+Shift+K: begins a meeting, or ends the one going on.
pub fn toggle(handle: &AppHandle) {
    let handle = handle.clone();
    // Opening the devices can take a second, and the keyboard does not wait.
    let spawned = std::thread::Builder::new().name("yozma-meeting-key".into()).spawn(move || {
        let meetings = handle.state::<App>().meetings().clone();
        let card = match meetings.state().recording {
            Some(meeting) => {
                meetings.stop();
                Card::Over { meeting }
            }
            None => meetings.start().map_or_else(Card::Failed, |_| Card::Started),
        };
        put(&handle, card);
    });
    if let Err(error) = spawned {
        log::error!("meeting: no thread for the keys: {error}");
    }
}

/// On the watching thread.
pub fn tell(handle: &AppHandle, news: CallNews) {
    let shown = handle.state::<CallCard>();
    let card = match news {
        CallNews::Began(app) => {
            let core = handle.state::<App>();
            if core.store().hub_setting(SETTING).ok().flatten().as_deref() == Some("off") {
                return;
            }
            let title = core.calendars().now().map(|event| event.title).filter(|title| !title.is_empty());
            Card::Began { app: app.name, title }
        }
        CallNews::Over(meeting) => Card::Over { meeting },
        CallNews::Gone => {
            // What is over stays until it is read.
            if matches!(*shown.0.lock().unwrap(), Some(Card::Began { .. })) {
                hide(handle);
            }
            return;
        }
    };
    put(handle, card);
}

/// On the calendar's thread.
pub fn tell_of_meeting(handle: &AppHandle, news: CalendarNews) {
    let shown = handle.state::<CallCard>();
    match news {
        CalendarNews::Soon(event) => {
            // A call that has begun is asked about first: it may be this very meeting.
            if shown.0.lock().unwrap().as_ref().is_none_or(|card| matches!(card, Card::Soon { .. })) {
                put(handle, Card::Soon { can_join: event.join_url.is_some(), event: event.id, title: event.title });
            }
        }
        CalendarNews::Passed => {
            if matches!(*shown.0.lock().unwrap(), Some(Card::Soon { .. })) {
                hide(handle);
            }
        }
        CalendarNews::Changed => {}
    }
}

fn put(handle: &AppHandle, card: Card) {
    *handle.state::<CallCard>().0.lock().unwrap() = Some(card);
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || show(&for_main));
}

fn show(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(LABEL) {
        // The page asks again what to say.
        let _ = window.eval("location.reload()");
        return;
    }
    if let Err(error) = bar_card::open(handle, LABEL, "Yozma Kotib", "yozmaCallCard", SIZE) {
        log::error!("could not show the call card: {error}");
    }
}

fn hide(handle: &AppHandle) {
    *handle.state::<CallCard>().0.lock().unwrap() = None;
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if let Some(window) = for_main.get_webview_window(LABEL) {
            let _ = window.destroy();
        }
    });
}

#[tauri::command]
pub fn call_card(card: State<'_, CallCard>) -> Option<CallCardDto> {
    let plain = |kind| CallCardDto { kind, app: None, title: None, can_join: false, problem: None };
    card.0.lock().unwrap().as_ref().map(|card| match card {
        Card::Began { app, title } => CallCardDto { app: Some(app.clone()), title: title.clone(), ..plain("began") },
        Card::Over { .. } => plain("over"),
        Card::Soon { title, can_join, .. } => CallCardDto { title: Some(title.clone()), can_join: *can_join, ..plain("soon") },
        Card::Started => plain("started"),
        Card::Failed(error) => CallCardDto { problem: Some(error.as_str()), ..plain("failed") },
    })
}

/// Records the call, opens what was written down, or opens the meeting's link. Fails as
/// `meeting_start` does.
#[tauri::command(async)]
pub fn call_card_accept(handle: AppHandle, app: State<'_, App>, card: State<'_, CallCard>) -> Result<(), &'static str> {
    let said = card.0.lock().unwrap().clone();
    let id = match said {
        Some(Card::Began { .. }) => app.meetings().start().map_err(MeetingError::as_str)?,
        Some(Card::Over { meeting }) => meeting,
        Some(Card::Soon { event, .. }) => {
            if let Some(url) = app.calendars().join_url(&event) {
                yozma_win::system::open_uri(&url);
            }
            hide(&handle);
            return Ok(());
        }
        // Nothing to open: the page does by itself what these have to do.
        Some(Card::Started | Card::Failed(_)) | None => return Ok(()),
    };
    handle.state::<MeetingToOpen>().0.set(id);
    hide(&handle);
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || open_hub(&for_main));
    Ok(())
}

#[tauri::command]
pub fn call_card_close(handle: AppHandle) {
    hide(&handle);
}

/// The meeting the card asked for, once: the Hub opens it.
#[tauri::command]
pub fn take_opened_meeting(opened: State<'_, MeetingToOpen>) -> Option<i64> {
    opened.0.take()
}
