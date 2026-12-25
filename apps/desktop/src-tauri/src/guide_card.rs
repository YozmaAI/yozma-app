//! The steps of the Mac's permission, in a small window that stays over the system's settings: those
//! open right on top of the Hub and would hide the steps just when they are needed.

use crate::bar_card;
use tauri::{AppHandle, LogicalSize, Manager};

const LABEL: &str = "guide";
/// Six steps on macOS 27.3 and newer, side by side to stay low, and one line on an older one.
const LIST: LogicalSize<f64> = LogicalSize { width: 660.0, height: 206.0 };
const SWITCH: LogicalSize<f64> = LogicalSize { width: 548.0, height: 60.0 };

/// There is nothing to show on Windows, which asks for no such permission.
#[tauri::command]
pub fn guide_show(handle: AppHandle) {
    if cfg!(target_os = "macos") {
        let for_main = handle.clone();
        let _ = handle.run_on_main_thread(move || show(&for_main));
    }
}

#[tauri::command]
pub fn guide_hide(handle: AppHandle) {
    hide(&handle);
}

pub fn hide(handle: &AppHandle) {
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if let Some(window) = for_main.get_webview_window(LABEL) {
            let _ = window.destroy();
        }
    });
}

fn show(handle: &AppHandle) {
    if handle.get_webview_window(LABEL).is_some() {
        return;
    }
    let size = if yozma_win::system::gives_typing_app_by_app() { LIST } else { SWITCH };
    match bar_card::open(handle, LABEL, "Yozma", "yozmaGuide", size) {
        Ok(_) => log::info!("typing: the guide is shown"),
        Err(error) => log::error!("could not show the guide: {error}"),
    }
}
