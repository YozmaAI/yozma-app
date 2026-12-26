//! `yozma://` links. Windows starts a new process for each one, but only the running app knows
//! the login it started. So the new process hands the link over a named pipe and exits. The pipe
//! proves nothing about who wrote to it: `Cloud::complete_login` decides whether a link counts.

use std::future::Future;
use std::io::Write;
use std::time::Duration;
use tokio::io::AsyncReadExt;
#[cfg(windows)]
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::runtime::Handle;

/// Far longer than any link of ours.
const MAX_LINK_BYTES: u64 = 4 * 1024;
/// The pipe is briefly gone while the app takes the previous link. Without these tries the link
/// would start a second app, which would only report that one is already running.
const FORWARD_ATTEMPTS: u32 = 5;
const FORWARD_PAUSE: Duration = Duration::from_millis(100);

#[cfg(windows)]
fn pipe_name() -> String {
    // Pipe names are shared by everyone on the machine, and each Windows user runs their own app.
    let user = std::env::var("USERNAME").unwrap_or_default();
    // A test run must not talk to the real app, which may well be running.
    let test = if cfg!(test) { format!("-test-{}", std::process::id()) } else { String::new() };
    format!(r"\\.\pipe\YozmaDeepLink-{user}{test}")
}

/// Passes a link to the app that is already running. `false` when there is none.
#[cfg(windows)]
pub fn forward_deep_link(link: &str) -> bool {
    for attempt in 0..FORWARD_ATTEMPTS {
        if let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            return pipe.write_all(link.as_bytes()).is_ok();
        }
        if attempt + 1 < FORWARD_ATTEMPTS {
            std::thread::sleep(FORWARD_PAUSE);
        }
    }
    false
}

/// Calls `on_link` with each link other processes hand over.
#[cfg(windows)]
pub fn listen_for_links<F, Fut>(runtime: &Handle, on_link: F)
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    runtime.spawn(async move {
        let mut server = match ServerOptions::new().first_pipe_instance(true).create(pipe_name()) {
            Ok(server) => server,
            Err(error) => {
                log::error!("sign-in links cannot reach this app: {error}");
                return;
            }
        };
        loop {
            if let Err(error) = server.connect().await {
                log::warn!("sign-in link pipe: {error}");
                continue;
            }
            let mut connected = server;
            // The next instance exists before this one is read, so no sender finds no pipe.
            server = match ServerOptions::new().create(pipe_name()) {
                Ok(server) => server,
                Err(error) => {
                    log::error!("sign-in link pipe: {error}");
                    return;
                }
            };
            let mut bytes = Vec::new();
            let read = (&mut connected).take(MAX_LINK_BYTES).read_to_end(&mut bytes).await;
            match (read, String::from_utf8(bytes)) {
                (Ok(_), Ok(link)) => on_link(link).await,
                // The content is not logged: it could be a login code.
                _ => log::warn!("unreadable sign-in link"),
            }
        }
    });
}

/// On a Mac the system hands a link to the running app, and this socket carries it from there to
/// the same place the pipe leads on Windows. On Linux a new process does, as on Windows.
#[cfg(unix)]
fn socket_path() -> std::path::PathBuf {
    let test = if cfg!(test) { format!("-test-{}", std::process::id()) } else { String::new() };
    // Only this person's own processes may hand a link over: the temporary folder on Linux is everybody's.
    #[cfg(target_os = "linux")]
    let folder = yozma_win::system::runtime_dir();
    #[cfg(not(target_os = "linux"))]
    let folder = std::env::temp_dir();
    folder.join(format!("yozma-deep-link{test}.sock"))
}

#[cfg(unix)]
pub fn forward_deep_link(link: &str) -> bool {
    for attempt in 0..FORWARD_ATTEMPTS {
        if let Ok(mut socket) = std::os::unix::net::UnixStream::connect(socket_path()) {
            return socket.write_all(link.as_bytes()).is_ok();
        }
        if attempt + 1 < FORWARD_ATTEMPTS {
            std::thread::sleep(FORWARD_PAUSE);
        }
    }
    false
}

#[cfg(unix)]
pub fn listen_for_links<F, Fut>(runtime: &Handle, on_link: F)
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    runtime.spawn(async move {
        let path = socket_path();
        let _ = std::fs::remove_file(&path);
        let listener = match tokio::net::UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("sign-in links cannot reach this app: {error}");
                return;
            }
        };
        loop {
            let Ok((mut connected, _)) = listener.accept().await else { continue };
            let mut bytes = Vec::new();
            let read = (&mut connected).take(MAX_LINK_BYTES).read_to_end(&mut bytes).await;
            match (read, String::from_utf8(bytes)) {
                (Ok(_), Ok(link)) => on_link(link).await,
                // The content is not logged: it could be a login code.
                _ => log::warn!("unreadable sign-in link"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_link_reaches_the_running_app_and_so_does_the_next_one() {
        assert!(!forward_deep_link("yozma://auth/callback?code=early"), "with no app running, the new process starts one");

        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = received.clone();
        listen_for_links(runtime.handle(), move |link| {
            let log = log.clone();
            async move { log.lock().unwrap().push(link) }
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !forward_deep_link("yozma://auth/callback?code=first") {
            assert!(std::time::Instant::now() < deadline, "the pipe never appeared");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for attempt in 0.. {
            if forward_deep_link("yozma://auth/callback?code=second") {
                break;
            }
            assert!(attempt < 100);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        while received.lock().unwrap().len() < 2 {
            assert!(std::time::Instant::now() < deadline, "got only {:?}", received.lock().unwrap());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(*received.lock().unwrap(), ["yozma://auth/callback?code=first", "yozma://auth/callback?code=second"]);
    }
}
