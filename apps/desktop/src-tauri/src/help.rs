//! The help page: one conversation with the people behind Yozma. The page writes and reads; what waits
//! there comes with the account, and the bar says once that an answer is here.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};
use yozma_app::{Account, App, CloudError, ErrorKind, FaultKind, SupportMessage, SupportPicture, flags};
use yozma_core::ports::Notice;

/// Told to the Hub when the number of unseen answers changed.
const CHANGED: &str = "support-changed";
/// How many answers the bar has already spoken of, so that a restart does not say it again.
const TOLD: &str = "support_told";
/// As many as the backend takes.
const LONGEST: usize = 4_000;
const LARGEST_PICTURE: usize = 400 * 1024;

#[derive(Default)]
pub struct Help {
    unread: AtomicU32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HelpState {
    /// The page is there at all: the backend can close it.
    open: bool,
    unread: u32,
}

/// On the network's threads, each time the backend describes the account.
pub fn tell(handle: &AppHandle, account: &Account) {
    let unread = account.support.unread;
    if handle.state::<Help>().unread.swap(unread, Ordering::SeqCst) != unread {
        let _ = handle.emit(CHANGED, ());
    }
    let app = handle.state::<App>();
    let told = app.store().hub_setting(TOLD).ok().flatten().and_then(|told| told.parse().ok()).unwrap_or(0);
    if unread == told {
        return;
    }
    let _ = app.store().set_setting(TOLD, &unread.to_string());
    if unread > told && app.flags().allows(flags::SUPPORT) {
        app.announce(Notice::Answered);
    }
}

fn reason(error: &CloudError) -> &'static str {
    match error.kind {
        ErrorKind::Offline => "offline",
        ErrorKind::RateLimited => "too_many",
        ErrorKind::AuthExpired => "signed_out",
        _ => "failed",
    }
}

#[tauri::command]
pub fn help_state(app: State<'_, App>, help: State<'_, Help>) -> HelpState {
    HelpState { open: app.cloud().is_some() && app.flags().allows(flags::SUPPORT), unread: help.unread.load(Ordering::SeqCst) }
}

/// The version, the system and what went wrong last, for the person to read before it goes anywhere.
#[tauri::command(async)]
pub fn help_details(app: State<'_, App>) -> String {
    app.support_details()
}

#[tauri::command]
pub async fn help_messages(app: State<'_, App>) -> Result<Vec<SupportMessage>, &'static str> {
    app.cloud().ok_or("signed_out")?.support().await.map_err(|error| reason(&error))
}

/// They were on the screen.
#[tauri::command]
pub async fn help_seen(handle: AppHandle, app: State<'_, App>) -> Result<(), &'static str> {
    app.cloud().ok_or("signed_out")?.support_seen().await.map_err(|error| reason(&error))?;
    let _ = app.store().set_setting(TOLD, "0");
    if handle.state::<Help>().unread.swap(0, Ordering::SeqCst) != 0 {
        let _ = handle.emit(CHANGED, ());
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct HelpPicture {
    kind: String,
    base64: String,
}

/// Fails with offline, too_many, too_large, signed_out or failed.
#[tauri::command]
pub async fn help_write(app: State<'_, App>, text: String, details: bool, picture: Option<HelpPicture>) -> Result<(), &'static str> {
    let text: String = text.trim().chars().take(LONGEST).collect();
    if text.is_empty() {
        return Err("failed");
    }
    let picture = picture.map(|picture| SupportPicture { kind: picture.kind, base64: picture.base64 });
    if picture.as_ref().is_some_and(|picture| picture.base64.len() / 4 * 3 > LARGEST_PICTURE) {
        return Err("too_large");
    }
    let details = details.then(|| app.support_details());
    app.cloud().ok_or("signed_out")?.write_to_support(text, details, picture).await.map_err(|error| reason(&error))
}

#[tauri::command]
pub async fn help_picture(app: State<'_, App>, id: String) -> Result<String, &'static str> {
    if !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
        return Err("failed");
    }
    app.cloud().ok_or("signed_out")?.support_picture(id).await.map_err(|error| reason(&error))
}

/// A page of the Hub broke. Only the script's own place comes, and is cleaned once more on the way.
#[tauri::command]
pub fn page_failed(app: State<'_, App>, place: String) {
    log::warn!("a page failed at {place}");
    app.note_fault(FaultKind::Page, &place);
}
