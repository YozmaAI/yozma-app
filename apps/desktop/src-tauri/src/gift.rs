//! A gift from Yozma: a paid plan for this person, in a window that comes up by itself. The plan
//! begins when the gift is opened there. Closed unopened, it comes up again at the next start.

use crate::{describe, open_hub, save_to_downloads};
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use yozma_app::{Account, App};

const LABEL: &str = "gift";
const SIZE: (f64, f64) = (912.0, 592.0);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GiftDto {
    /// As the account has it. It may be a company's.
    name: Option<String>,
    plan: String,
    days: u32,
    /// Said so far, on every device.
    words: u64,
    /// Kotib is open to this account: the gift is also the news of it.
    kotib: bool,
}

#[derive(Default)]
pub struct Gift {
    waiting: Mutex<Option<GiftDto>>,
    /// At most once each time Yozma runs.
    shown: AtomicBool,
    /// The Hub was asked to open on Kotib's page.
    kotib_wanted: AtomicBool,
}

/// On the network's threads, each time the backend describes the account.
pub fn tell(handle: &AppHandle, account: &Account) {
    let Some(gift) = &account.gift else { return };
    let (state, app) = (handle.state::<Gift>(), handle.state::<App>());
    // Not over the setup, a dictation or a meeting: the next time the account is read is soon enough.
    let set_up = app.store().hub_setting("onboarded").ok().flatten().is_some();
    let busy = app.mic_test().listening() != "no" || app.meetings().state().recording.is_some();
    if !set_up || busy || state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    *state.waiting.lock().unwrap() = Some(GiftDto {
        name: account.display_name.clone(),
        plan: gift.plan.clone(),
        days: gift.days,
        words: gift.words,
        kotib: account.kotib_open,
    });
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || show(&for_main));
}

fn show(handle: &AppHandle) {
    let built = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("index.html".into()))
        .initialization_script("window.yozmaGift = true;")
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
            log::info!("the gift is shown");
        }
        Err(error) => log::error!("could not show the gift: {error}"),
    }
}

#[tauri::command]
pub fn gift_card(gift: State<'_, Gift>) -> Option<GiftDto> {
    gift.waiting.lock().unwrap().clone()
}

/// The plan begins. Answers until when, in milliseconds since the epoch.
#[tauri::command]
pub async fn gift_open(app: State<'_, App>) -> Result<Option<u64>, String> {
    let link = app.cloud().ok_or("no backend")?;
    let account = link.open_gift().await.map_err(describe)?;
    Ok(account.plan_until)
}

/// Off the main thread: a window made while the page's own message is being answered stays empty.
#[tauri::command(async)]
pub fn gift_close(handle: AppHandle, gift: State<'_, Gift>, kotib: bool) {
    gift.kotib_wanted.store(kotib, Ordering::SeqCst);
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if let Some(window) = for_main.get_webview_window(LABEL) {
            let _ = window.destroy();
        }
        if kotib {
            open_hub(&for_main);
        }
    });
}

/// Once: the Hub goes to Kotib's page.
#[tauri::command]
pub fn take_kotib_request(gift: State<'_, Gift>) -> bool {
    gift.kotib_wanted.swap(false, Ordering::SeqCst)
}

/// The card's picture into Downloads, and where it went.
#[tauri::command]
pub fn gift_save(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err("no picture".to_string()) };
    save_to_downloads("Yozma", "png", png)
}
