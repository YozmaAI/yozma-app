//! Text goes in through the pasteboard, and what was on it comes back afterwards.

use crate::mac_ffi::PlatformError;
use crate::typing::{send_copy, send_paste};
use objc2::rc::Retained;
use objc2::{AnyThread, msg_send};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString};
use objc2_foundation::{NSArray, NSData, NSString};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Long enough for the target to read what was pasted.
const RESTORE_AFTER: Duration = Duration::from_millis(400);
const COPY_PATIENCE: Duration = Duration::from_millis(350);
const COPY_POLL: Duration = Duration::from_millis(15);
/// Clipboard managers leave alone what carries this, by a convention they all follow.
const TRANSIENT_TYPE: &str = "org.nspasteboard.TransientType";

static PENDING_RESTORE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Plain bytes, so that it can wait on another thread.
type Saved = Vec<Vec<(String, Vec<u8>)>>;

fn general() -> Retained<NSPasteboard> {
    NSPasteboard::generalPasteboard()
}

fn snapshot(board: &NSPasteboard) -> Saved {
    let Some(items) = board.pasteboardItems() else { return Vec::new() };
    items
        .iter()
        .map(|item| item.types().iter().filter_map(|kind| item.dataForType(&kind).map(|data| (kind.to_string(), data.to_vec()))).collect())
        .collect()
}

fn write_items(board: &NSPasteboard, saved: &Saved) {
    board.clearContents();
    let items: Vec<Retained<NSPasteboardItem>> = saved
        .iter()
        .map(|entries| {
            let item = NSPasteboardItem::init(NSPasteboardItem::alloc());
            for (kind, bytes) in entries {
                item.setData_forType(&NSData::with_bytes(bytes), &NSString::from_str(kind));
            }
            item
        })
        .collect();
    let array = NSArray::from_retained_slice(&items);
    let _: bool = unsafe { msg_send![board, writeObjects: &*array] };
}

fn write_text(board: &NSPasteboard, text: &str, transient: bool) {
    board.clearContents();
    let string_type = unsafe { NSPasteboardTypeString };
    board.setString_forType(&NSString::from_str(text), string_type);
    if transient {
        board.setData_forType(Some(&NSData::new()), &NSString::from_str(TRANSIENT_TYPE));
    }
}

pub fn copy_text(text: &str) -> Result<(), PlatformError> {
    wait_for_pending_restore();
    write_text(&general(), text, false);
    Ok(())
}

pub fn wait_for_pending_restore() {
    let pending = PENDING_RESTORE.lock().unwrap().take();
    if let Some(thread) = pending {
        let _ = thread.join();
    }
}

/// When the keys went out. What was on the pasteboard returns shortly after, unless someone has
/// copied something else by then.
pub fn paste_text(text: &str) -> Result<Instant, PlatformError> {
    wait_for_pending_restore();
    let board = general();
    let saved = snapshot(&board);
    write_text(&board, text, true);
    let ours = board.changeCount();
    send_paste()?;
    let at = Instant::now();
    let restore = std::thread::Builder::new().name("yozma-pasteboard".into()).spawn(move || {
        std::thread::sleep(RESTORE_AFTER);
        let board = general();
        if board.changeCount() == ours {
            write_items(&board, &saved);
        }
    });
    if let Ok(thread) = restore {
        *PENDING_RESTORE.lock().unwrap() = Some(thread);
    }
    Ok(at)
}

/// What is selected in the front app, by copying it, with the pasteboard put back afterwards.
pub fn copy_selection() -> Result<Option<String>, PlatformError> {
    wait_for_pending_restore();
    let board = general();
    let saved = snapshot(&board);
    let before = board.changeCount();
    send_copy()?;
    let started = Instant::now();
    while board.changeCount() == before && started.elapsed() < COPY_PATIENCE {
        std::thread::sleep(COPY_POLL);
    }
    if board.changeCount() == before {
        return Ok(None);
    }
    let string_type = unsafe { NSPasteboardTypeString };
    let text = board.stringForType(string_type).map(|text| text.to_string());
    write_items(&board, &saved);
    Ok(text.filter(|text| !text.is_empty()))
}

pub fn has_text() -> bool {
    let string_type = unsafe { NSPasteboardTypeString };
    general().stringForType(string_type).is_some()
}
