//! Updates come from the site and nobody has to notice: downloaded in the background, kept on the disk,
//! then installed without a window once nobody has touched a key or the mouse for a while. Yozma is back
//! in seconds and says nothing about it. The person is told only when it cannot be done without them.
//! A version the backend no longer wants in use waits for a much shorter break. Never mid-dictation.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use yozma_app::{Account, App, AppConfig, FaultKind, flags};
use yozma_core::ports::Notice;

const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After a check, a download or an installation that failed: the connection may be back by then.
/// Twice as long each time after that.
const TRY_AGAIN: Duration = Duration::from_secs(30 * 60);
const TICK: Duration = Duration::from_secs(60);
/// For the question whether there is an update, not for the update itself.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// Told to the page with the whole percent that has come.
const PROGRESS: &str = "update-progress";

/// An update is over 100 MB, which on a slow line takes far longer than any fixed time that would
/// still stop a dead one. So it may take long, as long as something keeps coming.
struct Limits {
    look_every: Duration,
    silence: Duration,
    longest: Duration,
    /// The signature is checked only once the whole file is here, so one with no end must stop.
    largest: u64,
}

const LIMITS: Limits = Limits {
    look_every: Duration::from_secs(5),
    silence: Duration::from_secs(60),
    longest: Duration::from_secs(3 * 60 * 60),
    largest: 512 * 1024 * 1024,
};

struct Ready {
    update: Update,
    package: Package,
}

enum Package {
    Kept(PathBuf),
    /// The disk would not take it.
    Held(Vec<u8>),
}

#[derive(Default)]
pub struct Updates {
    ready: Mutex<Option<Ready>>,
    /// One download at a time: whoever asks in the Hub waits for the one under way.
    turn: tokio::sync::Mutex<()>,
    /// How much of the one under way has come, in percent.
    progress: Mutex<Option<u8>>,
    /// The backend no longer wants this version in use.
    required: AtomicBool,
    /// The owner holds new versions back from this account: one turned out bad, or goes to a few first.
    held: AtomicBool,
    /// How many times in a row it did not work.
    failures: AtomicU32,
}

/// After this many failures in a row the person is told, and shown where to get it by hand.
const STUCK_AFTER: u32 = 3;

impl Updates {
    /// The version waiting to be installed.
    pub fn ready_version(&self) -> Option<String> {
        self.ready.lock().unwrap().as_ref().map(|ready| ready.update.version.clone())
    }

    pub fn progress(&self) -> Option<u8> {
        *self.progress.lock().unwrap()
    }

    /// Whether the person has to do something about updates themselves.
    pub fn needs_the_person(&self) -> bool {
        !may_install_unasked() || self.failures.load(Ordering::SeqCst) >= STUCK_AFTER
    }

    /// Whether this is a new number, worth telling the page.
    fn note_progress(&self, percent: Option<u8>) -> bool {
        std::mem::replace(&mut *self.progress.lock().unwrap(), percent) != percent
    }
}

/// On the network's threads, each time the backend describes the account.
pub fn tell(handle: &AppHandle, account: &Account) {
    let updates = handle.state::<Updates>();
    updates.required.store(account.update_required, Ordering::SeqCst);
    // A version that must not stay in use is let go whatever the switch says.
    updates.held.store(account.flags.get(flags::UPDATE) == Some(&false) && !account.update_required, Ordering::SeqCst);
}

/// A release built for measuring can be pointed at a test server. Ordinary releases never can.
fn test_address() -> Option<Url> {
    if !(cfg!(debug_assertions) || cfg!(feature = "dev-sources")) {
        return None;
    }
    std::env::var("YOZMA_UPDATE_URL").ok()?.parse().ok()
}

async fn look(handle: &AppHandle) -> Result<Option<Update>, tauri_plugin_updater::Error> {
    let mut builder = handle.updater_builder().timeout(ANSWER_WITHIN);
    if let Some(address) = test_address() {
        builder = builder.endpoints(vec![address])?;
    }
    builder.build()?.check().await
}

/// Waits for `work` for as long as `came` keeps growing.
async fn while_it_comes<T>(work: impl Future<Output = T>, came: &AtomicU64, limits: &Limits) -> Result<T, &'static str> {
    let mut work = pin!(work);
    let started = Instant::now();
    let (mut seen, mut moved) = (0, started);
    loop {
        if let Ok(done) = tokio::time::timeout(limits.look_every, &mut work).await {
            return Ok(done);
        }
        let now = came.load(Ordering::Relaxed);
        if now != seen {
            (seen, moved) = (now, Instant::now());
        }
        if now > limits.largest {
            return Err("the update is larger than any of ours");
        }
        if moved.elapsed() >= limits.silence {
            return Err("the update stopped coming");
        }
        if started.elapsed() >= limits.longest {
            return Err("the update took too long");
        }
    }
}

async fn download(handle: &AppHandle, mut update: Update) -> Result<Vec<u8>, String> {
    update.timeout = None;
    let came = AtomicU64::new(0);
    let on_chunk = |size: usize, whole: Option<u64>| {
        let now = came.fetch_add(size as u64, Ordering::Relaxed) + size as u64;
        let percent = whole.filter(|whole| *whole > 0).map(|whole| (now * 100 / whole).min(100) as u8);
        if handle.state::<Updates>().note_progress(percent) {
            let _ = handle.emit(PROGRESS, percent);
        }
    };
    let bytes = while_it_comes(update.download(on_chunk, || {}), &came, &LIMITS).await;
    handle.state::<Updates>().note_progress(None);
    let _ = handle.emit(PROGRESS, None::<u8>);
    bytes?.map_err(|error| error.to_string())
}

/// Where a downloaded update waits. A computer switched off before the installation would otherwise
/// have to fetch it all again, and on a slow line might never get to the end.
fn kept_at() -> PathBuf {
    AppConfig::default_data_dir().join("update").join("package")
}

fn keep(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Under its own name only once it is whole.
    let part = file.with_extension("part");
    let written = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// Whether what was kept is this very update. Anything else goes.
fn is_kept(file: &Path, is_it: impl Fn(&[u8]) -> bool) -> bool {
    let Ok(bytes) = std::fs::read(file) else { return false };
    let same = is_it(&bytes);
    if !same {
        forget_kept(file);
    }
    same
}

fn forget_kept(file: &Path) {
    for leftover in [file.to_path_buf(), file.with_extension("part")] {
        if let Err(error) = std::fs::remove_file(&leftover)
            && error.kind() != io::ErrorKind::NotFound
        {
            log::warn!("could not remove an old update: {error}");
        }
    }
}

/// Finds the newest version and has it here, ready to install. Answers with it, if there is one.
async fn get_ready(handle: &AppHandle) -> Result<Option<String>, String> {
    let updates = handle.state::<Updates>();
    let _turn = updates.turn.lock().await;
    if let Some(version) = updates.ready_version() {
        return Ok(Some(version));
    }
    let file = kept_at();
    let Some(update) = look(handle).await.map_err(|error| error.to_string())? else {
        forget_kept(&file);
        return Ok(None);
    };
    let version = update.version.clone();
    let package = if is_kept(&file, |bytes| update.verify(bytes).is_ok()) {
        log::info!("update {version} was downloaded before");
        Package::Kept(file)
    } else {
        let bytes = download(handle, update.clone()).await?;
        log::info!("update {version} downloaded");
        match keep(&file, &bytes) {
            Ok(()) => Package::Kept(file),
            Err(error) => {
                log::warn!("could not keep the update on the disk: {error}");
                Package::Held(bytes)
            }
        }
    };
    *updates.ready.lock().unwrap() = Some(Ready { update, package });
    if !may_install_unasked() {
        handle.state::<App>().announce(Notice::UpdateReady);
    }
    Ok(Some(version))
}

/// When someone asks rather than waits for the next check. Answers with the version waiting, if any.
pub async fn check_now(handle: AppHandle) -> Result<Option<String>, String> {
    if let Some(version) = handle.state::<Updates>().ready_version() {
        return Ok(Some(version));
    }
    if !crate::this_copy_is_installed() && test_address().is_none() || handle.state::<Updates>().held.load(Ordering::SeqCst) {
        return Ok(None);
    }
    get_ready(&handle).await
}

/// The process ends here if it works, and the new version starts. The signature is checked again on
/// the way: the file may have waited on the disk for days.
pub fn install(handle: &AppHandle) -> Result<(), String> {
    let Some(ready) = handle.state::<Updates>().ready.lock().unwrap().take() else { return Ok(()) };
    let bytes = match ready.package {
        Package::Kept(file) => std::fs::read(file).map_err(|error| error.to_string())?,
        Package::Held(bytes) => bytes,
    };
    log::info!("installing update {}", ready.update.version);
    yozma_win::clipboard::wait_for_pending_restore();
    let hub_open = handle.get_webview_window(crate::HUB_LABEL).is_some();
    let app = handle.state::<App>();
    let _ = app.store().set_setting(CAME_BACK, if hub_open { "hub" } else { "quiet" });
    app.store().flush();
    // To the keychain the next version is another program, and it would ask for the person's password.
    #[cfg(target_os = "macos")]
    yozma_win::credentials::hand_over();
    #[cfg(windows)]
    yozma_win::system::end_other_copies();
    let installed = ready.update.install(bytes).map_err(|error| error.to_string());
    // The Windows installer starts the new version by itself, and this is not reached there.
    if installed.is_ok() && yozma_win::system::open_again_after_quit(hub_open) {
        handle.exit(0);
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    yozma_win::credentials::take_back();
    let _ = app.store().set_setting(CAME_BACK, "");
    installed
}

/// A Linux package is installed by the system, which asks for the password, and so does a Mac where the
/// app lies in a folder this person may not write to: never unasked.
fn may_install_unasked() -> bool {
    #[cfg(target_os = "linux")]
    return yozma_win::system::app_image().is_some();
    #[cfg(target_os = "macos")]
    return yozma_win::system::may_replace_itself();
    #[cfg(windows)]
    true
}

/// How long nobody has touched a key or the mouse before Yozma starts again unasked. It is gone for
/// seconds and nothing shows, so a short break will do. Someone with the Hub open would see it go, but
/// a Hub forgotten open must not stop updates.
fn quiet_before_install(required: bool, hub_open: bool) -> Duration {
    let minutes = match (required, hub_open) {
        (true, false) => 1,
        (false, false) => 3,
        (true, true) => 10,
        (false, true) => 30,
    };
    Duration::from_secs(minutes * 60)
}

/// A line that breaks half way through every time must not cost the person gigabytes a day.
fn try_again_after(failures: u32) -> Duration {
    TRY_AGAIN.saturating_mul(1 << failures.saturating_sub(1).min(10)).min(CHECK_EVERY)
}

/// The last version somebody's computer was given unasked, kept across the restart it takes. If it is
/// still not the one running, it did not work, and the next try waits longer each time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Tried {
    version: String,
    times: u32,
    /// Seconds since 1970.
    at: u64,
    /// That it did not work has been counted: a restart does not make it another failure.
    #[serde(default)]
    told: bool,
}

const TRIED: &str = "update_tried";

impl Tried {
    fn kept(store: &yozma_store::Store) -> Option<Self> {
        let kept = store.hub_setting(TRIED).ok().flatten()?;
        serde_json::from_str(&kept).ok()
    }

    fn keep(&self, store: &yozma_store::Store) {
        if let Err(error) = store.set_setting(TRIED, &serde_json::json!(self).to_string()) {
            log::warn!("could not keep that an update was tried: {error}");
        }
    }

    /// One more time, or the first time of another version.
    fn again(before: Option<&Self>, version: &str, now: u64) -> Self {
        let times = before.filter(|before| before.version == version).map_or(0, |before| before.times);
        Self { version: version.to_string(), times: times + 1, at: now, told: false }
    }

    /// A clock that was put back must not hold an update up for ever.
    fn may_be_tried(before: Option<&Self>, version: &str, now: u64) -> bool {
        before
            .is_none_or(|before| before.version != version || now < before.at || now - before.at >= try_again_after(before.times).as_secs())
    }
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Only the installed copy updates itself: a build run from a folder has nothing to replace.
pub fn start(handle: AppHandle, installed: bool) {
    if !installed && test_address().is_none() {
        return;
    }
    // A test server has no account behind it to say so.
    if test_address().is_some() && std::env::var_os("YOZMA_UPDATE_REQUIRED").is_some() {
        handle.state::<Updates>().required.store(true, Ordering::SeqCst);
    }
    let started = std::thread::Builder::new().name("yozma-updates".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        let mut next_check = Instant::now();
        let mut stamp = handle.state::<App>().hook().input_stamp();
        let mut quiet_since = Instant::now();
        let (mut was_required, mut was_ready) = (false, false);
        let mut tried = Tried::kept(handle.state::<App>().store());
        if let Some(before) = &mut tried {
            if before.version == yozma_app::APP_VERSION {
                let _ = handle.state::<App>().store().set_setting(TRIED, "");
                tried = None;
            } else {
                log::warn!("update {} did not take, {} times so far", before.version, before.times);
                if !std::mem::replace(&mut before.told, true) {
                    failed(&handle, "install");
                    before.keep(handle.state::<App>().store());
                }
                handle.state::<Updates>().failures.store(before.times, Ordering::SeqCst);
            }
        }
        loop {
            let app = handle.state::<App>();
            let now_stamp = app.hook().input_stamp();
            // A long dictation touches no key either.
            let speaking = app.mic_test().listening() != "no";
            if now_stamp != stamp || speaking {
                stamp = now_stamp;
                quiet_since = Instant::now();
            }
            let updates = handle.state::<Updates>();
            let required = updates.required.load(Ordering::SeqCst);
            if required && !was_required {
                log::info!("the backend asks for a newer version");
                next_check = Instant::now();
            }
            let mut ready = updates.ready_version().is_some();
            if was_ready && !ready {
                // It was taken to be installed, and yet this version is still the one running.
                next_check = Instant::now() + try_again_after(failed(&handle, "install"));
                if let Some(tried) = &mut tried {
                    tried.told = true;
                    tried.keep(app.store());
                }
            }
            let held = updates.held.load(Ordering::SeqCst);
            if !ready && !held && Instant::now() >= next_check {
                let found = tauri::async_runtime::block_on(get_ready(&handle));
                match found {
                    Ok(version) => {
                        ready = version.is_some();
                        next_check = Instant::now() + CHECK_EVERY;
                        // One that is here may still fail to install, and that counts on.
                        if !ready {
                            updates.failures.store(0, Ordering::SeqCst);
                        }
                    }
                    Err(error) => {
                        log::warn!("could not get an update: {error}");
                        next_check = Instant::now() + try_again_after(failed(&handle, "get"));
                    }
                }
                // Getting it may have taken an hour, and what was typed meanwhile was not seen here.
                quiet_since = Instant::now();
            }
            (was_required, was_ready) = (required, ready);
            let hub_open = handle.get_webview_window(crate::HUB_LABEL).is_some();
            if ready
                && !held
                && !speaking
                && quiet_since.elapsed() >= quiet_before_install(required, hub_open)
                && !in_the_middle_of_something(&handle)
                && may_install_unasked()
                && let Some(version) = updates.ready_version()
                && Tried::may_be_tried(tried.as_ref(), &version, now_seconds())
            {
                let now = Tried::again(tried.as_ref(), &version, now_seconds());
                now.keep(app.store());
                tried = Some(now);
                if let Err(error) = install(&handle) {
                    log::warn!("could not install the update: {error}");
                }
            }
            std::thread::sleep(TICK);
        }
    });
    if let Err(error) = started {
        log::warn!("could not start checking for updates: {error}");
    }
}

/// Tells us, and answers how many times in a row that makes.
fn failed(handle: &AppHandle, step: &'static str) -> u32 {
    let app = handle.state::<App>();
    app.note_fault(FaultKind::Update, step);
    app.store().count_use(format!("update.fail.{step}"));
    handle.state::<Updates>().failures.fetch_add(1, Ordering::SeqCst) + 1
}

/// An update starts Yozma again: a call cannot be recorded twice, a long file would begin anew, and a
/// gift or a question on the screen would be gone.
fn in_the_middle_of_something(handle: &AppHandle) -> bool {
    let state = handle.state::<App>().meetings().state();
    state.recording.is_some()
        || state.finishing.is_some()
        || crate::is_transcribing(handle)
        || [crate::gift::LABEL, crate::news::LABEL].iter().any(|label| handle.get_webview_window(label).is_some())
}

/// How Yozma was when it was replaced, for the version that comes in its place: it comes back the same,
/// whatever this one was started with.
const CAME_BACK: &str = "update_return";

/// Once, at the start: `Some(whether the Hub was open)` if an update just put this version here.
pub fn came_back(store: &yozma_store::Store) -> Option<bool> {
    let was = store.hub_setting(CAME_BACK).ok().flatten().filter(|was| !was.is_empty())?;
    let _ = store.set_setting(CAME_BACK, "");
    Some(was == "hub")
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: Limits = Limits {
        look_every: Duration::from_millis(5),
        silence: Duration::from_millis(120),
        longest: Duration::from_secs(20),
        largest: 1_000,
    };

    fn run<T>(work: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(work)
    }

    /// Something comes every 30 ms, `times` times, then `end`.
    async fn slowly(came: &AtomicU64, times: usize, size: u64) -> &'static str {
        for _ in 0..times {
            tokio::time::sleep(Duration::from_millis(30)).await;
            came.fetch_add(size, Ordering::Relaxed);
        }
        "whole"
    }

    #[test]
    fn a_slow_download_gets_to_the_end() {
        let came = AtomicU64::new(0);
        // Three times as long as the silence that would stop it.
        assert_eq!(run(async { while_it_comes(slowly(&came, 12, 1), &came, &QUICK).await }), Ok("whole"));
    }

    #[test]
    fn a_download_that_stops_coming_is_given_up() {
        let came = AtomicU64::new(0);
        let stuck = async {
            slowly(&came, 2, 1).await;
            std::future::pending::<()>().await;
        };
        assert_eq!(run(async { while_it_comes(stuck, &came, &QUICK).await }), Err("the update stopped coming"));
    }

    #[test]
    fn a_download_with_no_end_is_given_up() {
        let came = AtomicU64::new(0);
        assert_eq!(
            run(async { while_it_comes(slowly(&came, 10_000, 200), &came, &QUICK).await }),
            Err("the update is larger than any of ours")
        );
        let short = Limits { longest: Duration::from_millis(200), largest: u64::MAX, ..QUICK };
        assert_eq!(run(async { while_it_comes(slowly(&came, 10_000, 1), &came, &short).await }), Err("the update took too long"));
    }

    #[test]
    fn a_kept_update_is_used_again_only_if_it_is_the_same_one() {
        let folder = std::env::temp_dir().join(format!("yozma-update-test-{}", std::process::id()));
        let file = folder.join("update").join("package");
        assert!(!is_kept(&file, |_| true), "nothing was kept yet");
        keep(&file, b"0.5.5").unwrap();
        assert!(is_kept(&file, |bytes| bytes == b"0.5.5"));
        assert!(!file.with_extension("part").exists());

        assert!(!is_kept(&file, |bytes| bytes == b"0.5.6"), "a newer one came out meanwhile");
        assert!(!file.exists(), "and the old one does not take up the disk");

        keep(&file, b"0.5.6").unwrap();
        forget_kept(&file);
        assert!(!file.exists());
        forget_kept(&file);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_line_that_keeps_breaking_is_tried_less_and_less_often() {
        let hours: Vec<f64> = (1..=6).map(|failures| try_again_after(failures).as_secs_f64() / 3600.0).collect();
        assert_eq!(hours, [0.5, 1.0, 2.0, 4.0, 6.0, 6.0]);
        assert_eq!(try_again_after(u32::MAX), CHECK_EVERY);
    }

    #[test]
    fn an_update_that_did_not_take_waits_longer_each_time() {
        const HOUR: u64 = 3600;
        assert!(Tried::may_be_tried(None, "0.6.1", 0));
        let once = Tried::again(None, "0.6.1", 10 * HOUR);
        assert!(!Tried::may_be_tried(Some(&once), "0.6.1", 10 * HOUR + 60), "not again at the next short break");
        assert!(Tried::may_be_tried(Some(&once), "0.6.1", 10 * HOUR + HOUR / 2));
        let twice = Tried::again(Some(&once), "0.6.1", 11 * HOUR);
        assert_eq!(twice.times, 2);
        assert!(!Tried::may_be_tried(Some(&twice), "0.6.1", 11 * HOUR + HOUR / 2));
        assert!(Tried::may_be_tried(Some(&twice), "0.6.2", 11 * HOUR), "another version may well work");
        assert_eq!(Tried::again(Some(&twice), "0.6.2", 0).times, 1);
        assert!(Tried::may_be_tried(Some(&twice), "0.6.1", 0), "a clock put back holds nothing up");
        let kept: Tried = serde_json::from_str(&serde_json::json!(twice).to_string()).unwrap();
        assert_eq!(kept, twice);
    }

    #[test]
    fn a_version_no_longer_wanted_waits_for_a_shorter_break() {
        for hub_open in [false, true] {
            assert!(quiet_before_install(true, hub_open) < quiet_before_install(false, hub_open));
        }
        assert!(quiet_before_install(true, false) >= TICK, "never while someone is typing");
        assert!(quiet_before_install(true, true) > quiet_before_install(true, false), "a page someone reads is not closed at once");
    }
}
