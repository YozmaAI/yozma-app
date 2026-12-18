//! Paste through the clipboard without leaving a trace: the user's clipboard comes back
//! afterwards and dictated text stays out of Win+V history and the cloud clipboard.

use crate::typing::{send_copy, send_paste};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::w;

const OPEN_RETRIES: u32 = 10;
const OPEN_RETRY_DELAY: Duration = Duration::from_millis(20);
/// Time the target app gets to read the clipboard before we put the old contents back. Slow
/// apps must not paste the old contents by mistake, and nothing waits for this now. A page that
/// stalls longer than this could still receive the old contents: only a paste it can be seen to
/// finish would close that, and Windows offers no such signal for an ordinary paste.
const RESTORE_DELAY: Duration = Duration::from_millis(1_000);
/// Skip enormous clipboard contents rather than stall the dictation copying them.
const MAX_SAVED_BYTES: usize = 64 * 1024 * 1024;
/// How long a window gets to answer Ctrl+C. With nothing selected most never answer at all.
const COPY_WAIT: Duration = Duration::from_millis(400);
const COPY_POLL: Duration = Duration::from_millis(10);

/// Clipboard handles that are not memory blocks cannot be copied generically. Windows
/// regenerates these from the memory formats that sit beside them.
const NON_MEMORY_FORMATS: [u32; 7] = [2, 3, 9, 14, 0x0082, 0x0083, 0x008E];

struct OpenClipboardGuard;

impl OpenClipboardGuard {
    fn open() -> windows::core::Result<Self> {
        let mut last = windows::core::Result::Ok(());
        for attempt in 0..OPEN_RETRIES {
            last = unsafe { OpenClipboard(None) };
            if last.is_ok() {
                return Ok(Self);
            }
            if attempt + 1 < OPEN_RETRIES {
                std::thread::sleep(OPEN_RETRY_DELAY);
            }
        }
        last.map(|()| Self)
    }
}

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

struct SavedFormat {
    format: u32,
    bytes: Vec<u8>,
}

fn save_contents() -> Vec<SavedFormat> {
    let mut saved = Vec::new();
    let mut total = 0;
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            return saved;
        }
        if NON_MEMORY_FORMATS.contains(&format) {
            continue;
        }
        let Ok(handle) = (unsafe { GetClipboardData(format) }) else { continue };
        let global = HGLOBAL(handle.0);
        let size = unsafe { GlobalSize(global) };
        if size == 0 || total + size > MAX_SAVED_BYTES {
            continue;
        }
        let pointer = unsafe { GlobalLock(global) };
        if pointer.is_null() {
            continue;
        }
        // SAFETY: GlobalLock returned a pointer to a block of at least `size` bytes.
        let bytes = unsafe { std::slice::from_raw_parts(pointer as *const u8, size) }.to_vec();
        let _ = unsafe { GlobalUnlock(global) };
        total += size;
        saved.push(SavedFormat { format, bytes });
    }
}

fn set_bytes(format: u32, bytes: &[u8]) -> windows::core::Result<()> {
    let global = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))? };
    let pointer = unsafe { GlobalLock(global) };
    if pointer.is_null() {
        let _ = unsafe { GlobalFree(Some(global)) };
        return Err(windows::core::Error::from_thread());
    }
    // SAFETY: the allocation is at least bytes.len() long and does not overlap the source.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast::<u8>(), bytes.len()) };
    let _ = unsafe { GlobalUnlock(global) };

    match unsafe { SetClipboardData(format, Some(HANDLE(global.0))) } {
        Ok(_) => Ok(()), // Windows owns the memory from here on.
        Err(error) => {
            let _ = unsafe { GlobalFree(Some(global)) };
            Err(error)
        }
    }
}

/// Registered formats that tell Windows to keep this content out of its clipboard history.
fn set_privacy_formats() -> windows::core::Result<()> {
    let exclude = unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    let cloud = unsafe { RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")) };
    let zero = 0u32.to_ne_bytes();
    set_bytes(exclude, &zero)?;
    set_bytes(history, &zero)?;
    set_bytes(cloud, &zero)?;
    Ok(())
}

fn set_text(text: &str) -> windows::core::Result<()> {
    let mut wide: Vec<u16> = crate::insert::for_clipboard(text).encode_utf16().collect();
    wide.push(0);
    // SAFETY: reinterpreting u16s as bytes; the length covers exactly the same memory.
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    set_bytes(u32::from(CF_UNICODETEXT.0), bytes)
}

/// Copies text for the user to paste themselves. Unlike `paste_text` it stays on the clipboard,
/// still marked private so it does not linger in Win+V history.
pub fn copy_text(text: &str) -> windows::core::Result<()> {
    wait_for_pending_restore();
    let _guard = OpenClipboardGuard::open()?;
    unsafe { EmptyClipboard()? };
    set_text(text)?;
    set_privacy_formats()
}

fn restore_contents(saved: &[SavedFormat]) -> windows::core::Result<()> {
    let _guard = OpenClipboardGuard::open()?;
    unsafe { EmptyClipboard()? };
    for item in saved {
        let _ = set_bytes(item.format, &item.bytes);
    }
    // The restore itself must not add an entry to clipboard history either.
    set_privacy_formats()
}

/// A restore still in flight. A later clipboard operation waits for it, or the two would
/// overwrite each other.
static PENDING_RESTORE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Also call this before exiting, or the user's clipboard would stay replaced.
pub fn wait_for_pending_restore() {
    if let Some(restore) = PENDING_RESTORE.lock().unwrap().take() {
        let _ = restore.join();
    }
}

/// Puts text on the clipboard and sends Ctrl+V. What was on the clipboard comes back shortly
/// afterwards in the background; the return value is the moment the paste was sent.
pub fn paste_text(text: &str) -> windows::core::Result<Instant> {
    wait_for_pending_restore();
    let saved = {
        let _guard = OpenClipboardGuard::open()?;
        let saved = save_contents();
        unsafe { EmptyClipboard()? };
        set_text(text)?;
        set_privacy_formats()?;
        saved
    };
    let our_sequence = unsafe { GetClipboardSequenceNumber() };

    if let Err(error) = send_paste() {
        let _ = restore_contents(&saved);
        return Err(error);
    }
    let sent_at = Instant::now();

    let restore = std::thread::Builder::new()
        .name("yozma-clip".into())
        .spawn(move || {
            std::thread::sleep(RESTORE_DELAY);
            // Something new arrived while we waited, most likely the user copying. Theirs wins.
            if unsafe { GetClipboardSequenceNumber() } == our_sequence
                && let Err(error) = restore_contents(&saved)
            {
                eprintln!("clipboard restore failed: {error}");
            }
        })
        .expect("spawning the clipboard thread");
    *PENDING_RESTORE.lock().unwrap() = Some(restore);
    Ok(sent_at)
}

fn read_text() -> Option<String> {
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }.ok()?;
    let global = HGLOBAL(handle.0);
    let units = unsafe { GlobalSize(global) } / 2;
    let pointer = unsafe { GlobalLock(global) };
    if pointer.is_null() {
        return None;
    }
    // SAFETY: GlobalLock returned a pointer to a block of at least `units` UTF-16 units.
    let wide = unsafe { std::slice::from_raw_parts(pointer as *const u16, units) };
    let end = wide.iter().position(|unit| *unit == 0).unwrap_or(units);
    let text = String::from_utf16_lossy(&wide[..end]);
    let _ = unsafe { GlobalUnlock(global) };
    Some(text)
}

/// What is selected in the focused window, found by asking it to copy. What was on the clipboard
/// comes back before this returns. `None` when nothing was selected, or the window would not say.
pub fn copy_selection() -> windows::core::Result<Option<String>> {
    wait_for_pending_restore();
    let saved = {
        let _guard = OpenClipboardGuard::open()?;
        let saved = save_contents();
        unsafe { EmptyClipboard()? };
        saved
    };
    let before = unsafe { GetClipboardSequenceNumber() };
    if let Err(error) = send_copy() {
        let _ = restore_contents(&saved);
        return Err(error);
    }
    let waiting_since = Instant::now();
    while unsafe { GetClipboardSequenceNumber() } == before && waiting_since.elapsed() < COPY_WAIT {
        std::thread::sleep(COPY_POLL);
    }
    let copied = unsafe { GetClipboardSequenceNumber() } != before;
    let text = if copied {
        let _guard = OpenClipboardGuard::open()?;
        read_text()
    } else {
        None
    };
    restore_contents(&saved)?;
    Ok(text.filter(|text| !text.trim().is_empty()))
}

pub fn has_text() -> bool {
    unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_ok()
}
