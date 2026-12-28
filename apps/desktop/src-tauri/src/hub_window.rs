//! How large the Hub opens: most of the screen it is on, or as the person left it.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use yozma_app::App;

/// Logical pixels, width and height.
type Size = (f64, f64);

/// The pages are drawn for this much, and a small screen has no more to give.
const LEAST: Size = (1024.0, 644.0);
/// On a large screen a wider page would only be emptier.
const MOST: Size = (1440.0, 920.0);
/// Nobody can make the window smaller than this.
pub const SMALLEST: Size = (760.0, 540.0);

const KEPT: &str = "hub_size";
const MAXIMIZED: &str = "max";
/// Rounding between physical and logical pixels is not somebody changing the size.
const SAME: f64 = 3.0;

/// The size this Hub opened with, to tell whether the person changed it.
static OPENED: Mutex<Option<Size>> = Mutex::new(None);

pub struct Opening {
    pub size: Size,
    pub maximized: bool,
}

fn size_for(work: Option<Size>, kept: Option<&str>) -> Size {
    let Some(work) = work else { return LEAST };
    let fits = |size: Size| (size.0.min(work.0).max(SMALLEST.0), size.1.min(work.1).max(SMALLEST.1));
    if let Some(size) = kept.and_then(parse) {
        return fits(size);
    }
    fits(((work.0 * 0.88).clamp(LEAST.0, MOST.0), (work.1 * 0.92).clamp(LEAST.1, MOST.1)))
}

fn parse(kept: &str) -> Option<Size> {
    let (width, height) = kept.split_once('x')?;
    let size = (width.parse::<f64>().ok()?, height.parse::<f64>().ok()?);
    (size.0.is_finite() && size.1.is_finite() && size.0 >= 1.0 && size.1 >= 1.0).then_some(size)
}

fn same(one: Size, other: Size) -> bool {
    (one.0 - other.0).abs() <= SAME && (one.1 - other.1).abs() <= SAME
}

pub fn opening(handle: &AppHandle) -> Opening {
    let work = handle.primary_monitor().ok().flatten().map(|monitor| {
        let (area, scale) = (monitor.work_area().size, monitor.scale_factor());
        (f64::from(area.width) / scale, f64::from(area.height) / scale)
    });
    let kept = handle.state::<App>().store().hub_setting(KEPT).ok().flatten();
    let size = size_for(work, kept.as_deref());
    *OPENED.lock().unwrap() = Some(size);
    Opening { size, maximized: kept.as_deref() == Some(MAXIMIZED) }
}

/// The Hub is being closed: a size the person chose is the one it opens with next time.
pub fn closing(handle: &AppHandle) {
    let Some(window) = handle.get_webview_window(crate::HUB_LABEL) else { return };
    if window.is_fullscreen().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let kept = if window.is_maximized().unwrap_or(false) {
        MAXIMIZED.to_string()
    } else {
        let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
        let size = (f64::from(size.width) / scale, f64::from(size.height) / scale);
        if OPENED.lock().unwrap().is_some_and(|opened| same(opened, size)) {
            return;
        }
        format!("{:.0}x{:.0}", size.0, size.1)
    };
    if let Err(error) = handle.state::<App>().store().set_setting(KEPT, &kept) {
        log::warn!("could not keep the window's size: {error}");
    }
}

/// How often looking at the Hub asks the backend how the account stands.
const ASK_AGAIN: Duration = Duration::from_secs(60);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whoever comes to the Hub may be looking for what was just given to them, Kotib or a plan, and the
/// account is otherwise read only every quarter of an hour.
pub fn looked_at(handle: &AppHandle) {
    {
        let mut asked = ASKED.lock().unwrap();
        if asked.is_some_and(|at| at.elapsed() < ASK_AGAIN) {
            return;
        }
        *asked = Some(Instant::now());
    }
    let handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(link) = handle.state::<App>().cloud()
            && link.is_signed_in()
        {
            // A meeting recorded at work is wanted at home as soon as the window is looked at.
            link.look_for_news();
            if let Err(error) = link.account().await {
                log::warn!("could not read the profile for the Hub: {error}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_takes_most_of_the_screen_and_never_more_than_there_is() {
        // A 13-inch MacBook, less its menu bar and Dock.
        let (width, height) = size_for(Some((1470.0, 860.0)), None);
        assert!((1290.0..1300.0).contains(&width) && (785.0..800.0).contains(&height), "{width}x{height}");
        // A small Windows laptop still gets a whole window.
        assert_eq!(size_for(Some((1093.0, 574.0)), None), (1024.0, 574.0));
        // On a large screen it stops growing.
        assert_eq!(size_for(Some((3840.0, 2100.0)), None), MOST);
        assert_eq!(size_for(None, Some("1200x800")), LEAST, "with no screen to ask there is nothing to fit");
    }

    #[test]
    fn a_size_somebody_chose_stays_theirs_and_comes_back_onto_a_smaller_screen() {
        assert_eq!(size_for(Some((1920.0, 1040.0)), Some("900x600")), (900.0, 600.0));
        assert_eq!(size_for(Some((1280.0, 700.0)), Some("1800x1000")), (1280.0, 700.0));
        assert_eq!(size_for(Some((1920.0, 1040.0)), Some("10x10")), SMALLEST);
        for broken in ["", "max", "wide", "900", "NaNx600", "-5x600"] {
            assert_eq!(size_for(Some((3840.0, 2100.0)), Some(broken)), MOST, "{broken}");
        }
        assert!(same((1294.0, 791.0), (1293.6, 792.0)) && !same((1294.0, 791.0), (1200.0, 791.0)));
    }
}
