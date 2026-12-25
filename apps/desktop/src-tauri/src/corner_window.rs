//! A small window in the corner of the screen that looks like the bar: a dark green card with round
//! corners. The window itself is see-through, and the page draws the card inside it.

use tauri::{AppHandle, LogicalSize, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// What the page leaves free around the card for its shadow. Must match `.corner-card` in styles.css.
const ROOM: f64 = 14.0;

/// Opens the window for a card of the given size. `mark` is the name the page knows it by.
pub fn open(handle: &AppHandle, label: &str, title: &str, mark: &str, card: LogicalSize<f64>) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(handle, label, WebviewUrl::App("index.html".into()))
        .initialization_script(format!("window.{mark} = true;"))
        .title(title)
        .inner_size(card.width + 2.0 * ROOM, card.height + 2.0 * ROOM)
        .decorations(false)
        .transparent(true)
        // The system's own shadow would draw the square of the window around the round card.
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Whoever is typing goes on typing: a click works, the keyboard stays where it is.
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    // Bottom right, above the taskbar or the Dock: out of the way of the bar and of what is in the middle.
    if let (Ok(Some(monitor)), Ok(size)) = (window.primary_monitor(), window.outer_size()) {
        let area = monitor.work_area();
        let from_end = |start: i32, length: u32, size: u32| start + length as i32 - size as i32;
        let _ = window.set_position(PhysicalPosition::new(
            from_end(area.position.x, area.size.width, size.width),
            from_end(area.position.y, area.size.height, size.height),
        ));
    }
    window.show()?;
    Ok(window)
}
