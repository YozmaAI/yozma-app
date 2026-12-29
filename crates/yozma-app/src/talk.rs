//! Talking to the coding assistants that are open, Claude Code and Codex: which they are, and handing them
//! what was said. Off until the person turns it on.
//!
//! A terminal is written to by this same program started once more with `--tell`, which attaches to it, does
//! that one thing and ends (see `yozma_win::assistants::terminal`). What to write goes over its input, so the
//! words are in no list of running programs.
//!
//! What was sent is then followed, and the bar says when it is done or waits for the person: in a terminal
//! by its screen, in the Claude app by what Claude Code itself tells (`assistants::signals`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use yozma_core::engine::EngineEvent;
use yozma_core::ports::Notice;
use yozma_core::{Assistant, ErrorCode, Turn};
use yozma_store::Store;
use yozma_win::assistants::terminal::{self, Line};
use yozma_win::assistants::{self as found, Kind, Open, Place, Refusal, open, window};
use yozma_win::hook::Hotkey;

use crate::assistants::signals::{Event, Signal};
use crate::{ASSISTANT_KEY_SETTING, ASSISTANT_VOICE_SETTING, DEFAULT_ASSISTANT_KEY};

/// How this program is started to write to a terminal.
pub const ARGUMENT: &str = "--tell";

/// Longer than either may take. A terminal or a window that hangs must not hang Yozma.
const PATIENCE: Duration = Duration::from_secs(8);
const LOOKED_WITHIN: Duration = Duration::from_secs(2);
/// Claude Code says that it has begun right after Enter, or, if it was still at something else, right after
/// that has ended. At any other time it is about something else.
const BEGUN_WITHIN: Duration = Duration::from_secs(10);
const NEXT_WITHIN: Duration = Duration::from_secs(3);
/// Someone's whole five minutes is a tenth of it.
const MAX_MESSAGE_BYTES: u64 = 64 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The key to talk with, while that is on.
pub fn key(store: &Store) -> Option<Hotkey> {
    let setting = |key| store.hub_setting(key).ok().flatten();
    if setting(ASSISTANT_VOICE_SETTING).as_deref() != Some("on") {
        return None;
    }
    Hotkey::parse(setting(ASSISTANT_KEY_SETTING).as_deref().unwrap_or(DEFAULT_ASSISTANT_KEY))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Who {
    Claude,
    Codex,
}

impl From<Kind> for Who {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Claude => Who::Claude,
            Kind::Codex => Who::Codex,
        }
    }
}

impl From<Who> for Kind {
    fn from(who: Who) -> Self {
        match who {
            Who::Claude => Kind::Claude,
            Who::Codex => Kind::Codex,
        }
    }
}

fn assistant(kind: Kind) -> Assistant {
    match kind {
        Kind::Claude => Assistant::Claude,
        Kind::Codex => Assistant::Codex,
    }
}

fn code(refusal: Refusal) -> ErrorCode {
    match refusal {
        Refusal::Gone => ErrorCode::AssistantGone,
        Refusal::Asks => ErrorCode::AssistantAsks,
        Refusal::Busy => ErrorCode::AssistantBusy,
        Refusal::Unsure => ErrorCode::AssistantUnsure,
    }
}

/// What the other process is to do.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Errand {
    Look {
        terminals: Vec<(u32, Who)>,
    },
    Tell {
        process: u32,
        who: Who,
        text: String,
    },
    /// Reports each turn on a line of its own, until it is over or the input is closed.
    Follow {
        process: u32,
        who: Who,
    },
}

/// One terminal in which there is an assistant to talk to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Terminal {
    process: u32,
    title: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Report {
    Seen { terminals: Vec<Terminal> },
    Sent,
    Gone,
    Asks,
    Busy,
    Unsure,
    Finished,
    Waits,
}

fn say(report: &Report) -> bool {
    let mut output = std::io::stdout().lock();
    writeln!(output, "{}", serde_json::to_string(report).expect("a report is plain data")).and_then(|()| output.flush()).is_ok()
}

/// `Yozma --tell`: one errand on the first line of the input, the report on the output.
pub fn run_errand() {
    let mut asked = String::new();
    if std::io::stdin().lock().take(MAX_MESSAGE_BYTES).read_line(&mut asked).is_err() {
        return;
    }
    let report = match serde_json::from_str::<Errand>(&asked) {
        Ok(Errand::Look { terminals }) => Report::Seen {
            terminals: terminals
                .into_iter()
                .filter_map(|(process, who)| {
                    let (title, line) = terminal::look(process, who.into())?;
                    // One a program has started for itself has a terminal with nothing on it.
                    (line != Line::Blank).then_some(Terminal { process, title })
                })
                .collect(),
        },
        Ok(Errand::Tell { process, who, text }) => match terminal::tell(process, who.into(), &text) {
            Ok(()) => Report::Sent,
            Err(Refusal::Gone) => Report::Gone,
            Err(Refusal::Asks) => Report::Asks,
            Err(Refusal::Busy) => Report::Busy,
            Err(Refusal::Unsure) => Report::Unsure,
        },
        Ok(Errand::Follow { process, who }) => {
            // Yozma closes the input when it has no more use for this, or is gone itself.
            std::thread::spawn(|| {
                let _ = std::io::stdin().read_to_end(&mut Vec::new());
                std::process::exit(0);
            });
            return terminal::follow(process, who.into(), |turn| {
                say(match turn {
                    found::Turn::Finished => &Report::Finished,
                    found::Turn::Asks => &Report::Waits,
                })
            });
        }
        Err(_) => return,
    };
    say(&report);
}

/// Starts this program once more and gives it the errand. Whoever drops the input ends it.
fn start(errand: &Errand) -> Option<(Child, ChildStdin, ChildStdout)> {
    let mut helper = Command::new(std::env::current_exe().ok()?)
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .inspect_err(|error| log::warn!("could not start the part that writes to terminals: {error}"))
        .ok()?;
    let (mut input, output) = (helper.stdin.take()?, helper.stdout.take()?);
    if writeln!(input, "{}", serde_json::to_string(errand).ok()?).is_err() {
        let _ = helper.kill();
        let _ = helper.wait();
        return None;
    }
    Some((helper, input, output))
}

fn send(errand: &Errand, within: Duration) -> Option<Report> {
    let (mut helper, input, mut output) = start(errand)?;
    // Closed, it knows that this is all.
    drop(input);
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut report = String::new();
        let _ = output.read_to_string(&mut report);
        let _ = done.send(report);
    });
    let report = answer.recv_timeout(within).ok();
    if report.is_none() {
        log::warn!("the part that writes to terminals did not answer");
        let _ = helper.kill();
    }
    let _ = helper.wait();
    serde_json::from_str(&report?).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Terminal { process: u32, window: isize },
    App(isize),
}

/// Said to Claude Code in its app, and not over yet.
#[derive(Debug)]
struct Awaited {
    window: isize,
    /// The one that begins until then is it.
    begins_by: Instant,
    turn: Option<String>,
}

impl Awaited {
    /// How it goes on, if the signal is about this.
    fn hears(&mut self, signal: &Signal, now: Instant) -> Option<Turn> {
        if signal.event == Event::Began {
            if self.turn.is_none() && now < self.begins_by {
                self.turn = Some(signal.turn.clone());
            }
            return None;
        }
        let turn = match signal.event {
            Event::Began => return None,
            Event::Finished => Turn::Finished,
            Event::Asks => Turn::Asks,
            Event::Failed => Turn::Failed,
        };
        if self.turn.is_none() && turn != Turn::Asks {
            self.begins_by = self.begins_by.max(now + NEXT_WITHIN);
        }
        (self.turn.as_ref() == Some(&signal.turn)).then_some(turn)
    }
}

/// The assistants found at the last press and the way to each, and what was sent and is not over.
#[derive(Debug, Clone, Default)]
pub(crate) struct Talk {
    found: Arc<Mutex<Vec<(Kind, Spot)>>>,
    engine: Option<mpsc::Sender<EngineEvent>>,
    /// Those that look at a terminal, by the assistant in it. Without its input it ends by itself.
    followed: Arc<Mutex<HashMap<u32, ChildStdin>>>,
    awaited: Arc<Mutex<Option<Awaited>>>,
    /// The window of the one the bar has spoken of last.
    spoken_of: Arc<Mutex<Option<isize>>>,
}

impl Talk {
    pub fn new(engine: mpsc::Sender<EngineEvent>) -> Self {
        Self { engine: Some(engine), ..Self::default() }
    }

    /// Says on the bar how it goes on, unless the person is looking at it.
    fn turned(&self, who: Assistant, window: isize, turn: Turn) {
        let is_seen = window::is_looked_at(window);
        log::info!("{}: {turn:?}{}", who.name(), if is_seen { ", seen" } else { "" });
        if let Some(engine) = self.engine.as_ref().filter(|_| !is_seen) {
            *self.spoken_of.lock().unwrap() = Some(window);
            let _ = engine.send(EngineEvent::Announce(Notice::Turned(who, turn)));
        }
    }

    /// The button on the bar.
    pub fn show(&self) {
        if let Some(window) = self.spoken_of.lock().unwrap().take() {
            // It takes a moment, and the bar is waiting.
            std::thread::spawn(move || window::show(window));
        }
    }

    fn follow(&self, kind: Kind, process: u32, window: isize) {
        // Of two things sent one after another, the end of both is what counts.
        self.followed.lock().unwrap().remove(&process);
        let Some((mut helper, input, output)) = start(&Errand::Follow { process, who: kind.into() }) else { return };
        self.followed.lock().unwrap().insert(process, input);
        let talk = self.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(Report::Finished) => talk.turned(assistant(kind), window, Turn::Finished),
                    Ok(Report::Waits) => talk.turned(assistant(kind), window, Turn::Asks),
                    _ => {}
                }
            }
            let _ = helper.wait();
        });
    }

    /// Claude Code has told of itself. Only what was said to it by voice is of interest.
    pub fn hears(&self, signal: &Signal) {
        let mut awaited = self.awaited.lock().unwrap();
        let Some((window, turn)) = awaited.as_mut().and_then(|one| Some((one.window, one.hears(signal, Instant::now())?))) else { return };
        if turn != Turn::Asks {
            *awaited = None;
        }
        drop(awaited);
        self.turned(Assistant::Claude, window, turn);
    }

    /// Looks for them on a thread of its own and names them, the last used first.
    pub fn find(&self, found: Box<dyn FnOnce(Vec<Assistant>) + Send>) {
        let spots = self.found.clone();
        std::thread::spawn(move || {
            let here = look_around();
            let names = here.iter().map(|(kind, _)| assistant(*kind)).collect::<Vec<_>>();
            log::info!("open assistants: {}", names.iter().map(|who| who.name()).collect::<Vec<_>>().join(", "));
            *spots.lock().unwrap() = here;
            found(names);
        });
    }

    pub fn tell(&self, to: Assistant, text: &str) -> Result<(), ErrorCode> {
        let spot = self.found.lock().unwrap().iter().find(|(kind, _)| assistant(*kind) == to).copied();
        match spot {
            None => Err(ErrorCode::AssistantGone),
            Some((kind, Spot::Terminal { process, window })) => {
                match send(&Errand::Tell { process, who: kind.into(), text: text.into() }, PATIENCE) {
                    Some(Report::Sent) => {
                        self.follow(kind, process, window);
                        Ok(())
                    }
                    Some(Report::Gone) => Err(ErrorCode::AssistantGone),
                    Some(Report::Asks) => Err(ErrorCode::AssistantAsks),
                    Some(Report::Busy) => Err(ErrorCode::AssistantBusy),
                    Some(Report::Unsure | Report::Seen { .. } | Report::Finished | Report::Waits) | None => Err(ErrorCode::AssistantUnsure),
                }
            }
            Some((_, Spot::App(app))) => {
                // Before it is sent: it says that it has begun at once.
                *self.awaited.lock().unwrap() = Some(Awaited { window: app, begins_by: Instant::now() + BEGUN_WITHIN, turn: None });
                // An app that does not answer keeps that thread, not this one.
                let (done, answer) = mpsc::channel();
                let text = text.to_string();
                std::thread::spawn(move || {
                    let _ = done.send(window::tell(app, &text));
                });
                let told = answer.recv_timeout(PATIENCE).unwrap_or(Err(Refusal::Unsure)).map_err(code);
                if told.is_err() {
                    *self.awaited.lock().unwrap() = None;
                }
                told
            }
        }
    }
}

/// Set by the headless runner: what is tried out must not end up in a conversation someone has in the app.
static ONLY_TERMINALS: AtomicBool = AtomicBool::new(false);

#[doc(hidden)]
pub fn only_terminals() {
    ONLY_TERMINALS.store(true, Ordering::SeqCst);
}

/// A trial by hand, with the whole way from finding to sending, and what the bar would say in the seconds after.
#[doc(hidden)]
pub fn try_out(name: &str, text: &str, seconds: u64) -> String {
    only_terminals();
    let (engine, events) = mpsc::channel();
    let talk = Talk::new(engine);
    let here = look_around();
    let Some((kind, _)) = here.iter().find(|(kind, _)| assistant(*kind).name().to_lowercase().starts_with(name)) else {
        return format!("no {name} in a terminal: {here:?}");
    };
    let to = assistant(*kind);
    *talk.found.lock().unwrap() = here;
    let began = Instant::now();
    let mut said = format!("{}: {:?}", to.name(), talk.tell(to, text));
    while let Ok(event) = events.recv_timeout(Duration::from_secs(seconds).saturating_sub(began.elapsed())) {
        if let EngineEvent::Announce(Notice::Turned(who, turn)) = event {
            said += &format!("\n{:.1} s: {} {turn:?}", began.elapsed().as_secs_f32(), who.name());
        }
    }
    said
}

fn look_around() -> Vec<(Kind, Spot)> {
    let mut all = open();
    if ONLY_TERMINALS.load(Ordering::SeqCst) {
        all.retain(|one| matches!(one.place, Place::Terminal { .. }));
    }
    let terminals: Vec<(u32, Who)> = all
        .iter()
        .filter_map(|one| match &one.place {
            Place::Terminal { processes, .. } => Some(processes.iter().map(|process| (*process, one.kind.into()))),
            Place::App { .. } => None,
        })
        .flatten()
        .collect();
    let seen = if terminals.is_empty() {
        Vec::new()
    } else {
        match send(&Errand::Look { terminals }, LOOKED_WITHIN) {
            Some(Report::Seen { terminals }) => terminals,
            _ => Vec::new(),
        }
    };
    all.iter().filter_map(|one| Some((one.kind, spot(one, &seen, window::shows_code)?))).collect()
}

/// Which of the tabs of a terminal is meant: the one in front, whose title its window has. Failing that the
/// assistant that was started last.
fn spot(open: &Open, seen: &[Terminal], shows_code: impl Fn(isize) -> Option<bool>) -> Option<Spot> {
    match &open.place {
        // One that shows a chat is left out. One that does not tell is asked again when it is in front.
        Place::App { window } => (shows_code(*window) != Some(false)).then_some(Spot::App(*window)),
        Place::Terminal { processes, window, title } => {
            let here = || processes.iter().filter_map(|process| seen.iter().find(|terminal| terminal.process == *process));
            here()
                .find(|terminal| terminal.title == *title)
                .or_else(|| here().next())
                .map(|terminal| Spot::Terminal { process: terminal.process, window: *window })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(process: u32, title: &str) -> Terminal {
        Terminal { process, title: title.into() }
    }

    fn terminal_window(processes: &[u32], title: &str) -> Open {
        Open { kind: Kind::Claude, place: Place::Terminal { processes: processes.to_vec(), window: 9, title: title.into() } }
    }

    #[test]
    fn of_several_tabs_the_one_in_front_is_meant() {
        let window = terminal_window(&[3, 2, 1], "tuzatish");
        let tabs = [seen(1, "tuzatish"), seen(2, "testlar"), seen(3, "sayt")];
        assert_eq!(spot(&window, &tabs, |_| None), Some(Spot::Terminal { process: 1, window: 9 }));
        let editor = terminal_window(&[3, 2, 1], "main.rs");
        assert_eq!(
            spot(&editor, &tabs, |_| None),
            Some(Spot::Terminal { process: 3, window: 9 }),
            "an editor's title says nothing: the newest"
        );
    }

    #[test]
    fn one_with_nothing_on_its_screen_is_not_there() {
        assert_eq!(spot(&terminal_window(&[3], "x"), &[], |_| None), None);
        assert_eq!(spot(&terminal_window(&[3, 2], "x"), &[seen(2, "y")], |_| None), Some(Spot::Terminal { process: 2, window: 9 }));
    }

    #[test]
    fn the_app_counts_unless_it_shows_a_chat() {
        let app = Open { kind: Kind::Claude, place: Place::App { window: 5 } };
        assert_eq!(spot(&app, &[], |_| Some(true)), Some(Spot::App(5)));
        assert_eq!(spot(&app, &[], |_| None), Some(Spot::App(5)));
        assert_eq!(spot(&app, &[], |_| Some(false)), None);
    }

    #[test]
    fn the_app_is_heard_only_about_what_was_said_to_it() {
        let signal = |event: Event, turn: &str| Signal { event, turn: turn.into() };
        let sent = Instant::now();
        let hear = |awaited: &mut Awaited, seconds: u64, event: Event, turn: &str| {
            awaited.hears(&signal(event, turn), sent + Duration::from_secs(seconds))
        };
        let new = || Awaited { window: 5, begins_by: sent + BEGUN_WITHIN, turn: None };
        let mut awaited = new();
        assert_eq!(hear(&mut awaited, 1, Event::Began, "ours"), None);
        assert_eq!(hear(&mut awaited, 2, Event::Began, "next"), None, "another conversation");
        assert_eq!(hear(&mut awaited, 3, Event::Finished, "next"), None);
        assert_eq!(hear(&mut awaited, 60, Event::Asks, "ours"), Some(Turn::Asks));
        assert_eq!(hear(&mut awaited, 90, Event::Finished, "ours"), Some(Turn::Finished));
        // Said while it was at something else: it waits its turn.
        let mut awaited = new();
        assert_eq!(hear(&mut awaited, 300, Event::Finished, "before"), None);
        assert_eq!(hear(&mut awaited, 301, Event::Began, "ours"), None);
        assert_eq!(hear(&mut awaited, 400, Event::Failed, "ours"), Some(Turn::Failed));
        // Never heard of, and then something typed much later.
        let mut awaited = new();
        assert_eq!(hear(&mut awaited, 300, Event::Began, "late"), None);
        assert_eq!(hear(&mut awaited, 310, Event::Finished, "late"), None);
    }

    #[test]
    fn an_errand_and_its_report_survive_the_way() {
        let errand = Errand::Tell { process: 7, who: Who::Codex, text: "Testlarni \"yurit\", oʻn ikki ta".into() };
        assert_eq!(serde_json::from_str::<Errand>(&serde_json::to_string(&errand).unwrap()).unwrap(), errand);
        for report in [Report::Seen { terminals: vec![seen(1, "ғалати ş")] }, Report::Sent, Report::Asks] {
            assert_eq!(serde_json::from_str::<Report>(&serde_json::to_string(&report).unwrap()).unwrap(), report);
        }
    }
}
