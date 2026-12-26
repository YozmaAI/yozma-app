//! A gift from Yozma: a paid plan for this person, in a window that comes up by itself. The plan
//! begins when the gift is opened there. Closed unopened, it comes up again at the next start.

use crate::{describe, news, popup, save_to_downloads};
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, State};
use yozma_app::{Account, App};

pub const LABEL: &str = "gift";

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
}

/// On the network's threads, each time the backend describes the account.
pub fn tell(handle: &AppHandle, account: &Account) {
    let Some(gift) = &account.gift else { return };
    let state = handle.state::<Gift>();
    if news::on_screen(handle) || !popup::may_come_up(handle) || state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    *state.waiting.lock().unwrap() = Some(GiftDto {
        name: account.display_name.clone(),
        plan: gift.plan.clone(),
        days: gift.days,
        words: gift.words,
        kotib: account.kotib_open,
    });
    popup::show(handle, LABEL, "yozmaGift", gone);
}

/// Whether other news waits: the gift is on the screen, or has not had its turn yet.
pub fn comes_first(handle: &AppHandle, account: &Account) -> bool {
    let state = handle.state::<Gift>();
    let on_screen = state.waiting.lock().unwrap().is_some();
    on_screen || (account.gift.is_some() && !state.shown.load(Ordering::SeqCst))
}

/// The window is gone, however that came about.
pub fn gone(handle: &AppHandle) {
    *handle.state::<Gift>().waiting.lock().unwrap() = None;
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

/// With `kotib` the Hub opens on Kotib's page. Off the main thread, see `popup::close`.
#[tauri::command(async)]
pub fn gift_close(handle: AppHandle, kotib: bool) {
    popup::close(&handle, LABEL, kotib.then(|| "kotib".into()));
}

/// The card's picture into Downloads, and where it went.
#[tauri::command]
pub fn gift_save(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err("no picture".to_string()) };
    save_to_downloads("Yozma", "png", png)
}
