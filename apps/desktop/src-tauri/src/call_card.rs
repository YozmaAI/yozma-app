//! A small card in the corner of the screen: a meeting is about to begin, a call has begun, shall
//! Kotib write it down, or it is over and written down. It never takes the keyboard from the call.

use crate::{MeetingToOpen, open_hub};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder};
use yozma_app::{App, CalendarNews, CallNews, MeetingError};

const LABEL: &str = "call";
const SIZE: LogicalSize<f64> = LogicalSize { width: 372.0, height: 72.0 };
const MARGIN: f64 = 8.0;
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
}

#[derive(Default)]
pub struct CallCard(Mutex<Option<Card>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallCardDto {
    /// `began`, `over` or `soon`.
    kind: &'static str,
    app: Option<String>,
    title: Option<String>,
    can_join: bool,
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
    let built = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("index.html".into()))
        .initialization_script("window.yozmaCallCard = true;")
        .title("Yozma Kotib")
        .inner_size(SIZE.width, SIZE.height)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Whoever is typing goes on typing: a click works, the keyboard stays where it is.
        .focusable(false)
        .focused(false)
        .visible(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(error) => return log::error!("could not show the call card: {error}"),
    };
    // Bottom right, above the taskbar or the Dock: out of the way of the call and of the bar.
    if let (Ok(Some(monitor)), Ok(size)) = (window.primary_monitor(), window.outer_size()) {
        let (area, margin) = (monitor.work_area(), (MARGIN * monitor.scale_factor()) as i32);
        let from_end = |start: i32, length: u32, size: u32| start + length as i32 - size as i32 - margin;
        let _ = window.set_position(PhysicalPosition::new(
            from_end(area.position.x, area.size.width, size.width),
            from_end(area.position.y, area.size.height, size.height),
        ));
    }
    if let Err(error) = window.show() {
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
    card.0.lock().unwrap().as_ref().map(|card| match card {
        Card::Began { app, title } => CallCardDto { kind: "began", app: Some(app.clone()), title: title.clone(), can_join: false },
        Card::Over { .. } => CallCardDto { kind: "over", app: None, title: None, can_join: false },
        Card::Soon { title, can_join, .. } => CallCardDto { kind: "soon", app: None, title: Some(title.clone()), can_join: *can_join },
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
        None => return Ok(()),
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
