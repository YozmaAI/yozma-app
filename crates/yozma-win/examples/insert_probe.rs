//! Spike: what does Yozma see in the focused window, and does a paste land correctly?
//!
//!     insert_probe 5                     inspect only, after 5 s
//!     insert_probe 5 paste notepad.exe   insert a test line, only if that process has focus
//!     insert_probe 5 type notepad.exe    same, with Unicode typing
//!     insert_probe 5 paste telegram.exe multiline
//!                                        a list and a letter with line breaks as the model
//!                                        writes them (LF), then the field read back as the
//!                                        learner reads it
//!
//! The process name is required for any insertion, so a timing slip can never
//! drop test text into whatever else happens to be focused.

use std::time::{Duration, Instant};
use yozma_win::clipboard::{has_text, paste_text, wait_for_pending_restore};
use yozma_win::insert::{InsertContext, InsertDecision, decide, prefers_typing};
use yozma_win::target::{FocusInspector, foreground_window, read_focused_field};
use yozma_win::typing::type_unicode;

const SAMPLE: &str = "Oʻzbekiston gʻoya maʼlumot | Ўзбекистон қишлоқ ҳаёт | Привет | Hello\r\n";
/// What a dictation with a layout looks like when it arrives: LF line breaks only.
const MULTILINE: &str = "Bozordan olish kerak:\n- Sabzi\n- Piyoz\n\nHurmat bilan,\nSamir ";
const FOCUS_DEADLINE: Duration = Duration::from_millis(400);

fn main() {
    let mut args = std::env::args().skip(1);
    let delay: u64 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(5);
    let action = args.next().unwrap_or_default();
    let only = args.next().unwrap_or_default();
    let sample = if args.next().as_deref() == Some("multiline") { MULTILINE } else { SAMPLE };

    // Started before the wait, as the app does at launch, so it is warm when needed.
    let mut inspector = FocusInspector::default();

    println!("Focus the target field now, {delay} s...");
    std::thread::sleep(Duration::from_secs(delay));

    let started = Instant::now();
    let Some(window) = foreground_window() else {
        println!("No foreground window");
        return;
    };
    let window_us = started.elapsed().as_micros();

    let mut timed_focus = || {
        let started = Instant::now();
        let focus = inspector.query(FOCUS_DEADLINE);
        (focus, started.elapsed().as_micros())
    };
    let (focus, first_us) = timed_focus();
    let (_, second_us) = timed_focus();

    let decision = decide(InsertContext {
        same_window: true,
        target_elevated: window.elevated,
        focus,
        prefers_typing: prefers_typing(&window.process_name),
    });

    println!("process:    {}", window.process_name);
    println!("elevated:   {} ({window_us} us)", window.elevated);
    println!("focus:      {focus:?} (first {first_us} us, second {second_us} us)");
    println!("decision:   {decision:?}");
    println!("clipboard has text before: {}", has_text());

    if action.is_empty() {
        return;
    }
    if !window.process_name.eq_ignore_ascii_case(&only) {
        println!("not inserting: foreground is {:?}, expected {only:?}", window.process_name);
        return;
    }
    if matches!(decision, InsertDecision::Refuse(_)) {
        println!("not inserting: refused");
        return;
    }
    let started = Instant::now();
    let result = if action == "type" { type_unicode(sample) } else { paste_text(sample).map(|_| ()) };
    println!("{action}: {result:?} ({} ms)", started.elapsed().as_millis());
    wait_for_pending_restore();
    println!("clipboard has text after:  {}", has_text());
    std::thread::sleep(Duration::from_millis(800));
    match read_focused_field() {
        // Only the line endings are shown, as the field reports them: R for CR, N for LF, P for a
        // paragraph sign. Never the text.
        Some(field) => {
            let shape: String = field
                .text
                .chars()
                .filter_map(|ch| match ch {
                    '\r' => Some('R'),
                    '\n' => Some('N'),
                    '\u{2028}' | '\u{2029}' => Some('P'),
                    _ => None,
                })
                .collect();
            println!("field line breaks: {shape:?}; the learner finds the dictation: {}", yozma_text::holds_dictation(&field.text, sample));
        }
        None => println!("field could not be read (password, focus moved, or no text pattern)"),
    }
}
