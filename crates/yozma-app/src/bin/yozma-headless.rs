//! The whole app with no WebView, for testing and measuring.
//!
//!     yozma-headless [--wav a.wav,b.wav] [--fake "text"] [--data-dir dir] [--seconds n] [--control-file f]
//!                    [--api url --fake-login person]
//!     yozma-headless --report [--data-dir dir] [--show-text] [--last n]
//!     yozma-headless --say claude|codex "words" [n]  to one that is open in a terminal, with no speech, and
//!                                                    what the bar would say in the n seconds after
//!
//! With `--wav` the clips play in turn instead of the microphone, so nobody has to speak.
//! Press Caps Lock (or run the `caps_press` example) to dictate. Writing a word such as `undo`
//! to the control file presses that bar button.
//!
//! Tokens come from the key in the local `.env`, unless `--api` names a backend in fake sign-in
//! mode. The sign-in then lasts for this run only and the real one on this machine is untouched.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yozma_app::{App, AppConfig, AudioChoice, BarAction, CredentialChoice, Provider, SttChoice, open_store};

struct Args {
    wav: Vec<PathBuf>,
    fake: Option<String>,
    api: Option<String>,
    fake_login: Option<String>,
    data_dir: PathBuf,
    seconds: Option<u64>,
    control_file: Option<PathBuf>,
    report: bool,
    show_text: bool,
    last: u32,
}

fn parse_args() -> Args {
    let mut args = Args {
        wav: Vec::new(),
        fake: None,
        api: None,
        fake_login: None,
        data_dir: AppConfig::default_data_dir(),
        seconds: None,
        control_file: None,
        report: false,
        show_text: false,
        last: 20,
    };
    let mut raw = std::env::args().skip(1);
    while let Some(flag) = raw.next() {
        let mut value = || raw.next().unwrap_or_else(|| panic!("{flag} needs a value"));
        match flag.as_str() {
            "--wav" => args.wav = value().split(',').map(PathBuf::from).collect(),
            "--fake" => args.fake = Some(value()),
            "--api" => args.api = Some(value()),
            "--fake-login" => args.fake_login = Some(value()),
            "--data-dir" => args.data_dir = PathBuf::from(value()),
            "--seconds" => args.seconds = value().parse().ok(),
            "--control-file" => args.control_file = Some(PathBuf::from(value())),
            "--last" => args.last = value().parse().unwrap_or(20),
            "--report" => args.report = true,
            "--show-text" => args.show_text = true,
            other => panic!("unknown flag {other}"),
        }
    }
    args
}

fn report(args: &Args) {
    // Numbers only, which need no key. The runs this reports on use a key of their own anyway.
    let store = open_store(&args.data_dir, CredentialChoice::Memory).expect("opening the database");
    let summary = store.latency_summary(args.last).expect("reading latency");
    println!("release to text, last {} dictations: p50 {} ms, p95 {} ms", summary.count, summary.p50_ms, summary.p95_ms);
    for row in store.history(args.last).expect("reading history") {
        let text = if args.show_text { row.text.as_deref().unwrap_or("") } else { "" };
        println!(
            "{} {:<9} {:>4} words {:<8} {:>6} ms {} {text}",
            row.started_at_ms,
            row.state,
            row.word_count,
            row.app_category,
            row.release_to_text_ms.map_or("-".to_string(), |ms| ms.to_string()),
            row.error_code.as_deref().unwrap_or(""),
        );
    }
}

fn main() {
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(yozma_app::talk::ARGUMENT) {
        return yozma_app::talk::run_errand();
    }
    if std::env::args().nth(1).as_deref() == Some(yozma_app::assistants::signals::ARGUMENT) {
        return yozma_app::assistants::signals::pass_on();
    }
    #[cfg(windows)]
    if let [_, flag, name, words, seconds @ ..] = std::env::args().collect::<Vec<_>>().as_slice()
        && flag == "--say"
    {
        let seconds = seconds.first().and_then(|seconds| seconds.parse().ok()).unwrap_or(0);
        return println!("{}", yozma_app::talk::try_out(name, words, seconds));
    }
    #[cfg(windows)]
    yozma_app::talk::only_terminals();
    let args = parse_args();
    if args.report {
        report(&args);
        return;
    }

    let stt = match (args.fake, args.api) {
        (Some(text), _) => SttChoice::Fake(text),
        (None, Some(url)) => SttChoice::Backend { url },
        (None, None) => SttChoice::LocalKey,
    };
    let config = AppConfig {
        data_dir: args.data_dir,
        audio: if args.wav.is_empty() { AudioChoice::Mic } else { AudioChoice::Wav(args.wav) },
        stt,
        credentials: CredentialChoice::Memory,
    };
    let app = match App::start(config) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    if let (Some(person), Some(cloud)) = (args.fake_login, app.cloud()) {
        match cloud.sign_in_fake(Provider::Google, &person) {
            Ok(()) => println!("signed in as {person}"),
            Err(problem) => {
                eprintln!("{problem}");
                std::process::exit(1);
            }
        }
    }
    println!("ready");
    let started = Instant::now();
    while args.seconds.is_none_or(|seconds| started.elapsed() < Duration::from_secs(seconds)) {
        if let Some(path) = &args.control_file {
            press_requested_button(&app, path);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(app);
    println!("stopped");
}

/// Lets a test press bar buttons without moving the real mouse over someone's desktop.
fn press_requested_button(app: &App, path: &Path) {
    let Ok(command) = std::fs::read_to_string(path) else { return };
    let _ = std::fs::remove_file(path);
    let action = match command.trim() {
        "undo" => BarAction::UndoInsert,
        "original" => BarAction::RestoreOriginal,
        "undo-cancel" => BarAction::UndoCancel,
        "retry" => BarAction::Retry,
        "copy" => BarAction::Copy,
        "dismiss" => BarAction::Dismiss,
        other => {
            eprintln!("unknown control command {other}");
            return;
        }
    };
    app.press_bar_button(action);
}
