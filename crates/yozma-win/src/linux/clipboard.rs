//! Text goes in through the clipboard, and what was on it comes back afterwards.
//!
//! On Linux the clipboard is not a place but a promise: whoever copied something hands it over each
//! time it is asked for. So what was there has to be fetched before Yozma takes over, and Yozma keeps
//! answering afterwards, on a thread of its own.
//!
//! Most Wayland desktops let a program without a window do this directly. GNOME does not, but it carries
//! the X11 clipboard over to Wayland and back, so there and on X11 it is the X server's.

use super::session::{PlatformError, X, failed, is_wayland};
use super::target::foreground_window;
use super::typing::{send_copy, send_paste};
use crate::insert::prefers_typing;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wl_clipboard_rs::copy::{self, MimeSource, Options, Source};
use wl_clipboard_rs::paste::{self, Seat};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property, SELECTION_NOTIFY_EVENT,
    SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};

/// Long enough for a slow app to have read what was pasted.
const RESTORE_AFTER: Duration = Duration::from_millis(1_000);
const COPY_PATIENCE: Duration = Duration::from_millis(400);
/// What was on the clipboard is worth waiting this long for, all kinds of it together.
const READ_PATIENCE: Duration = Duration::from_millis(500);
/// Past this it is a picture or a file of a size nobody pastes by accident: left out.
const LARGEST: usize = 8 * 1024 * 1024;

/// Clipboard histories leave alone what carries this. KDE began it, others follow.
const PRIVATE_KIND: &str = "x-kde-passwordManagerHint";
const TEXT_KINDS: [&str; 4] = ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain", "TEXT"];
/// Worth bringing back. Apps offer the same picture in ten formats, and one is enough.
const KEPT_KINDS: [&str; 11] = [
    "UTF8_STRING",
    "text/plain;charset=utf-8",
    "text/plain",
    "TEXT",
    "STRING",
    "text/html",
    "text/rtf",
    "text/uri-list",
    "image/png",
    "x-special/gnome-copied-files",
    "application/x-kde-cutselection",
];

/// What was copied, in each kind it was offered in.
type Contents = Vec<(String, Vec<u8>)>;

fn text_contents(text: &str, private: bool) -> Contents {
    let mut contents: Contents = TEXT_KINDS.iter().map(|kind| (kind.to_string(), text.as_bytes().to_vec())).collect();
    if private {
        contents.push((PRIVATE_KIND.into(), b"secret".to_vec()));
    }
    contents
}

fn text_of(contents: &Contents) -> Option<String> {
    let bytes = TEXT_KINDS.iter().chain(&["STRING"]).find_map(|kind| contents.iter().find(|(offered, _)| offered == kind))?;
    String::from_utf8(bytes.1.clone()).ok().filter(|text| !text.is_empty())
}

/// The clipboard proper, or the last selection, which a middle click and most terminals paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Board {
    Clipboard,
    Selection,
}

/// `Contents` with the kinds as the X server knows them, for each of its clipboards.
type Offers = HashMap<u32, Vec<(u32, Vec<u8>)>>;

/// Answers for what Yozma has put on the X server's clipboards.
struct Keeper {
    x: X,
    window: u32,
    offers: Mutex<Offers>,
    /// How many times what was offered has been taken.
    taken: AtomicU64,
}

impl Keeper {
    fn start() -> Result<Arc<Self>, PlatformError> {
        let x = X::open()?;
        let window = make_window(&x)?;
        let keeper = Arc::new(Self { x, window, offers: Mutex::default(), taken: AtomicU64::new(0) });
        let for_thread = keeper.clone();
        std::thread::Builder::new().name("yozma-clipboard".into()).spawn(move || for_thread.answer()).map_err(failed)?;
        Ok(keeper)
    }

    fn atom(&self, board: Board) -> u32 {
        board_atom(&self.x, board)
    }

    fn offer(&self, board: Board, contents: &Contents) -> Result<(), PlatformError> {
        let selection = self.atom(board);
        let mut offers = Vec::new();
        for (kind, bytes) in contents {
            let atom = self.x.conn.intern_atom(false, kind.as_bytes()).map_err(failed)?.reply().map_err(failed)?.atom;
            offers.push((atom, bytes.clone()));
        }
        let owner = if offers.is_empty() { x11rb::NONE } else { self.window };
        self.offers.lock().unwrap().insert(selection, offers);
        self.x.conn.set_selection_owner(owner, selection, x11rb::CURRENT_TIME).map_err(failed)?.check().map_err(failed)?;
        if owner != x11rb::NONE && !self.owns(board) {
            return Err(PlatformError("the clipboard would not be taken over".into()));
        }
        Ok(())
    }

    fn owns(&self, board: Board) -> bool {
        let owner = self.x.conn.get_selection_owner(self.atom(board)).ok().and_then(|cookie| cookie.reply().ok());
        owner.is_some_and(|reply| reply.owner == self.window)
    }

    fn answer(&self) {
        loop {
            match self.x.conn.wait_for_event() {
                Ok(Event::SelectionRequest(request)) => {
                    if let Err(error) = self.hand_over(&request) {
                        log::debug!("clipboard: could not answer: {error}");
                    }
                }
                Ok(Event::SelectionClear(event)) => {
                    // Someone else has copied something. Asked again: it may be about an earlier offer.
                    let ours = self.x.conn.get_selection_owner(event.selection).ok().and_then(|cookie| cookie.reply().ok());
                    if ours.is_none_or(|reply| reply.owner != self.window) {
                        self.offers.lock().unwrap().remove(&event.selection);
                    }
                }
                Ok(_) => {}
                Err(error) => return log::error!("clipboard: the X server is gone: {error}"),
            }
        }
    }

    fn hand_over(&self, request: &SelectionRequestEvent) -> Result<(), PlatformError> {
        let (conn, atoms) = (&self.x.conn, &self.x.atoms);
        // An old way of asking names no property, and means the target's own name.
        let property = if request.property == x11rb::NONE { request.target } else { request.property };
        let found = {
            let offers = self.offers.lock().unwrap();
            let offered = offers.get(&request.selection).map_or(&[][..], Vec::as_slice);
            if request.target == atoms.TARGETS {
                let mut kinds = vec![atoms.TARGETS];
                kinds.extend(offered.iter().map(|(kind, _)| *kind));
                Some((u32::from(AtomEnum::ATOM), 32, kinds.iter().flat_map(|kind| kind.to_ne_bytes()).collect::<Vec<u8>>()))
            } else {
                offered.iter().find(|(kind, _)| *kind == request.target).map(|(kind, bytes)| {
                    // TEXT asks for text in whichever encoding, and has to be told which.
                    let kind = if *kind == atoms.TEXT { atoms.UTF8_STRING } else { *kind };
                    (kind, 8, bytes.clone())
                })
            }
        };
        let room = conn.maximum_request_bytes().saturating_sub(64);
        let given = found.filter(|(_, _, bytes)| bytes.len() <= room);
        if let Some((kind, format, bytes)) = &given {
            let count = bytes.len() as u32 / (u32::from(*format) / 8);
            conn.change_property(PropMode::REPLACE, request.requestor, property, *kind, *format, count, bytes).map_err(failed)?;
        }
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if given.is_some() { property } else { x11rb::NONE },
        };
        conn.send_event(false, request.requestor, EventMask::NO_EVENT, answer).map_err(failed)?;
        conn.flush().map_err(failed)?;
        if given.is_some() && request.target != atoms.TARGETS {
            self.taken.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

fn make_window(x: &X) -> Result<u32, PlatformError> {
    let window = x.conn.generate_id().map_err(failed)?;
    x.conn
        .create_window(0, window, x.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, x11rb::COPY_FROM_PARENT, &CreateWindowAux::new())
        .map_err(failed)?
        .check()
        .map_err(failed)?;
    Ok(window)
}

fn board_atom(x: &X, board: Board) -> u32 {
    match board {
        Board::Clipboard => x.atoms.CLIPBOARD,
        Board::Selection => AtomEnum::PRIMARY.into(),
    }
}

fn keeper() -> Result<Arc<Keeper>, PlatformError> {
    static KEEPER: OnceLock<Result<Arc<Keeper>, PlatformError>> = OnceLock::new();
    KEEPER.get_or_init(Keeper::start).clone()
}

/// Asks whoever holds a clipboard of the X server for it, with a connection of its own.
struct Reader {
    x: X,
    window: u32,
}

impl Reader {
    fn open() -> Result<Self, PlatformError> {
        let x = X::open()?;
        let window = make_window(&x)?;
        let listens = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        x.conn.change_window_attributes(window, &listens).map_err(failed)?;
        Ok(Self { x, window })
    }

    fn fetch(&self, board: Board, kind: u32, until: Instant) -> Option<Vec<u8>> {
        let (conn, place) = (&self.x.conn, self.x.atoms.YOZMA_DATA);
        let selection = board_atom(&self.x, board);
        conn.convert_selection(self.window, selection, kind, place, x11rb::CURRENT_TIME).ok()?;
        conn.flush().ok()?;
        loop {
            if let Event::SelectionNotify(event) = self.x.next_event(until)?
                && event.selection == selection
                && event.target == kind
            {
                if event.property == x11rb::NONE {
                    return None;
                }
                break;
            }
        }
        let first = self.take()?;
        if first.0 != self.x.atoms.INCR {
            return (first.1.len() <= LARGEST).then_some(first.1);
        }
        // Too much for one go: it comes in pieces, each once the one before has been taken.
        let mut whole = Vec::new();
        loop {
            match self.x.next_event(until)? {
                Event::PropertyNotify(event) if event.atom == place && event.state == Property::NEW_VALUE => {
                    let (_, piece) = self.take()?;
                    if piece.is_empty() {
                        return Some(whole);
                    }
                    whole.extend(piece);
                    if whole.len() > LARGEST {
                        return None;
                    }
                }
                _ => {}
            }
        }
    }

    fn take(&self) -> Option<(u32, Vec<u8>)> {
        let place = self.x.atoms.YOZMA_DATA;
        let reply = self.x.conn.get_property(true, self.window, place, AtomEnum::ANY, 0, u32::MAX / 4).ok()?.reply().ok()?;
        Some((reply.type_, reply.value))
    }

    fn all(&self, board: Board) -> Contents {
        let until = Instant::now() + READ_PATIENCE;
        let Some(targets) = self.fetch(board, self.x.atoms.TARGETS, until) else { return Contents::new() };
        let mut contents = Contents::new();
        for kind in targets.as_chunks::<4>().0.iter().map(|bytes| u32::from_ne_bytes(*bytes)) {
            let name = self.x.conn.get_atom_name(kind).ok().and_then(|cookie| cookie.reply().ok());
            let Some(name) = name.and_then(|reply| String::from_utf8(reply.name).ok()) else { continue };
            if !KEPT_KINDS.contains(&name.as_str()) || contents.iter().any(|(kept, _)| *kept == name) {
                continue;
            }
            if let Some(bytes) = self.fetch(board, kind, until) {
                contents.push((name, bytes));
            }
        }
        contents
    }

    fn watch_clipboard(&self) -> Result<(), PlatformError> {
        self.x.conn.xfixes_query_version(5, 0).map_err(failed)?.reply().map_err(failed)?;
        let mask = SelectionEventMask::SET_SELECTION_OWNER;
        self.x.conn.xfixes_select_selection_input(self.window, self.x.atoms.CLIPBOARD, mask).map_err(failed)?.check().map_err(failed)
    }

    fn changed(&self, until: Instant) -> bool {
        while let Some(event) = self.x.next_event(until) {
            if matches!(event, Event::XfixesSelectionNotify(_)) {
                return true;
            }
        }
        false
    }
}

/// Whether this Wayland desktop lets a program without a window at its clipboard.
fn is_direct() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let direct = is_wayland()
            && !matches!(
                paste::get_mime_types(paste::ClipboardType::Regular, Seat::Unspecified),
                Err(paste::Error::MissingProtocol { .. } | paste::Error::SocketOpenError(_) | paste::Error::WaylandConnection(_))
            );
        log::info!("clipboard: {}", if direct { "Wayland's own" } else { "the X server's" });
        direct
    })
}

fn read(board: Board) -> Contents {
    if !is_direct() {
        return Reader::open().map(|reader| reader.all(board)).unwrap_or_default();
    }
    let from = match board {
        Board::Clipboard => paste::ClipboardType::Regular,
        Board::Selection => paste::ClipboardType::Primary,
    };
    let offered: HashSet<String> = paste::get_mime_types(from, Seat::Unspecified).unwrap_or_default();
    let mut contents = Contents::new();
    for kind in KEPT_KINDS.iter().filter(|kind| offered.contains(**kind)) {
        let Ok((pipe, _)) = paste::get_contents(from, Seat::Unspecified, paste::MimeType::Specific(kind)) else { continue };
        let mut bytes = Vec::new();
        if pipe.take(LARGEST as u64 + 1).read_to_end(&mut bytes).is_ok() && bytes.len() <= LARGEST {
            contents.push((kind.to_string(), bytes));
        }
    }
    contents
}

fn write(board: Board, contents: &Contents) -> Result<(), PlatformError> {
    if !is_direct() {
        return keeper()?.offer(board, contents);
    }
    let to = match board {
        Board::Clipboard => copy::ClipboardType::Regular,
        Board::Selection => copy::ClipboardType::Primary,
    };
    if contents.is_empty() {
        return copy::clear(to, copy::Seat::All).map_err(failed);
    }
    let sources = contents
        .iter()
        .map(|(kind, bytes)| MimeSource {
            source: Source::Bytes(bytes.clone().into_boxed_slice()),
            mime_type: copy::MimeType::Specific(kind.clone()),
        })
        .collect();
    let mut options = Options::new();
    options.clipboard(to).omit_additional_text_mime_types(true);
    options.copy_multi(sources).map_err(failed)
}

/// Whether what Yozma put there is still what would be pasted.
fn is_still(board: Board, text: &str) -> bool {
    if is_direct() { text_of(&read(board)).as_deref() == Some(text) } else { keeper().is_ok_and(|keeper| keeper.owns(board)) }
}

pub fn copy_text(text: &str) -> Result<(), PlatformError> {
    wait_for_pending_restore();
    write(Board::Clipboard, &text_contents(text, false))
}

static PENDING_RESTORE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// Set as the app closes: what was on the clipboard comes back at once.
static HURRY: AtomicBool = AtomicBool::new(false);

pub fn wait_for_pending_restore() {
    let pending = PENDING_RESTORE.lock().unwrap().take();
    if let Some(thread) = pending {
        HURRY.store(true, Ordering::SeqCst);
        let _ = thread.join();
        HURRY.store(false, Ordering::SeqCst);
    }
}

/// When the keys went out. What was on the clipboard returns shortly after, unless someone has copied
/// something else by then.
fn paste_on(boards: &'static [Board], text: &str) -> Result<Instant, PlatformError> {
    wait_for_pending_restore();
    let saved: Saved = boards.iter().map(|board| (*board, read(*board))).collect();
    for board in boards {
        write(*board, &text_contents(text, true))?;
    }
    let sent = send_paste();
    let at = Instant::now();
    restore_later(saved, text.to_string(), at);
    sent.map(|()| at)
}

fn restore_later(saved: Saved, text: String, at: Instant) {
    let restore = std::thread::Builder::new().name("yozma-restore".into()).spawn(move || {
        // A paste under way needs a moment even then.
        let least = RESTORE_AFTER / 4;
        while at.elapsed() < if HURRY.load(Ordering::SeqCst) { least } else { RESTORE_AFTER } {
            std::thread::sleep(Duration::from_millis(20));
        }
        for (board, contents) in saved {
            if is_still(board, &text)
                && let Err(error) = write(board, &contents)
            {
                log::warn!("clipboard: what was there could not be put back: {error}");
            }
        }
    });
    if let Ok(thread) = restore {
        *PENDING_RESTORE.lock().unwrap() = Some(thread);
    }
}

/// What was on each clipboard before Yozma used it.
type Saved = Vec<(Board, Contents)>;

/// The pieces of a dictation written while it is said: what was on the clipboard before the first, and
/// the last one put there.
static PIECES: Mutex<Option<(Saved, String)>> = Mutex::new(None);
/// The next piece would take this one's place before a slow app had read it.
const TAKEN_PATIENCE: Duration = Duration::from_millis(250);
const TAKEN_LEAST: Duration = Duration::from_millis(40);

/// Puts one piece in, and returns once the app in front has most likely read it.
pub(crate) fn paste_piece(text: &str, send: impl Fn() -> Result<(), PlatformError>) -> Result<(), PlatformError> {
    let mut pieces = PIECES.lock().unwrap();
    let (saved, last) = match pieces.as_mut() {
        Some(pieces) => pieces,
        None => {
            wait_for_pending_restore();
            let in_terminal = foreground_window().is_some_and(|window| prefers_typing(&window.process_name));
            let boards: &[Board] = if in_terminal { &[Board::Clipboard, Board::Selection] } else { &[Board::Clipboard] };
            pieces.insert((boards.iter().map(|board| (*board, read(*board))).collect(), String::new()))
        }
    };
    *last = text.to_string();
    for (board, _) in saved.iter() {
        write(*board, &text_contents(text, true))?;
    }
    let keeper = keeper()?;
    let taken = keeper.taken.load(Ordering::SeqCst);
    send()?;
    let sent = Instant::now();
    while sent.elapsed() < TAKEN_LEAST || (keeper.taken.load(Ordering::SeqCst) == taken && sent.elapsed() < TAKEN_PATIENCE) {
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}

pub(crate) fn pieces_over() {
    if let Some((saved, text)) = PIECES.lock().unwrap().take() {
        restore_later(saved, text, Instant::now());
    }
}

/// Which app is in front cannot be known on Wayland, and it may be a terminal.
pub fn paste_text(text: &str) -> Result<Instant, PlatformError> {
    paste_on(if is_wayland() { &[Board::Clipboard, Board::Selection] } else { &[Board::Clipboard] }, text)
}

/// Shift+Insert pastes the last selection in most terminals, and the clipboard in the rest.
pub(crate) fn paste_into_terminal(text: &str) -> Result<(), PlatformError> {
    paste_on(&[Board::Clipboard, Board::Selection], text).map(|_| ())
}

/// What is selected in the front app, by copying it, with the clipboard put back afterwards. The last
/// selection would not do: it stays there long after nothing is selected any more.
pub fn copy_selection() -> Result<Option<String>, PlatformError> {
    wait_for_pending_restore();
    let saved = read(Board::Clipboard);
    let copied = if is_direct() {
        // Nobody tells of a change here, so the clipboard is emptied to see something arrive.
        write(Board::Clipboard, &Contents::new())?;
        send_copy()?;
        let until = Instant::now() + COPY_PATIENCE;
        loop {
            let now = read(Board::Clipboard);
            if !now.is_empty() || Instant::now() >= until {
                break now;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        let reader = Reader::open()?;
        reader.watch_clipboard()?;
        send_copy()?;
        if !reader.changed(Instant::now() + COPY_PATIENCE) {
            return Ok(None);
        }
        reader.all(Board::Clipboard)
    };
    write(Board::Clipboard, &saved)?;
    Ok(text_of(&copied))
}

pub fn has_text() -> bool {
    text_of(&read(Board::Clipboard)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_offered_under_every_name_apps_ask_for_it_by() {
        let contents = text_contents("Salom, дунё", true);
        assert_eq!(text_of(&contents).as_deref(), Some("Salom, дунё"));
        assert!(contents.iter().any(|(kind, _)| kind == "UTF8_STRING"));
        assert!(contents.iter().any(|(kind, _)| kind == PRIVATE_KIND), "clipboard histories keep out");
        assert!(!text_contents("x", false).iter().any(|(kind, _)| kind == PRIVATE_KIND), "what was copied on purpose is kept");
    }

    #[test]
    fn a_picture_is_not_text() {
        assert_eq!(text_of(&vec![("image/png".into(), vec![1, 2, 3])]), None);
        assert_eq!(text_of(&vec![("STRING".into(), Vec::new())]), None);
    }

    /// Needs an X server, as in the test build's desktop: `YOZMA_TEST_DESKTOP=1`.
    #[test]
    fn what_was_copied_can_be_read_back_whole() {
        if std::env::var_os("YOZMA_TEST_DESKTOP").is_none() {
            return;
        }
        let long = "Ҳужжат ".repeat(60_000);
        copy_text(&long).unwrap();
        assert!(has_text());
        assert_eq!(text_of(&read(Board::Clipboard)).as_deref(), Some(long.as_str()));
        assert!(is_still(Board::Clipboard, &long));
        write(Board::Clipboard, &Contents::new()).unwrap();
        assert!(!has_text());
    }
}
