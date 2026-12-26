//! Updates come from the site and arrive quietly: downloaded in the background, then installed when
//! the person asks in the Hub, or once nobody has touched a key for a while. Never mid-dictation:
//! a dictation starts with a key, and the longest one is far shorter than the wait here.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use yozma_app::App;
use yozma_core::ports::Notice;

const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const TICK: Duration = Duration::from_secs(60);
const QUIET_BEFORE_INSTALL: Duration = Duration::from_secs(10 * 60);

struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Updates(Mutex<Option<Ready>>);

impl Updates {
    /// The version waiting to be installed.
    pub fn ready_version(&self) -> Option<String> {
        self.0.lock().unwrap().as_ref().map(|ready| ready.update.version.clone())
    }
}

/// A release built for measuring can be pointed at a test server. Ordinary releases never can.
fn test_address() -> Option<Url> {
    if !(cfg!(debug_assertions) || cfg!(feature = "dev-sources")) {
        return None;
    }
    std::env::var("YOZMA_UPDATE_URL").ok()?.parse().ok()
}

async fn fetch(handle: &AppHandle) -> Result<Option<Ready>, tauri_plugin_updater::Error> {
    // The signature is checked only once the whole file is here, so a stream with no end must stop.
    let mut builder = handle.updater_builder().timeout(std::time::Duration::from_secs(300));
    if let Some(address) = test_address() {
        builder = builder.endpoints(vec![address])?;
    }
    let Some(update) = builder.build()?.check().await? else { return Ok(None) };
    let bytes = update.download(|_, _| {}, || {}).await?;
    log::info!("update {} downloaded", update.version);
    Ok(Some(Ready { update, bytes }))
}

/// When someone asks rather than waits for the next check. Answers with the version waiting, if any.
pub async fn check_now(handle: AppHandle) -> Result<Option<String>, String> {
    if let Some(version) = handle.state::<Updates>().ready_version() {
        return Ok(Some(version));
    }
    if !crate::this_copy_is_installed() && test_address().is_none() {
        return Ok(None);
    }
    let found = fetch(&handle).await.map_err(|error| error.to_string())?;
    let version = found.as_ref().map(|ready| ready.update.version.clone());
    if let Some(found) = found {
        *handle.state::<Updates>().0.lock().unwrap() = Some(found);
        handle.state::<App>().announce(Notice::UpdateReady);
    }
    Ok(version)
}

/// The process ends here if it works, and the new version starts.
pub fn install(handle: &AppHandle) -> Result<(), String> {
    let Some(ready) = handle.state::<Updates>().0.lock().unwrap().take() else { return Ok(()) };
    log::info!("installing update {}", ready.update.version);
    yozma_win::clipboard::wait_for_pending_restore();
    handle.state::<App>().store().flush();
    ready.update.install(ready.bytes).map_err(|error| error.to_string())?;
    // The Windows installer starts the new version by itself, and this is not reached there.
    if yozma_win::system::open_again_after_quit(false) {
        handle.exit(0);
    }
    Ok(())
}

/// A Linux package is installed by the system, which asks for the password: never unasked.
fn may_install_unasked() -> bool {
    #[cfg(target_os = "linux")]
    return yozma_win::system::app_image().is_some();
    #[cfg(not(target_os = "linux"))]
    true
}

/// Only the installed copy updates itself: a build run from a folder has nothing to replace.
pub fn start(handle: AppHandle, installed: bool) {
    if !installed && test_address().is_none() {
        return;
    }
    let started = std::thread::Builder::new().name("yozma-updates".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        let mut next_check = Instant::now();
        let mut stamp = handle.state::<App>().hook().input_stamp();
        let mut quiet_since = Instant::now();
        loop {
            let now_stamp = handle.state::<App>().hook().input_stamp();
            if now_stamp != stamp {
                stamp = now_stamp;
                quiet_since = Instant::now();
            }
            let updates = handle.state::<Updates>();
            let ready = updates.ready_version().is_some();
            if !ready && Instant::now() >= next_check {
                next_check = Instant::now() + CHECK_EVERY;
                match tauri::async_runtime::block_on(fetch(&handle)) {
                    Ok(Some(found)) => {
                        *updates.0.lock().unwrap() = Some(found);
                        handle.state::<App>().announce(Notice::UpdateReady);
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("could not check for updates: {error}"),
                }
            }
            // Someone with the Hub open is in the middle of something, keys or not.
            if ready
                && quiet_since.elapsed() >= QUIET_BEFORE_INSTALL
                && handle.get_webview_window(crate::HUB_LABEL).is_none()
                && !writing_a_meeting(&handle)
                && may_install_unasked()
                && let Err(error) = install(&handle)
            {
                log::warn!("could not install the update: {error}");
            }
            std::thread::sleep(TICK);
        }
    });
    if let Err(error) = started {
        log::warn!("could not start checking for updates: {error}");
    }
}

/// An update starts Yozma again, and a call cannot be recorded twice.
fn writing_a_meeting(handle: &AppHandle) -> bool {
    let state = handle.state::<App>().meetings().state();
    state.recording.is_some() || state.finishing.is_some()
}
