//! Windows of Yozma's own that come up by themselves: a gift, news, a question. See-through, so that
//! the page draws its round corners, and never over what the person is busy with.

use crate::{kotib_shown, open_hub};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use yozma_app::App;

const SIZE: (f64, f64) = (912.0, 592.0);
/// Told to a Hub that already has the focus, which otherwise looks for a request when it gets it.
const PAGE_ASKED: &str = "page-asked";

/// The page of the Hub one of these windows asked for, until the Hub takes it.
#[derive(Default)]
pub struct PageRequest(Mutex<Option<String>>);

/// Not over the setup, a dictation or a meeting: the next time the account is read is soon enough.
pub fn may_come_up(handle: &AppHandle) -> bool {
    let app = handle.state::<App>();
    let set_up = app.store().hub_setting("onboarded").ok().flatten().is_some();
    set_up && app.mic_test().listening() == "no" && app.meetings().state().recording.is_none()
}

/// Safe from any thread. `mark` is what the page looks for on `window` to know which one it is, and
/// `failed` is told if there is no window after all.
pub fn show(handle: &AppHandle, label: &'static str, mark: &'static str, failed: fn(&AppHandle)) {
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        let built = WebviewWindowBuilder::new(&for_main, label, WebviewUrl::App("index.html".into()))
            .initialization_script(format!("window.{mark} = true;"))
            .title("Yozma")
            .inner_size(SIZE.0, SIZE.1)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .center()
            .always_on_top(true)
            // It comes up unasked: whoever is typing goes on typing where they were.
            .focused(false)
            .build();
        match built {
            // It came up over the rest; from here on any other window may cover it.
            Ok(window) => {
                let _ = window.set_always_on_top(false);
                log::info!("the window for the {label} is shown");
            }
            Err(error) => {
                log::error!("could not show the {label}: {error}");
                failed(&for_main);
            }
        }
    });
}

/// Closes it, and with `page` brings the Hub on that page. Call it off the main thread: a window made
/// while a page's own message is being answered stays empty.
pub fn close(handle: &AppHandle, label: &'static str, page: Option<String>) {
    let hub = page.is_some();
    *handle.state::<PageRequest>().0.lock().unwrap() = page;
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if let Some(window) = for_main.get_webview_window(label) {
            let _ = window.destroy();
        }
        if hub {
            open_hub(&for_main);
        }
    });
}

/// Brings the Hub on a page. One it does not know, or that is not open to this account, is just the Hub.
pub fn go_to(handle: &AppHandle, page: String) {
    let page = if page == "kotib" && !kotib_shown(handle) { String::new() } else { page };
    *handle.state::<PageRequest>().0.lock().unwrap() = Some(page);
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        open_hub(&for_main);
        let _ = for_main.emit(PAGE_ASKED, ());
    });
}

/// Once: the page the Hub goes to.
#[tauri::command]
pub fn take_page_request(request: State<'_, PageRequest>) -> Option<String> {
    request.0.lock().unwrap().take()
}
