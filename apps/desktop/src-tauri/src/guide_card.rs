//! The steps of the Mac's permission, in a small window that stays over the system's settings: those
//! open right on top of the Hub and would hide the steps just when they are needed.

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "guide";
/// Six steps on macOS 27.3 and newer, one line on an older one.
const LIST: LogicalSize<f64> = LogicalSize { width: 380.0, height: 318.0 };
const SWITCH: LogicalSize<f64> = LogicalSize { width: 380.0, height: 128.0 };
const MARGIN: f64 = 12.0;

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
    let built = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("index.html".into()))
        .initialization_script("window.yozmaGuide = true;")
        .title("Yozma")
        .inner_size(size.width, size.height)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // The password is typed into the settings: the keyboard has to stay there.
        .focusable(false)
        .focused(false)
        .visible(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(error) => return log::error!("could not show the guide: {error}"),
    };
    // Bottom right, above the Dock. The settings open in the middle and are taller than wide.
    if let (Ok(Some(monitor)), Ok(outer)) = (window.primary_monitor(), window.outer_size()) {
        let (area, margin) = (monitor.work_area(), (MARGIN * monitor.scale_factor()) as i32);
        let from_end = |start: i32, length: u32, size: u32| start + length as i32 - size as i32 - margin;
        let _ = window.set_position(PhysicalPosition::new(
            from_end(area.position.x, area.size.width, outer.width),
            from_end(area.position.y, area.size.height, outer.height),
        ));
    }
    match window.show() {
        Ok(()) => log::info!("typing: the guide is shown"),
        Err(error) => log::error!("could not show the guide: {error}"),
    }
}
