//! Talking to the coding assistants that are open, Claude Code and Codex: which they are, and handing them
//! what was said. Off until the person turns it on.
//!
//! A terminal is written to by this same program started once more with `--tell`, which attaches to it, does
//! that one thing and ends (see `yozma_win::assistants::terminal`). What to write goes over its input, so the
//! words are in no list of running programs.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use yozma_core::{Assistant, ErrorCode};
use yozma_store::Store;
use yozma_win::assistants::terminal::{self, Line};
use yozma_win::assistants::{Kind, Open, Place, Refusal, open, window};
use yozma_win::hook::Hotkey;

use crate::{ASSISTANT_KEY_SETTING, ASSISTANT_VOICE_SETTING, DEFAULT_ASSISTANT_KEY};

/// How this program is started to write to a terminal.
pub const ARGUMENT: &str = "--tell";

/// Longer than either may take. A terminal or a window that hangs must not hang Yozma.
const PATIENCE: Duration = Duration::from_secs(8);
const LOOKED_WITHIN: Duration = Duration::from_secs(2);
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
    Look { terminals: Vec<(u32, Who)> },
    Tell { process: u32, who: Who, text: String },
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
}

/// `Yozma --tell`: one errand on the input, one report on the output.
pub fn run_errand() {
    let mut asked = String::new();
    if std::io::stdin().take(MAX_MESSAGE_BYTES).read_to_string(&mut asked).is_err() {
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
        Err(_) => return,
    };
    let _ = std::io::stdout().write_all(serde_json::to_string(&report).expect("a report is plain data").as_bytes());
}

fn send(errand: &Errand, within: Duration) -> Option<Report> {
    let mut helper = Command::new(std::env::current_exe().ok()?)
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .inspect_err(|error| log::warn!("could not start the part that writes to terminals: {error}"))
        .ok()?;
    let (mut input, mut output) = (helper.stdin.take()?, helper.stdout.take()?);
    let written = input.write_all(serde_json::to_string(errand).ok()?.as_bytes());
    // Closed, it knows that this is all.
    drop(input);
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut report = String::new();
        let _ = output.read_to_string(&mut report);
        let _ = done.send(report);
    });
    let report = written.ok().and_then(|()| answer.recv_timeout(within).ok());
    if report.is_none() {
        log::warn!("the part that writes to terminals did not answer");
        let _ = helper.kill();
    }
    let _ = helper.wait();
    serde_json::from_str(&report?).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Terminal(u32),
    App(isize),
}

/// The assistants found at the last press, and the way to each.
#[derive(Debug, Clone, Default)]
pub(crate) struct Talk {
    found: Arc<Mutex<Vec<(Kind, Spot)>>>,
}

impl Talk {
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
            Some((kind, Spot::Terminal(process))) => match send(&Errand::Tell { process, who: kind.into(), text: text.into() }, PATIENCE) {
                Some(Report::Sent) => Ok(()),
                Some(Report::Gone) => Err(ErrorCode::AssistantGone),
                Some(Report::Asks) => Err(ErrorCode::AssistantAsks),
                Some(Report::Busy) => Err(ErrorCode::AssistantBusy),
                Some(Report::Unsure | Report::Seen { .. }) | None => Err(ErrorCode::AssistantUnsure),
            },
            Some((_, Spot::App(app))) => {
                // An app that does not answer keeps that thread, not this one.
                let (done, answer) = mpsc::channel();
                let text = text.to_string();
                std::thread::spawn(move || {
                    let _ = done.send(window::tell(app, &text));
                });
                answer.recv_timeout(PATIENCE).unwrap_or(Err(Refusal::Unsure)).map_err(code)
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

/// A trial by hand, with the whole way from finding to sending.
#[doc(hidden)]
pub fn try_out(name: &str, text: &str) -> String {
    only_terminals();
    let talk = Talk::default();
    let here = look_around();
    let Some((kind, _)) = here.iter().find(|(kind, _)| assistant(*kind).name().to_lowercase().starts_with(name)) else {
        return format!("no {name} in a terminal: {here:?}");
    };
    let to = assistant(*kind);
    *talk.found.lock().unwrap() = here;
    format!("{}: {:?}", to.name(), talk.tell(to, text))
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
        Place::Terminal { processes, title } => {
            let here = || processes.iter().filter_map(|process| seen.iter().find(|terminal| terminal.process == *process));
            here().find(|terminal| terminal.title == *title).or_else(|| here().next()).map(|terminal| Spot::Terminal(terminal.process))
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
        Open { kind: Kind::Claude, place: Place::Terminal { processes: processes.to_vec(), title: title.into() } }
    }

    #[test]
    fn of_several_tabs_the_one_in_front_is_meant() {
        let window = terminal_window(&[3, 2, 1], "tuzatish");
        let tabs = [seen(1, "tuzatish"), seen(2, "testlar"), seen(3, "sayt")];
        assert_eq!(spot(&window, &tabs, |_| None), Some(Spot::Terminal(1)));
        let editor = terminal_window(&[3, 2, 1], "main.rs");
        assert_eq!(spot(&editor, &tabs, |_| None), Some(Spot::Terminal(3)), "an editor's title says nothing: the newest");
    }

    #[test]
    fn one_with_nothing_on_its_screen_is_not_there() {
        assert_eq!(spot(&terminal_window(&[3], "x"), &[], |_| None), None);
        assert_eq!(spot(&terminal_window(&[3, 2], "x"), &[seen(2, "y")], |_| None), Some(Spot::Terminal(2)));
    }

    #[test]
    fn the_app_counts_unless_it_shows_a_chat() {
        let app = Open { kind: Kind::Claude, place: Place::App { window: 5 } };
        assert_eq!(spot(&app, &[], |_| Some(true)), Some(Spot::App(5)));
        assert_eq!(spot(&app, &[], |_| None), Some(Spot::App(5)));
        assert_eq!(spot(&app, &[], |_| Some(false)), None);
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
