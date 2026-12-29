//! Writes to an assistant in a terminal as its keyboard would, without touching the window. A program has
//! one console at a time, and Ctrl+C there ends everyone attached to it, so all of this belongs in a
//! process of its own that ends right after: `Yozma --tell`.

use super::{Kind, Refusal, Turn};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Console::{
    AttachConsole, CONSOLE_SCREEN_BUFFER_INFO, COORD, FreeConsole, GetConsoleScreenBufferInfo, GetConsoleTitleW, INPUT_RECORD,
    INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, ReadConsoleOutputCharacterW, SetConsoleCtrlHandler,
    WriteConsoleInputW,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::core::{PCWSTR, w};

/// How long the words may take to show up on its line, and Enter to clear them away.
const SHOWN_WITHIN: Duration = Duration::from_millis(2_000);
const SENT_WITHIN: Duration = Duration::from_millis(2_000);
/// Both take quick keys for pasted text, and an Enter among them for a new line.
const BEFORE_ENTER: Duration = Duration::from_millis(250);
const LOOK_EVERY: Duration = Duration::from_millis(30);
const FOLLOW_EVERY: Duration = Duration::from_millis(500);
/// Its line is free for a moment between two steps as well.
const RESTED_FOR: Duration = Duration::from_millis(2_000);
/// Someone who sits before it answers sooner than this. Claude Code itself waits as long to call for them.
const ASKED_FOR: Duration = Duration::from_millis(6_000);
/// Lines read above and below the cursor: a question with its choices is within.
const ROWS_ABOVE: i16 = 30;
const ROWS_BELOW: i16 = 15;

/// What the line an assistant is written to on looks like now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// There to be written on.
    Empty,
    /// Something is on it already.
    Draft,
    /// In its place is a question with choices.
    Asks,
    /// Not to be seen: a menu, a setting, another program.
    Unseen,
    /// Nothing at all is on the screen: the assistant was started by a program, for itself.
    Blank,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Screen {
    rows: Vec<String>,
    /// Column, and row among `rows`.
    cursor: (usize, usize),
}

/// The sign before the line, at the very left. In a question the same sign stands before a choice.
fn marks(kind: Kind) -> &'static [char] {
    match kind {
        Kind::Claude => &['❯', '>'],
        Kind::Codex => &['›'],
    }
}

/// What follows the sign on the row of the cursor, if the row is the one to write on.
fn written(kind: Kind, screen: &Screen) -> Option<&str> {
    let (_, at) = screen.cursor;
    let after = screen.rows.get(at)?.strip_prefix(marks(kind))?;
    // Claude Code draws it between two rules.
    let ruled = |row: Option<&String>| row.is_some_and(|row| row.starts_with('─') && row.chars().filter(|ch| *ch == '─').count() >= 10);
    if kind == Kind::Claude && !(ruled(at.checked_sub(1).and_then(|above| screen.rows.get(above))) && ruled(screen.rows.get(at + 1))) {
        return None;
    }
    Some(after.strip_prefix([' ', '\u{a0}']).unwrap_or(after).trim_end())
}

/// `❯ 1. Yes`
fn is_choice(kind: Kind, row: &str) -> bool {
    let Some(after) = row.trim_start().strip_prefix(marks(kind)) else { return false };
    let after = after.trim_start();
    let digits = after.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && after[digits..].starts_with('.')
}

fn line(kind: Kind, screen: &Screen) -> Line {
    if screen.rows.iter().all(|row| row.trim().is_empty()) {
        return Line::Blank;
    }
    let (column, at) = screen.cursor;
    let below = screen.rows.get(at..).unwrap_or_default();
    // Under a question, and under every menu: "esc to cancel".
    if below.first().is_some_and(|row| is_choice(kind, row)) || below.iter().any(|row| row.to_lowercase().contains("esc to cancel")) {
        return Line::Asks;
    }
    match written(kind, screen) {
        // What is there is only a hint, which goes away with the first letter.
        Some(_) if column == 2 => Line::Empty,
        Some(_) => Line::Draft,
        None => Line::Unseen,
    }
}

/// What an assistant is doing, by its screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Works,
    Asks,
    Rests,
    /// A menu, or another program.
    Unclear,
}

/// Said by both for as long as they work: under Claude Code's line, and over Codex's.
const WORKING: &str = "esc to interrupt";
/// Claude Code's moving sign, before what it calls its work: `✽ Moonwalking… (2s · ↓ 106 tokens)`. Where the
/// words above do not fit, this is still there. Once it is done there are no dots: `✻ Crunched for 3s`.
const SPINNER: [char; 7] = ['✻', '✽', '✶', '✳', '✢', '·', '*'];
/// How far over the line either may stand: a list of what is to be done can be between.
const STATUS_ABOVE: usize = 12;

fn doing(kind: Kind, screen: &Screen) -> Doing {
    let seen = line(kind, screen);
    if seen == Line::Asks {
        return Doing::Asks;
    }
    let at = screen.cursor.1.min(screen.rows.len());
    let (above, below) = screen.rows.split_at(at);
    let near = &above[above.len().saturating_sub(STATUS_ABOVE)..];
    // What is said in the conversation may have these words too, but not after such a sign.
    let moves = |row: &String| match kind {
        Kind::Claude => row.starts_with(SPINNER) && row.contains("… ("),
        Kind::Codex => row.starts_with(['•', '◦']) && row.contains(WORKING),
    };
    if near.iter().any(moves) || below.iter().skip(1).any(|row| row.contains(WORKING)) {
        return Doing::Works;
    }
    match seen {
        Line::Empty | Line::Draft => Doing::Rests,
        _ => Doing::Unclear,
    }
}

/// Follows one thing asked of an assistant until it is over.
#[derive(Debug, Default)]
struct Course {
    since: Option<(Doing, Duration)>,
    is_told: bool,
}

impl Course {
    /// What there is to say, each only once. `now` is how long it has been followed.
    fn goes_on(&mut self, doing: Doing, now: Duration) -> Option<Turn> {
        let since = match self.since {
            Some((before, since)) if before == doing => since,
            _ => {
                self.is_told = false;
                self.since = Some((doing, now));
                now
            }
        };
        let (turn, after) = match doing {
            Doing::Rests => (Turn::Finished, RESTED_FOR),
            Doing::Asks => (Turn::Asks, ASKED_FOR),
            Doing::Works | Doing::Unclear => return None,
        };
        if self.is_told || now - since < after {
            return None;
        }
        self.is_told = true;
        Some(turn)
    }
}

/// Whether the line has exactly these words, as far as one row shows them. A long text may stand there as
/// `[Pasted text #1]`.
fn has(kind: Kind, screen: &Screen, words: &str) -> bool {
    let Some(on_line) = written(kind, screen).or_else(|| first_row(kind, screen)) else { return false };
    if on_line.starts_with("[Pasted ") {
        return true;
    }
    // The rest goes on in the next row, broken at a word.
    let whole = on_line.chars().count() < 40;
    !on_line.is_empty() && if whole { on_line == words } else { words.starts_with(on_line) }
}

/// The first row of a line that has grown to several: the cursor is on the last of them.
fn first_row(kind: Kind, screen: &Screen) -> Option<&str> {
    let (_, at) = screen.cursor;
    let above = screen.rows.get(..at)?;
    let start = above.iter().rposition(|row| row.starts_with(marks(kind)))?;
    // Rows that go on are set in under the first.
    let goes_on = screen.rows[start + 1..=at].iter().all(|row| row.starts_with("  "));
    let one = Screen {
        rows: vec![screen.rows.get(start.checked_sub(1)?)?.clone(), screen.rows[start].clone(), "─".repeat(10)],
        cursor: (2, 1),
    };
    (goes_on && written(kind, &one).is_some()).then(|| screen.rows[start].strip_prefix(marks(kind)).unwrap_or_default().trim())
}

/// A console this process is attached to until it is dropped.
struct Console {
    input: HANDLE,
    output: HANDLE,
}

impl Console {
    fn of(process: u32) -> windows::core::Result<Self> {
        let open = |name: PCWSTR| unsafe {
            let access = GENERIC_READ.0 | GENERIC_WRITE.0;
            CreateFileW(name, access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
        };
        unsafe {
            let _ = FreeConsole();
            AttachConsole(process)?;
            // Ctrl+C pressed there meanwhile is for the assistant.
            let _ = SetConsoleCtrlHandler(None, true);
            let output = open(w!("CONOUT$")).inspect_err(|_| drop(FreeConsole()))?;
            let input = open(w!("CONIN$")).inspect_err(|_| {
                let _ = CloseHandle(output);
                let _ = FreeConsole();
            })?;
            Ok(Self { input, output })
        }
    }

    fn title(&self) -> String {
        let mut title = [0u16; 512];
        unsafe { GetConsoleTitleW(&mut title) };
        super::text(&title)
    }

    fn screen(&self) -> windows::core::Result<Screen> {
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        unsafe { GetConsoleScreenBufferInfo(self.output, &mut info)? };
        let cursor = info.dwCursorPosition;
        let first = (cursor.Y - ROWS_ABOVE).max(0);
        let last = (cursor.Y + ROWS_BELOW).min(info.dwSize.Y - 1);
        let mut rows = Vec::new();
        for y in first..=last {
            let mut cells = vec![0u16; info.dwSize.X.max(0) as usize];
            let mut read = 0;
            unsafe { ReadConsoleOutputCharacterW(self.output, &mut cells, COORD { X: 0, Y: y }, &mut read)? };
            rows.push(String::from_utf16_lossy(&cells[..read as usize]).trim_end().to_string());
        }
        Ok(Screen { rows, cursor: (cursor.X.max(0) as usize, (cursor.Y - first) as usize) })
    }

    /// Key presses, all at once, so that nothing the person types comes in between.
    fn press(&self, text: &str) -> windows::core::Result<()> {
        let keys: Vec<INPUT_RECORD> = text
            .encode_utf16()
            .flat_map(|unit| [true, false].map(|down| (unit, down)))
            .map(|(unit, down)| INPUT_RECORD {
                EventType: KEY_EVENT as u16,
                Event: INPUT_RECORD_0 {
                    KeyEvent: KEY_EVENT_RECORD {
                        bKeyDown: down.into(),
                        wRepeatCount: 1,
                        wVirtualKeyCode: if unit == 13 { 13 } else { 0 },
                        wVirtualScanCode: 0,
                        uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                        dwControlKeyState: 0,
                    },
                },
            })
            .collect();
        let mut written = 0;
        unsafe { WriteConsoleInputW(self.input, &keys, &mut written)? };
        if written as usize == keys.len() { Ok(()) } else { Err(windows::core::Error::from_thread()) }
    }

    fn wait(&self, within: Duration, mut until: impl FnMut(&Screen) -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < within {
            if self.screen().is_ok_and(|screen| until(&screen)) {
                return true;
            }
            std::thread::sleep(LOOK_EVERY);
        }
        false
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.input);
            let _ = CloseHandle(self.output);
            let _ = FreeConsole();
        }
    }
}

/// The title of the terminal an assistant runs in and how its line looks. `None` if it has no terminal, or
/// one of an administrator, which Windows keeps from us.
pub fn look(process: u32, kind: Kind) -> Option<(String, Line)> {
    let console = Console::of(process).ok()?;
    Some((console.title(), line(kind, &console.screen().ok()?)))
}

/// Writes one line of text to an assistant and sends it.
pub fn tell(process: u32, kind: Kind, text: &str) -> Result<(), Refusal> {
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(Refusal::Unsure);
    }
    let console = Console::of(process).map_err(|_| Refusal::Gone)?;
    match line(kind, &console.screen().map_err(|_| Refusal::Gone)?) {
        Line::Empty => {}
        Line::Draft => return Err(Refusal::Busy),
        Line::Asks => return Err(Refusal::Asks),
        Line::Unseen | Line::Blank => return Err(Refusal::Unsure),
    }
    console.press(text).map_err(|_| Refusal::Unsure)?;
    if !console.wait(SHOWN_WITHIN, |screen| has(kind, screen, text)) {
        return Err(Refusal::Unsure);
    }
    std::thread::sleep(BEFORE_ENTER);
    // A question may have come up meanwhile, and Enter would answer it.
    if !console.screen().is_ok_and(|screen| has(kind, &screen, text)) {
        return Err(Refusal::Asks);
    }
    console.press("\r").map_err(|_| Refusal::Unsure)?;
    if console.wait(SENT_WITHIN, |screen| !has(kind, screen, text)) { Ok(()) } else { Err(Refusal::Busy) }
}

/// Says how what was just sent goes on, until it is over, the assistant is closed or nobody listens.
pub fn follow(process: u32, kind: Kind, mut say: impl FnMut(Turn) -> bool) {
    // Held for as long as this looks: its number then stays its own.
    let Ok(assistant) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) }) else { return };
    let runs = || unsafe { WaitForSingleObject(assistant, 0) } == WAIT_TIMEOUT;
    if let Ok(console) = Console::of(process) {
        let (began, mut course) = (Instant::now(), Course::default());
        while runs() {
            std::thread::sleep(FOLLOW_EVERY);
            let Ok(screen) = console.screen() else { break };
            if let Some(turn) = course.goes_on(doing(kind, &screen), began.elapsed())
                && (!say(turn) || turn == Turn::Finished)
            {
                break;
            }
        }
    }
    let _ = unsafe { CloseHandle(assistant) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `▮` is where the cursor is.
    fn screen(rows: &[&str]) -> Screen {
        let at = rows.iter().position(|row| row.contains('▮')).expect("a cursor");
        let column = rows[at].chars().position(|ch| ch == '▮').unwrap();
        // The cursor stands on a character and takes no room.
        let rows = rows.iter().map(|row| row.replace('▮', "").trim_end().to_string()).collect();
        Screen { rows, cursor: (column, at) }
    }

    const RULE: &str = "────────────────────────────────────────────────────────────";

    #[test]
    fn claude_code_has_its_line_between_two_rules() {
        let empty = screen(&[
            " ▝▜██████▀  Haiku 5.5 · Claude Pro",
            "",
            RULE,
            "❯ ▮Try \"how does <filepath> work?\"",
            RULE,
            "  ⏸ manual mode on · ? for shortcuts",
        ]);
        assert_eq!(line(Kind::Claude, &empty), Line::Empty);
        let working = screen(&["✻ Testing… (12s · esc to interrupt)", "", RULE, "❯ ▮", RULE, "  ⏵⏵ auto mode on"]);
        assert_eq!(line(Kind::Claude, &working), Line::Empty, "it takes words while it works too");
        let draft = screen(&["", RULE, "❯ Salom▮", RULE, ""]);
        assert_eq!(line(Kind::Claude, &draft), Line::Draft);
    }

    /// As Claude Code 2.1.358 drew it.
    #[test]
    fn its_question_is_never_taken_for_the_line() {
        let asks = screen(&[
            "❯ Create the file salom.txt with the word salom in it, using the Write tool.",
            "",
            "● Write(salom.txt)",
            "",
            RULE,
            " Create file",
            " salom.txt",
            "",
            " Do you want to create salom.txt?",
            " ▮❯ 1. Yes",
            "   2. Yes, and switch to accept edits for this session (shift+tab)",
            "   3. No",
            "",
            " tab to amend · ctrl+x r to report unwanted prompt · esc to cancel",
        ]);
        assert_eq!(line(Kind::Claude, &asks), Line::Asks);
        let menu = screen(&[
            "❯ /model",
            "",
            RULE,
            "  Select model",
            "",
            "    1.  Default",
            "  ▮❯ 5.  Haiku 5.5 ✔",
            "",
            "  enter to save · esc to cancel",
        ]);
        assert_eq!(line(Kind::Claude, &menu), Line::Asks);
    }

    #[test]
    fn codex_has_its_line_after_its_own_sign() {
        let empty = screen(&["", "› ▮Ask Codex to do anything", "", "  ? for shortcuts                        100% context left"]);
        assert_eq!(line(Kind::Codex, &empty), Line::Empty);
        assert_eq!(line(Kind::Codex, &screen(&["", "› short▮", "", "  100% context left"])), Line::Draft);
        assert_eq!(line(Kind::Claude, &empty), Line::Unseen, "each only by its own sign");
    }

    /// From the pictures of its screen that Codex is tested with. The cursor may be left anywhere.
    #[test]
    fn a_question_of_codex_is_seen_wherever_the_cursor_is() {
        for at in 0..5 {
            let mut rows = [
                "  Would you like to run the following command?",
                "  $ echo hello world",
                "› 1. Yes, proceed (y)",
                "  2. Yes, and don't ask again (p)",
                "  3. No, and tell Codex what to do differently (esc)",
                "  Press enter to confirm or esc to cancel",
            ]
            .map(String::from);
            let place = rows[at].char_indices().nth(2).map_or(0, |(index, _)| index);
            rows[at].insert(place, '▮');
            assert_eq!(line(Kind::Codex, &screen(&rows.each_ref().map(String::as_str))), Line::Asks, "row {at}");
        }
    }

    #[test]
    fn another_program_has_no_line() {
        assert_eq!(line(Kind::Claude, &screen(&["PS D:\\Yozma> ▮"])), Line::Unseen);
        assert_eq!(line(Kind::Claude, &screen(&["> ▮"])), Line::Unseen, "a bare sign is not enough");
        assert_eq!(line(Kind::Claude, &screen(&["▮", "", ""])), Line::Blank);
        let shell_mode = screen(&[RULE, "! ▮", RULE, "  ! for shell mode"]);
        assert_eq!(line(Kind::Claude, &shell_mode), Line::Unseen, "what is written there would be run");
    }

    /// As Claude Code 2.1.358 drew it, and as Codex is known to.
    #[test]
    fn whether_it_works_or_is_done_is_on_its_screen() {
        let claude = |rows: &[&str]| doing(Kind::Claude, &screen(rows));
        let footer = "  ⏸ manual mode on · esc to interrupt · ← for agents";
        assert_eq!(claude(&["❯ Salom", "", RULE, "❯ ▮", RULE, footer]), Doing::Works, "before it has said anything");
        let narrow = ["✽ Moonwalking… (2s · ↓ 106 tokens)", "", RULE, "❯ ▮", RULE, "  ⏸ manual mode on"];
        assert_eq!(claude(&narrow), Doing::Works, "where the footer has no room for it");
        let done =
            ["● Fayl yaratildi.", "", "✻ Crunched for 3s · done 10:22 AM", "", RULE, "❯ ▮", RULE, "  ⏸ manual mode on · ? for shortcuts"];
        assert_eq!(claude(&done), Doing::Rests);
        let quoted = ["● Pastda “esc to interrupt” turadi", "", "✻ Baked for 1s", "", RULE, "❯ ▮", RULE, "  ? for shortcuts"];
        assert_eq!(claude(&quoted), Doing::Rests, "its answer may speak of it");
        assert_eq!(claude(&[RULE, " Do you want to create salom.txt?", " ▮❯ 1. Yes", "   2. No", " esc to cancel"]), Doing::Asks);
        assert_eq!(claude(&["PS D:\\Yozma> ▮"]), Doing::Unclear);
        let codex = |status: &str| doing(Kind::Codex, &screen(&[status, "", "› ▮Ask Codex to do anything", "", "  ? for shortcuts"]));
        assert_eq!(codex("• Working (5s • esc to interrupt)"), Doing::Works);
        assert_eq!(codex("• Ran the tests: all passed."), Doing::Rests);
    }

    #[test]
    fn each_turn_is_told_once_and_only_when_it_has_lasted() {
        let mut course = Course::default();
        let mut told = Vec::new();
        let steps = [
            // Sent, but not begun yet.
            (0, Doing::Rests),
            (500, Doing::Works),
            (3_000, Doing::Rests),
            (3_500, Doing::Works),
            // Answered at once by someone who sits there.
            (4_000, Doing::Asks),
            (8_000, Doing::Works),
            (9_000, Doing::Asks),
            (14_500, Doing::Asks),
            (15_000, Doing::Asks),
            (20_000, Doing::Asks),
            (21_000, Doing::Works),
            (30_000, Doing::Asks),
            (36_000, Doing::Asks),
            (37_000, Doing::Rests),
            (38_500, Doing::Rests),
            (39_000, Doing::Rests),
        ];
        for (at, doing) in steps {
            told.extend(course.goes_on(doing, Duration::from_millis(at)).map(|turn| (at, turn)));
        }
        assert_eq!(told, [(15_000, Turn::Asks), (36_000, Turn::Asks), (39_000, Turn::Finished)]);
    }

    #[test]
    fn enter_follows_only_the_very_words() {
        let words = "Testlarni yurit, yiqilganini tuzat";
        let with = |row: &str| screen(&["", RULE, row, RULE, ""]);
        assert!(has(Kind::Claude, &with("❯ Testlarni yurit, yiqilganini tuzat▮"), words));
        assert!(!has(Kind::Claude, &with("❯ Testlarni yurit, yiqilganini tuzatham▮"), words), "a letter of the person's own got in");
        assert!(!has(Kind::Claude, &with("❯ lani yurit▮"), words), "taken as commands, as in Vim mode");
        assert!(!has(Kind::Claude, &with("❯ ▮"), words));
        assert!(has(Kind::Claude, &with("❯ [Pasted text #1]▮"), words));
    }

    #[test]
    fn a_text_of_several_rows_is_known_by_its_first() {
        let words = "Testlarni yurit va yiqilganlarining hammasini birma-bir tuzatib chiq, keyin menga ayt";
        let long =
            screen(&["", RULE, "❯ Testlarni yurit va yiqilganlarining hammasini birma-bir", "  tuzatib chiq, keyin menga ayt▮", RULE, ""]);
        assert!(has(Kind::Claude, &long, words));
        let codex = screen(&["", "› Testlarni yurit va yiqilganlarining hammasini birma-bir", "  tuzatib chiq, keyin menga ayt▮", ""]);
        assert!(has(Kind::Codex, &codex, words));
        let asks = screen(&["❯ Testlarni yurit va yiqilganlarining hammasini birma-bir", "", RULE, " Run it?", " ▮❯ 1. Yes", "   2. No"]);
        assert!(!has(Kind::Claude, &asks, words), "above a question it is only the record of what was said");
    }
}
