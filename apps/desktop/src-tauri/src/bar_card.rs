//! A card that comes out of the bar: it stands where the bar does, in its colours, and the page unfolds
//! it from the bar's own size. The window itself is see-through and never takes the keyboard.

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use yozma_app::{App, Area};

/// Opens the window for a card of the given size. `mark` is the name the page knows it by.
pub fn open(handle: &AppHandle, label: &str, title: &str, mark: &str, card: LogicalSize<f64>) -> tauri::Result<WebviewWindow> {
    let app = handle.state::<App>();
    let window = WebviewWindowBuilder::new(handle, label, WebviewUrl::App("index.html".into()))
        .initialization_script(format!("window.{mark} = true; window.yozmaDock = \"{}\";", app.bar_edge()))
        .title(title)
        .inner_size(card.width, card.height)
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
    // On the screen the person is at, as the bar is.
    let here = window.cursor_position().ok().and_then(|at| window.monitor_from_point(at.x, at.y).ok().flatten());
    if let (Some(monitor), Ok(size)) = (here.or(window.primary_monitor()?), window.outer_size()) {
        let work = monitor.work_area();
        let area = Area {
            left: work.position.x,
            top: work.position.y,
            right: work.position.x + work.size.width as i32,
            bottom: work.position.y + work.size.height as i32,
        };
        let (x, y) = app.bar_spot(area, (size.width as i32, size.height as i32), monitor.scale_factor() as f32);
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    window.show()?;
    Ok(window)
}
