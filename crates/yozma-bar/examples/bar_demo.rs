//! Walks the bar through every view so it can be looked at and checked for focus theft.
//!
//!     bar_demo [seconds per view] [locale] [only,these,views]
//!     bar_demo --files <folder> [locale]
//!
//! Prints the foreground process after each step: it must never change because of the bar. With
//! `--files` nothing appears on screen: each view is drawn into a .bmp over a mid-grey backdrop.

#[cfg(windows)]
fn views() -> Vec<(&'static str, yozma_core::ports::BarView)> {
    use yozma_core::ports::{BarView, Notice, ShortText};
    use yozma_core::{Assistant, ErrorCode, Turn};
    let telling = |text: &str, asks| BarView::Telling { to: Assistant::Claude, text: ShortText::new(text), asks };
    let long = "Testlarni yurit, yiqilganlarini birma-bir tuzat, keyin nima özgarganini menga qisqa qilib yozib ber va kommit qil";
    vec![
        ("idle", BarView::Idle),
        ("listening", BarView::Listening { hands_free: false, warning: None }),
        ("hands-free", BarView::Listening { hands_free: true, warning: None }),
        ("silent mic", BarView::Listening { hands_free: false, warning: Some(ErrorCode::MicSilent) }),
        ("processing", BarView::Processing),
        ("inserted", BarView::Inserted { can_restore_original: true }),
        ("cancelled", BarView::Cancelled),
        ("password", BarView::TextReady { code: ErrorCode::TargetPassword }),
        ("offline", BarView::Failed { code: ErrorCode::NetOffline, can_retry: true }),
        ("mic denied", BarView::Failed { code: ErrorCode::MicDeniedDesktop, can_retry: false }),
        ("notice", BarView::Notice(Notice::Busy)),
        ("telling", telling("Testlarni yurit, yiqilganini tuzat", false)),
        ("telling long", telling(long, false)),
        ("telling asks", telling("Ha", true)),
        ("told", BarView::Notice(Notice::Told(Assistant::Claude))),
        ("finished", BarView::Notice(Notice::Turned(Assistant::Claude, Turn::Finished))),
        ("waits", BarView::Notice(Notice::Turned(Assistant::Claude, Turn::Asks))),
        ("failed", BarView::Notice(Notice::Turned(Assistant::Codex, Turn::Failed))),
        ("no assistant", BarView::Notice(Notice::NoAssistant)),
        ("assistant asks", BarView::TextReady { code: ErrorCode::AssistantAsks }),
        ("idle again", BarView::Idle),
    ]
}

/// A plain 32-bit BMP, composited over grey so that transparency shows what is really opaque.
#[cfg(windows)]
fn write_bmp(path: &std::path::Path, preview: &yozma_bar::Preview) {
    const BACKDROP: f32 = 170.0;
    let (width, height) = (preview.width as usize, preview.height as usize);
    let mut file = Vec::with_capacity(54 + preview.bgra.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(54 + preview.bgra.len() as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&(width as i32).to_le_bytes());
    file.extend_from_slice(&(height as i32).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&32u16.to_le_bytes());
    file.extend_from_slice(&[0; 24]);
    for row in (0..height).rev() {
        let (pixels, _) = preview.bgra[row * width * 4..(row + 1) * width * 4].as_chunks::<4>();
        for pixel in pixels {
            // Premultiplied by what drew it.
            let rest = 1.0 - f32::from(pixel[3]) / 255.0;
            for channel in &pixel[..3] {
                file.push((f32::from(*channel) + BACKDROP * rest).min(255.0) as u8);
            }
            file.push(255);
        }
    }
    std::fs::write(path, file).expect("writing the picture");
}

#[cfg(windows)]
fn main() {
    use std::time::Duration;
    use yozma_bar::{Bar, render_preview};
    use yozma_core::Locale;
    use yozma_core::ports::{BarSink, BarView};

    let mut args = std::env::args().skip(1);
    let first = args.next();

    if first.as_deref() == Some("--files") {
        let folder = std::path::PathBuf::from(args.next().expect("a folder"));
        let locale = args.next().as_deref().and_then(Locale::parse).unwrap_or_default();
        std::fs::create_dir_all(&folder).expect("making the folder");
        for (name, view) in views() {
            let preview = render_preview(view, locale, 0.7, false, false, None).expect("drawing");
            write_bmp(&folder.join(format!("{}.bmp", name.replace(' ', "-"))), &preview);
        }
        let hover = render_preview(BarView::Idle, locale, 0.0, true, false, None).expect("drawing");
        write_bmp(&folder.join("idle-hover.bmp"), &hover);
        for (name, seconds, hovered) in [("meeting", 754, false), ("meeting-hover", 754, true), ("meeting-long", 3_723, false)] {
            let clock = render_preview(BarView::Idle, locale, 0.0, hovered, false, Some(seconds)).expect("drawing");
            write_bmp(&folder.join(format!("{name}.bmp")), &clock);
        }
        let silent =
            render_preview(BarView::Listening { hands_free: true, warning: None }, locale, 0.0, false, false, None).expect("drawing");
        write_bmp(&folder.join("hands-free-silent.bmp"), &silent);
        return;
    }

    let seconds: u64 = first.and_then(|value| value.parse().ok()).unwrap_or(3);
    let locale = args.next().as_deref().and_then(Locale::parse).unwrap_or_default();

    let bar = Bar::start(|action| println!("clicked: {action:?}"), |x| println!("moved: {x}")).expect("starting the bar");
    bar.set_locale(locale);

    let only = args.next().unwrap_or_default();
    for (name, view) in views() {
        if !only.is_empty() && !only.split(',').any(|wanted| wanted == name) {
            continue;
        }
        bar.show(view);
        if matches!(view, BarView::Listening { warning: None, .. }) {
            let frames = seconds * 10;
            for frame in 0..frames {
                bar.level(((frame as f32 * 0.7).sin().abs() * 0.8) + 0.1);
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            std::thread::sleep(Duration::from_secs(seconds));
        }
        let foreground = yozma_win::target::foreground_window().map(|window| window.process_name).unwrap_or_default();
        println!("{name}: foreground = {foreground}");
    }
}

#[cfg(not(windows))]
fn main() {}
