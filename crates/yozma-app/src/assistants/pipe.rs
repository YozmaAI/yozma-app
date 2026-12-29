//! From the process an assistant started to the running app: one line of JSON there, one line back.

use super::signals::Signal;
use super::{Asked, Told, answers};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::runtime::Handle;
use yozma_store::Store;

const MAX_ASKED_BYTES: u64 = 16 * 1024;
const MAX_TOLD_BYTES: u64 = 1024 * 1024;
/// The app takes the next question while it answers one; between the two there is briefly no pipe.
const ATTEMPTS: u32 = 10;
const PAUSE: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(5);

const CLOSED: &str = "Yozma is not running on this computer, so its meetings cannot be read. Ask the person to open Yozma and try again.";

fn exchange(mut stream: impl Read + Write, asked: &Asked) -> std::io::Result<Told> {
    let mut line = serde_json::to_string(asked)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;
    let mut back = String::new();
    BufReader::new(stream.take(MAX_TOLD_BYTES)).read_line(&mut back)?;
    Ok(serde_json::from_str(&back)?)
}

/// Asks the running app.
pub(super) fn ask_app(asked: &Asked) -> Told {
    for attempt in 1..=ATTEMPTS {
        if let Ok(stream) = open() {
            return exchange(stream, asked).unwrap_or_else(|_| Told::refusal("Yozma did not answer. Try again."));
        }
        if attempt < ATTEMPTS {
            std::thread::sleep(PAUSE);
        }
    }
    Told::refusal(CLOSED)
}

/// Lets the running app know something. Without one there is nobody to tell.
pub(super) fn notify(asked: &Asked) {
    for _ in 0..3 {
        if let Ok(stream) = open() {
            let _ = exchange(stream, asked);
            return;
        }
        std::thread::sleep(PAUSE);
    }
}

/// Takes one question from `stream` and answers it. A signal is passed on.
async fn serve_one(stream: impl AsyncRead + AsyncWrite + Unpin, store: Store, on_signal: impl Fn(Signal)) {
    let (read, mut write) = tokio::io::split(stream);
    let mut read = tokio::io::BufReader::new(read.take(MAX_ASKED_BYTES));
    let mut line = String::new();
    let Ok(Ok(_)) = tokio::time::timeout(PATIENCE, read.read_line(&mut line)).await else { return };
    let Ok(asked) = serde_json::from_str::<Asked>(&line) else {
        log::warn!("an unreadable question from an assistant");
        return;
    };
    let told = if let Some(signal) = Signal::from_asked(&asked) {
        on_signal(signal);
        Told { text: String::new(), refused: false }
    } else {
        // Meetings are opened for it: not where the app's other work waits its turn.
        let told = tokio::task::spawn_blocking(move || answers::answer(&store, &asked, yozma_calendar::utc_offset_minutes)).await;
        told.unwrap_or_else(|_| Told::refusal("Yozma could not read the meetings."))
    };
    let mut line = serde_json::to_string(&told).expect("an answer is plain data");
    line.push('\n');
    if write.write_all(line.as_bytes()).await.is_ok() && write.flush().await.is_ok() {
        // Closed here first, what is still on its way could be lost.
        let _ = tokio::time::timeout(PATIENCE, read.read_line(&mut String::new())).await;
    }
}

#[cfg(windows)]
fn name() -> String {
    // Pipe names are shared by everyone on the machine, and each Windows user runs their own app.
    let user = std::env::var("USERNAME").unwrap_or_default();
    let test = if cfg!(test) { format!("-test-{}", std::process::id()) } else { String::new() };
    format!(r"\\.\pipe\YozmaAssistants-{user}{test}")
}

/// Another Windows user may only read from a pipe of ours, and nothing is said to who asks nothing.
#[cfg(windows)]
fn open() -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).write(true).open(name())
}

/// Answers the assistants for as long as the app runs.
#[cfg(windows)]
pub fn listen(runtime: &Handle, store: Store, on_signal: impl Fn(Signal) + Clone + Send + Sync + 'static) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let handle = runtime.clone();
    runtime.spawn(async move {
        let mut server = match ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(name()) {
            Ok(server) => server,
            Err(error) => {
                log::error!("assistants cannot reach this app: {error}");
                return;
            }
        };
        loop {
            if let Err(error) = server.connect().await {
                log::warn!("assistants' pipe: {error}");
                tokio::time::sleep(PAUSE).await;
                continue;
            }
            let connected = server;
            server = match ServerOptions::new().reject_remote_clients(true).create(name()) {
                Ok(server) => server,
                Err(error) => {
                    log::error!("assistants' pipe: {error}");
                    return;
                }
            };
            handle.spawn(serve_one(connected, store.clone(), on_signal.clone()));
        }
    });
}

#[cfg(unix)]
fn path() -> std::path::PathBuf {
    let test = if cfg!(test) { format!("-test-{}", std::process::id()) } else { String::new() };
    // Only this person's own processes may ask: the temporary folder on Linux is everybody's.
    #[cfg(target_os = "linux")]
    let folder = yozma_win::system::runtime_dir();
    #[cfg(not(target_os = "linux"))]
    let folder = std::env::temp_dir();
    folder.join(format!("yozma-assistants{test}.sock"))
}

#[cfg(unix)]
fn open() -> std::io::Result<std::os::unix::net::UnixStream> {
    std::os::unix::net::UnixStream::connect(path())
}

#[cfg(unix)]
pub fn listen(runtime: &Handle, store: Store, on_signal: impl Fn(Signal) + Clone + Send + Sync + 'static) {
    let handle = runtime.clone();
    runtime.spawn(async move {
        let path = path();
        let _ = std::fs::remove_file(&path);
        let listener = match tokio::net::UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("assistants cannot reach this app: {error}");
                return;
            }
        };
        loop {
            match listener.accept().await {
                Ok((connected, _)) => drop(handle.spawn(serve_one(connected, store.clone(), on_signal.clone()))),
                Err(_) => tokio::time::sleep(PAUSE).await,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_store::TextKey;

    #[test]
    fn a_question_reaches_the_running_app_and_its_answer_comes_back() {
        let asked = |tool: &str| Asked { client: "claude-code".into(), tool: tool.into(), args: serde_json::Value::Null };
        assert_eq!(ask_app(&asked("list_meetings")), Told::refusal(CLOSED), "no app is running");
        let path = std::env::temp_dir().join(format!("yozma-assistants-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path, Some(TextKey::from_bytes([7; 32]))).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let signals = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let heard = signals.clone();
        listen(runtime.handle(), store.clone(), move |signal| heard.lock().unwrap().push(signal));
        assert!(ask_app(&asked("list_meetings")).refused, "until the person turns it on");
        store.set_setting(super::super::MCP_SETTING, "on").unwrap();
        let done = Signal { event: super::super::signals::Event::Finished, turn: "p1".into() };
        notify(&Asked { client: String::new(), tool: "signal".into(), args: serde_json::to_value(&done).unwrap() });
        assert_eq!(*signals.lock().unwrap(), [done]);
        // Several at once, as assistants do ask.
        let told: Vec<_> = std::thread::scope(|scope| {
            let asking: Vec<_> = (0..6).map(|_| scope.spawn(|| ask_app(&asked("list_meetings")))).collect();
            asking.into_iter().map(|one| one.join().unwrap()).collect()
        });
        assert!(told.iter().all(|one| !one.refused && one.text.contains("No meetings")), "{told:?}");
        drop((runtime, store));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
