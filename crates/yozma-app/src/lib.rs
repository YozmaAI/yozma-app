//! The running app, without any window of its own. The Tauri shell and the headless test
//! runner both start this, so everything here can be exercised without a WebView.

mod account;
pub mod assistants;
mod calendar;
mod calls;
mod deeplink;
mod desktop;
mod faults;
pub mod find;
pub mod flags;
mod learn;
mod logger;
mod meetings;
pub mod recall;
mod setup;
mod support;
#[cfg(windows)]
pub mod talk;
pub mod talks;
mod uses;
#[cfg(feature = "local-stt")]
mod voices;

use desktop::{HubOpener, WinDesktop};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use yozma_audio::{MicChoice, MicSource, WavSource};
use yozma_bar::Bar;
pub use yozma_bar::layout::Area;
use yozma_bar::layout::{Dock, canvas_origin, dock_of};
use yozma_cloud::{Cloud, CloudConfig, CloudRewriter, CloudTokens};
use yozma_core::Trigger;
use yozma_core::engine::{Deps, Engine, EngineEvent, Hotkey};
use yozma_core::fake::FakeStt;
use yozma_core::ports::{AudioSource, Notice, PlanLimits, Rewriter, SessionStore, SttProvider};
use yozma_core::settings::BarPosition;
use yozma_core::transforms::digit_mask;

pub use account::{CloudLink, CredentialChoice, OPEN_HUB_LINK, page_in_link, text_key};
pub use calendar::{CalendarNews, CalendarProblem, CalendarRow, CalendarState, Calendars, REMIND_SETTING};
pub use calls::CallNews;
pub use deeplink::forward_deep_link;
pub use find::{FoundIn, MeetingFound};
pub use meetings::{MeetingError, MeetingNews, MeetingState, Meetings};
pub use setup::MicTest;
pub use yozma_audio::{MicPermission, input_device_names, mic_permission};
pub use yozma_cloud::history::{HistorySync, HistorySyncError, SyncDetails, TurnedOn};
pub use yozma_cloud::{
    Account, CloudError, ErrorKind, FaultKind, LoginCheck, LoginProblem, News, NewsAction, NewsButton, NewsEvent, NewsKind, NewsLook,
    NewsOption, Provider, Referral, SupportMessage, SupportPicture, SupportSide,
};
pub use yozma_core::ports::BarAction;
use yozma_store::Store;
pub use yozma_store::{LearnedWord, Meeting, MeetingPerson, MeetingRow, MeetingSide, MeetingTurn};
use yozma_stt::{
    EnvFile, GeminiFile, GeminiLive, LiveConfig, LocalKeyFile, LocalKeyTokens, MissingKey, TokenPool, find_env_file, network_runtime,
};
pub use yozma_text::ExcerptPart;
use yozma_win::clipboard::wait_for_pending_restore;
use yozma_win::gesture::GestureAction;
pub use yozma_win::hook::Hotkey as DictationKey;
use yozma_win::hook::{HookControl, HookEvent, KeyboardHook};
use yozma_win::system::SingleInstance;

pub use yozma_files::decode::EXTENSIONS as FILE_EXTENSIONS;
/// Audio files the system hands to Yozma ("Open with"), and how a second process passes one on.
pub use yozma_files::opened as opened_files;
pub use yozma_files::{FileError, Progress as FileProgress, ReadError as FileReadError};
pub use yozma_store::{FileTranscriptRow, HistoryRow, Insights, LatencySummary, SnippetRow};

/// Whether what is said on another key goes to the coding assistant that is open. Only on Windows so far.
pub const ASSISTANT_VOICE_SETTING: &str = "assistant_voice";
/// That key, kept as the dictation key is.
pub const ASSISTANT_KEY_SETTING: &str = "assistant_key";
/// Right Ctrl.
pub const DEFAULT_ASSISTANT_KEY: &str = "vk:163";

/// The same as dictation sends.
const FILE_VOCABULARY: usize = 100;

pub enum FileInput {
    Path(PathBuf),
    /// Picked in the Hub and read there. The extension helps tell the format; the name is the
    /// file's own, for the Files page's history.
    Bytes {
        bytes: Vec<u8>,
        extension: String,
        name: String,
    },
}

impl FileInput {
    /// What the Files page's history calls it.
    fn name(&self) -> String {
        match self {
            Self::Path(path) => path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            Self::Bytes { name, .. } => name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDone {
    pub text: String,
    pub seconds: u64,
    /// The plan's file seconds after this one, when the backend said.
    pub seconds_left: Option<u64>,
    /// Its place in the Files page's history. `None` when nothing is kept (see the retention).
    pub history_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioChoice {
    Mic,
    /// Test clips, played in turn, one per dictation.
    Wav(Vec<PathBuf>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SttChoice {
    /// Through the backend, with every key safely on the server. What real users get.
    Backend { url: String },
    /// Gemini, on tokens minted here with the key from a local `.env`. Development and measuring only.
    LocalKey,
    /// Always answers with this text, with no network involved.
    Fake(String),
    /// The same, with its words told one after another while the audio comes.
    FakeLive(String),
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub data_dir: PathBuf,
    pub audio: AudioChoice,
    pub stt: SttChoice,
    pub credentials: CredentialChoice,
}

/// The release script says which version this is. Cargo's own stays 0.1.0 and means nothing.
pub const APP_VERSION: &str = match option_env!("YOZMA_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Release builds talk to the real backend, debug builds to one running on this machine.
/// `YOZMA_API_URL` at build time overrides both.
const BACKEND_URL: &str = match option_env!("YOZMA_API_URL") {
    Some(url) => url,
    None if cfg!(debug_assertions) => "http://127.0.0.1:8787",
    None => "https://api.yozma.app",
};

impl AppConfig {
    /// `%LOCALAPPDATA%\Yozma`, Application Support on a Mac or `~/.local/share` on Linux, unless
    /// `YOZMA_DATA_DIR` says otherwise.
    pub fn default_data_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("YOZMA_DATA_DIR") {
            return PathBuf::from(dir);
        }
        #[cfg(target_os = "macos")]
        let base = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from).join("Library/Application Support");
        #[cfg(target_os = "linux")]
        let base = yozma_win::system::data_home();
        #[cfg(windows)]
        let base = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
        base.join("Yozma")
    }

    /// Real microphone, real speech provider, signed in through the backend.
    pub fn standard() -> Self {
        Self {
            data_dir: Self::default_data_dir(),
            audio: AudioChoice::Mic,
            stt: SttChoice::Backend { url: BACKEND_URL.to_string() },
            credentials: CredentialChoice::System,
        }
    }
}

#[derive(Debug)]
pub enum StartError {
    AlreadyRunning,
    Io(std::io::Error),
    Store(yozma_store::StoreError),
    /// The keyboard hook or the bar could not start.
    Platform(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => write!(f, "Yozma is already running"),
            Self::Io(error) => write!(f, "cannot prepare the data folder: {error}"),
            Self::Store(error) => write!(f, "cannot open the database: {error}"),
            Self::Platform(error) => write!(f, "cannot set up the keyboard hook or the bar: {error}"),
        }
    }
}

impl std::error::Error for StartError {}

fn hotkey_for(event: HookEvent) -> Option<Hotkey> {
    Some(match event {
        HookEvent::Gesture(GestureAction::StartPushToTalk) => Hotkey::Start(Trigger::PushToTalk),
        HookEvent::Gesture(GestureAction::StartHandsFree) => Hotkey::Start(Trigger::HandsFree),
        HookEvent::Gesture(GestureAction::StopPushToTalk | GestureAction::StopHandsFree) => Hotkey::Stop,
        // The hook replays a plain tap itself; nobody else needs to hear about it.
        HookEvent::Gesture(GestureAction::Tap) => return None,
        // The key was part of a shortcut: whatever push-to-talk began is dropped.
        HookEvent::Gesture(GestureAction::AbandonPushToTalk) => Hotkey::Discard,
        HookEvent::Gesture(GestureAction::Combo) => return None,
        #[cfg(windows)]
        HookEvent::Assistant(action) => match action {
            GestureAction::StartPushToTalk => Hotkey::Start(Trigger::Assistant),
            GestureAction::StopPushToTalk => Hotkey::Stop,
            GestureAction::AbandonPushToTalk => Hotkey::Discard,
            // That key has no hands-free.
            _ => return None,
        },
        // Held long enough that it may be push-to-talk: the microphone gets going, and what it
        // hears is wiped unless the dictation starts.
        HookEvent::Prime(true) => Hotkey::Prime,
        HookEvent::Prime(false) => Hotkey::Unprime,
        // Not about dictating, so not a dictation key.
        HookEvent::Transform(_) | HookEvent::Meeting => return None,
        HookEvent::Cancel => Hotkey::Cancel,
        HookEvent::InsertLast => Hotkey::InsertLast,
        HookEvent::CopyLast => Hotkey::CopyLast,
    })
}

struct Speech {
    primary: Arc<dyn SttProvider>,
    russian: Option<Arc<dyn SttProvider>>,
    fallback: Option<Arc<dyn SttProvider>>,
    on_device: Option<[Arc<dyn SttProvider>; 2]>,
    backend: Option<(Arc<Cloud>, Arc<TokenPool>)>,
}

/// The routes themselves live in yozma-cloud, shared with the phone.
fn backend_speech(
    url: &str,
    config: &AppConfig,
    limits: &Arc<PlanLimits>,
    device: Option<Device>,
    runtime: &tokio::runtime::Handle,
) -> Result<Speech, CloudError> {
    let cloud_config = CloudConfig { base_url: url.to_string(), app_version: APP_VERSION.to_string() };
    let cloud = Cloud::new(cloud_config, account::credential_store(config.credentials))?;
    let routes = yozma_cloud::backend_routes(&cloud, limits, runtime);
    let on_device = on_device_only(&cloud, device.as_ref());
    let (primary, russian) = on_device_first(&cloud, limits, device, routes.primary, routes.russian);
    Ok(Speech { primary, russian: Some(russian), fallback: Some(routes.fallback), on_device, backend: Some((cloud, routes.tokens)) })
}

/// Speech to text on this computer, one for dictation and meetings alike: the model is large.
#[cfg(feature = "local-stt")]
type Device = Arc<yozma_local::TinyAsr>;
/// Never there without it.
#[cfg(not(feature = "local-stt"))]
type Device = NoDevice;
#[cfg(not(feature = "local-stt"))]
#[derive(Clone)]
enum NoDevice {}

#[cfg(feature = "local-stt")]
fn device_speech() -> Option<Device> {
    let source = yozma_local::ModelSource::find();
    if source.is_none() {
        log::error!("local-stt: no tinyasr model found, speech stays with the backend");
    }
    source.map(|source| Arc::new(yozma_local::TinyAsr::new(source)))
}

#[cfg(not(feature = "local-stt"))]
fn device_speech() -> Option<Device> {
    None
}

#[cfg(not(feature = "local-stt"))]
mod voices {
    /// Nobody is told apart in a build that writes no meetings down.
    pub(crate) enum Voices {}
    impl Voices {
        pub(crate) fn start() -> Option<Self> {
            None
        }
        pub(crate) fn hear(&self, _chunk: &[i16]) {
            match *self {}
        }
        pub(crate) fn whose(self, _said: &[(u64, f32, f32)]) -> Vec<(u64, u32)> {
            match self {}
        }
    }
}

/// Hears a meeting's sentences in the language the person dictates in.
#[cfg(feature = "local-stt")]
fn hear_with(device: Device, language_hints: Vec<String>) -> meetings::Hear {
    let request = yozma_core::ports::SttRequest { language_hints, ..Default::default() };
    let voice = yozma_local::Voice::of(&request).unwrap_or(yozma_local::Voice::Uzbek);
    Box::new(move |audio, within| device.hear(voice, audio, within))
}

#[cfg(not(feature = "local-stt"))]
fn hear_with(device: Device, _language_hints: Vec<String>) -> meetings::Hear {
    match device {}
}

/// Test builds only (`local-stt`): a signed-in account dictates on this computer (tinyasr), in
/// both speech settings, with no word limit; the backend's routes are the backup. See yozma-local.
/// The same model with no way out to the backend, for what is said to an assistant.
#[cfg(feature = "local-stt")]
fn on_device_only(cloud: &Arc<Cloud>, device: Option<&Device>) -> Option<[Arc<dyn SttProvider>; 2]> {
    use yozma_local::{Gate, OnDevice, Voice};
    let (local, signed_in) = (device?, cloud.clone());
    let gate = Gate::new(move || signed_in.is_signed_in());
    Some([Voice::Uzbek, Voice::Russian].map(|voice| Arc::new(OnDevice::new(local.clone(), voice, gate.clone())) as Arc<dyn SttProvider>))
}

#[cfg(not(feature = "local-stt"))]
fn on_device_only(_cloud: &Arc<Cloud>, _device: Option<&Device>) -> Option<[Arc<dyn SttProvider>; 2]> {
    None
}

#[cfg(feature = "local-stt")]
fn on_device_first(
    cloud: &Arc<Cloud>,
    limits: &Arc<PlanLimits>,
    device: Option<Device>,
    uzbek: Arc<dyn SttProvider>,
    russian: Arc<dyn SttProvider>,
) -> (Arc<dyn SttProvider>, Arc<dyn SttProvider>) {
    use yozma_local::{Gate, LocalFirst, Voice};
    let Some(local) = device else { return (uzbek, russian) };
    limits.set_device_model(true);
    let signed_in = cloud.clone();
    let plan = limits.clone();
    // Plus with the cloud model chosen: the backend first, this computer as its backup.
    let gate = Gate::new(move || signed_in.is_signed_in()).with_cloud_first(move || plan.cloud_first());
    (
        Arc::new(LocalFirst::new(local.clone(), Voice::Uzbek, uzbek, gate.clone())),
        Arc::new(LocalFirst::new(local, Voice::Russian, russian, gate)),
    )
}

#[cfg(not(feature = "local-stt"))]
fn on_device_first(
    _cloud: &Arc<Cloud>,
    _limits: &Arc<PlanLimits>,
    _device: Option<Device>,
    uzbek: Arc<dyn SttProvider>,
    russian: Arc<dyn SttProvider>,
) -> (Arc<dyn SttProvider>, Arc<dyn SttProvider>) {
    (uzbek, russian)
}

/// A dictation fails with a clear message, the same as with any other missing setup.
fn no_speech(runtime: &tokio::runtime::Handle) -> Speech {
    let tokens = TokenPool::new(Arc::new(MissingKey), runtime.clone());
    Speech {
        primary: Arc::new(GeminiLive::new(LiveConfig::default(), tokens, runtime.clone())),
        russian: None,
        fallback: None,
        on_device: None,
        backend: None,
    }
}

fn speech_providers(config: &AppConfig, limits: &Arc<PlanLimits>, device: Option<Device>, runtime: &tokio::runtime::Handle) -> Speech {
    match &config.stt {
        SttChoice::Fake(text) => {
            let fake: Arc<dyn SttProvider> = Arc::new(FakeStt::text(text));
            Speech { primary: fake.clone(), russian: None, fallback: None, on_device: Some([fake.clone(), fake]), backend: None }
        }
        SttChoice::FakeLive(text) => {
            limits.set_live_text(true);
            Speech { primary: Arc::new(FakeStt::speaking(text)), russian: None, fallback: None, on_device: None, backend: None }
        }
        SttChoice::Backend { url } => backend_speech(url, config, limits, device, runtime).unwrap_or_else(|error| {
            log::error!("the backend address is not usable: {error}");
            no_speech(runtime)
        }),
        SttChoice::LocalKey => {
            // Never compiled in and never shown. Ordinary release builds cannot pick this.
            let env = find_env_file().and_then(|path| EnvFile::load(&path).ok());
            let Some(key) = env.as_ref().and_then(|env| env.get("GEMINI_API_KEY")) else {
                log::error!("no GEMINI_API_KEY found in a local .env");
                return no_speech(runtime);
            };
            let tokens = TokenPool::new(Arc::new(LocalKeyTokens::new(key)), runtime.clone());
            let fallback = GeminiFile::new(Arc::new(LocalKeyFile::new(key)), runtime.clone());
            Speech {
                primary: Arc::new(GeminiLive::new(LiveConfig::default(), tokens, runtime.clone())),
                russian: None,
                fallback: Some(Arc::new(fallback)),
                on_device: None,
                backend: None,
            }
        }
    }
}

/// The digits the keyboard hook takes for itself. None while transforms are switched off, so that
/// Windows keeps its own Win+Alt+digit.
fn transform_digits(store: &Store) -> u32 {
    if store.settings().transforms_enabled { digit_mask(&store.transforms()) } else { 0 }
}

/// Only the backend connection, with no hook, bar or audio, for testing it on a machine someone
/// is working on. The runtime goes with it: it stops when dropped.
pub fn probe_cloud_link(url: &str, data_dir: &Path, credentials: CredentialChoice) -> (CloudLink, tokio::runtime::Runtime) {
    let runtime = network_runtime();
    std::fs::create_dir_all(data_dir).expect("preparing the data folder");
    let store = Store::open(&data_dir.join("yozma.db"), account::text_key(credentials)).expect("opening the database");
    let config = CloudConfig { base_url: url.to_string(), app_version: APP_VERSION.to_string() };
    let cloud = Cloud::new(config, account::credential_store(credentials)).expect("the backend address");
    let tokens = TokenPool::new(Arc::new(CloudTokens(cloud.clone())), runtime.handle().clone());
    (CloudLink::start(cloud, tokens, store, runtime.handle().clone(), || {}, || {}), runtime)
}

/// Whoever wants to hear that the account brought changes. Only the shell knows who that is.
type LibraryListener = Arc<std::sync::Mutex<Option<Box<dyn Fn() + Send + Sync>>>>;

/// Everything that runs while the app is up. Dropping it shuts down cleanly.
/// The setting for summing up every meeting as it ends. Off until the person turns it on: the text of
/// a meeting leaves the computer only when they want it to.
pub const SUMMARY_SETTING: &str = "kotib_summary";
/// How long summaries are: `short`, `normal` or `detailed`.
pub const LENGTH_SETTING: &str = "kotib_length";
/// What the person wants of every summary, in their own words.
pub const WISHES_SETTING: &str = "kotib_wishes";

/// Whether a meeting without a name gets one as it ends. On unless turned off.
pub const TITLE_SETTING: &str = "kotib_title";

/// A summary or a name being written, until dropped.
struct Writing<'a>(&'a Mutex<Vec<i64>>, i64);

impl<'a> Writing<'a> {
    fn begin(all: &'a Mutex<Vec<i64>>, id: i64) -> Option<Self> {
        let mut now = all.lock().unwrap();
        if now.contains(&id) {
            return None;
        }
        now.push(id);
        Some(Self(all, id))
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().retain(|id| *id != self.1);
    }
}

pub struct App {
    sender: Sender<EngineEvent>,
    store: Store,
    cloud: Option<CloudLink>,
    engine: Option<JoinHandle<()>>,
    hook_control: Arc<HookControl>,
    mic_test: MicTest,
    meetings: Meetings,
    calendars: Calendars,
    /// The meetings a summary is being written for.
    writing: Mutex<Vec<i64>>,
    /// The meetings a name is being thought of for.
    naming: Mutex<Vec<i64>>,
    mic_choice: MicChoice,
    open_hub: HubOpener,
    meeting_key: HubOpener,
    meeting_sign: HubOpener,
    /// Told when the account brought words, snippets, notes, transforms or settings.
    library_pulled: LibraryListener,
    meetings_pulled: LibraryListener,
    /// Told when a fix in a field taught the dictionary a word.
    word_learned: learn::LearnedListener,
    wants_plans: Arc<AtomicBool>,
    first_try: Arc<AtomicBool>,
    flags: Arc<flags::Flags>,
    faults: faults::Faults,
    data_dir: PathBuf,
    _hook: KeyboardHook,
    _runtime: tokio::runtime::Runtime,
    _instance: SingleInstance,
}

impl App {
    pub fn start(config: AppConfig) -> Result<Self, StartError> {
        let instance = SingleInstance::acquire("Local\\YozmaDictation").ok_or(StartError::AlreadyRunning)?;
        std::fs::create_dir_all(&config.data_dir).map_err(StartError::Io)?;
        logger::install(&config.data_dir);
        let faults = faults::Faults::start(&config.data_dir);
        let store = Store::open(&config.data_dir.join("yozma.db"), account::text_key(config.credentials)).map_err(StartError::Store)?;

        let (sender, events) = mpsc::channel();

        let from_hook = sender.clone();
        let (meeting_key, meeting_sign) = (HubOpener::default(), HubOpener::default());
        let pressed = meeting_key.clone();
        let hook = KeyboardHook::start(move |event| {
            if let HookEvent::Transform(digit) = event {
                let _ = from_hook.send(EngineEvent::Transform(digit));
            } else if event == HookEvent::Meeting {
                if let Some(pressed) = pressed.lock().unwrap().as_ref() {
                    pressed();
                }
            } else if let Some(hotkey) = hotkey_for(event) {
                let _ = from_hook.send(EngineEvent::Hotkey(hotkey));
            }
        })
        .map_err(|error| StartError::Platform(error.to_string()))?;

        let from_bar = sender.clone();
        let bar_place = store.clone();
        let clicked = meeting_sign.clone();
        #[cfg(windows)]
        let talk = talk::Talk::new(sender.clone());
        #[cfg(windows)]
        let spoken_of = talk.clone();
        let bar = Bar::start(
            move |action| match action {
                BarAction::OpenMeeting => {
                    if let Some(clicked) = clicked.lock().unwrap().as_ref() {
                        clicked();
                    }
                }
                BarAction::OpenAssistant => {
                    #[cfg(windows)]
                    spoken_of.show();
                    let _ = from_bar.send(EngineEvent::Bar(BarAction::Dismiss));
                }
                action => drop(from_bar.send(EngineEvent::Bar(action))),
            },
            move |x| {
                if let Err(error) = bar_place.set_setting("bar_x", &x.to_string()) {
                    log::warn!("keeping the bar's place: {error}");
                }
            },
        )
        .map_err(|error| StartError::Platform(error.to_string()))?;

        if let Some(hotkey) = store.hub_setting("hotkey").ok().flatten().as_deref().and_then(DictationKey::parse) {
            hook.control().set_hotkey(hotkey);
        }
        hook.control().set_transform_digits(transform_digits(&store));
        #[cfg(windows)]
        hook.control().set_assistant_key(talk::key(&store));
        let alphabet = store.hub_setting(yozma_win::alphabet::SETTING).ok().flatten();
        hook.control().set_new_alphabet(alphabet.as_deref() == Some("on"));
        let mic_choice = MicChoice::default();
        *mic_choice.lock().unwrap() = store.hub_setting("mic_device").ok().flatten().unwrap_or_default();

        let runtime = network_runtime();
        let limits = Arc::new(PlanLimits::default());
        let device = device_speech();
        let speech = speech_providers(&config, &limits, device.clone(), runtime.handle());
        let rewriter = speech
            .backend
            .as_ref()
            .map(|(cloud, _)| Arc::new(CloudRewriter { cloud: cloud.clone(), runtime: runtime.handle().clone() }) as Arc<dyn Rewriter>);
        let library_pulled = LibraryListener::default();
        let (to_engine, digits, pulled_store, listener) = (sender.clone(), hook.control(), store.clone(), library_pulled.clone());
        let on_pulled = move || {
            let _ = to_engine.send(EngineEvent::SettingsChanged);
            // A transform from another device may have brought a Win+Alt digit.
            digits.set_transform_digits(transform_digits(&pulled_store));
            if let Some(listener) = listener.lock().unwrap().as_ref() {
                listener();
            }
        };
        let meetings_pulled = LibraryListener::default();
        let listener = meetings_pulled.clone();
        let on_meetings = move || {
            if let Some(listener) = listener.lock().unwrap().as_ref() {
                listener();
            }
        };
        let cloud = speech
            .backend
            .map(|(cloud, tokens)| CloudLink::start(cloud, tokens, store.clone(), runtime.handle().clone(), on_pulled, on_meetings));
        let flags = Arc::new(flags::Flags::kept(&store));
        if let Some(link) = &cloud {
            let (flags, store) = (flags.clone(), store.clone());
            link.on_account(move |account| flags.set(&store, &account.flags));
            link.report_faults(&faults);
        }
        let audio: Box<dyn AudioSource> = match config.audio {
            AudioChoice::Mic => {
                let mic = MicSource::new(mic_choice.clone());
                // Built now and kept paused, so even the first dictation starts warm. Not before the
                // setup is finished: on a Mac, setting up the microphone shows the permission dialog,
                // and that belongs to the setup's microphone step, not to the app's launch.
                if store.hub_setting("onboarded").ok().flatten().is_some() {
                    mic.prepare();
                }
                Box::new(mic)
            }
            AudioChoice::Wav(paths) => Box::new(WavSource::new(paths)),
        };

        let open_hub = HubOpener::default();
        let word_learned = learn::LearnedListener::default();
        let wants_plans = Arc::new(AtomicBool::new(false));
        let first_try = Arc::new(AtomicBool::new(false));
        let mic_test = MicTest::new(mic_choice.clone());
        let donor = cloud.as_ref().map(CloudLink::donor);
        let sign = bar.meeting_sign();
        let desktop = WinDesktop::new(
            hook.control(),
            open_hub.clone(),
            wants_plans.clone(),
            learn::Learner::new(store.clone(), sender.clone(), donor.clone(), word_learned.clone(), flags.clone()),
            first_try.clone(),
        );
        #[cfg(windows)]
        let desktop = desktop.talks_through(talk.clone());
        let deps = Deps {
            limits,
            audio,
            stt: speech.primary,
            russian: speech.russian,
            fallback: speech.fallback,
            on_device: speech.on_device,
            rewriter,
            desktop: Box::new(desktop),
            bar: Box::new(mic_test.metered(bar)),
            store: Box::new(AnnouncingStore { store: store.clone(), engine: sender.clone(), donor, uses: Mutex::default() }),
        };
        let engine = Engine::new(deps, events, sender.clone());
        let thread =
            std::thread::Builder::new().name("yozma-engine".into()).spawn(move || engine.run()).expect("spawning the engine thread");

        #[cfg(windows)]
        assistants::listen(runtime.handle(), store.clone(), move |signal| talk.hears(&signal));
        #[cfg(not(windows))]
        assistants::listen(runtime.handle(), store.clone(), |_| {});
        log::info!("started");
        let calendars = Calendars::new(store.clone(), runtime.handle().clone());
        let meetings = Meetings::new(device, store.clone(), mic_choice.clone(), calendars.clone(), Some(sign));
        Ok(Self {
            sender,
            store,
            cloud,
            engine: Some(thread),
            hook_control: hook.control(),
            mic_test,
            meetings,
            calendars,
            writing: Mutex::default(),
            naming: Mutex::default(),
            mic_choice,
            open_hub,
            meeting_key,
            meeting_sign,
            library_pulled,
            meetings_pulled,
            word_learned,
            wants_plans,
            first_try,
            flags,
            faults,
            data_dir: config.data_dir,
            _hook: hook,
            _runtime: runtime,
            _instance: instance,
        })
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Where something of this size goes to stand where the bar does, in physical pixels.
    pub fn bar_spot(&self, area: Area, size: (i32, i32), scale: f32) -> (i32, i32) {
        let settings = self.store.settings();
        canvas_origin(dock_of(settings.bar_x), area, size, scale, settings.bar_position)
    }

    /// The edge of the screen the bar is on, by name.
    pub fn bar_edge(&self) -> &'static str {
        let settings = self.store.settings();
        match (dock_of(settings.bar_x), settings.bar_position) {
            (Dock::Left, _) => "left",
            (Dock::Right, _) => "right",
            (Dock::Bottom, BarPosition::Top) => "top",
            (Dock::Bottom, BarPosition::Bottom) => "bottom",
        }
    }

    pub fn hook(&self) -> &HookControl {
        &self.hook_control
    }

    pub fn mic_test(&self) -> &MicTest {
        &self.mic_test
    }

    /// Kotib, the meeting notetaker.
    pub fn meetings(&self) -> &Meetings {
        &self.meetings
    }

    /// The calendars Kotib reads.
    pub fn calendars(&self) -> &Calendars {
        &self.calendars
    }

    /// Asks for a meeting's summary, keeps it, and puts right the words it found misheard. Whenever
    /// there is something new to read, or the asking begins, `news` is called. Fails with plan,
    /// quota, limit, offline, signed_out, not_ready or failed. Already being written, it is not
    /// asked for twice.
    pub async fn summarize_meeting(
        &self,
        id: i64,
        template: &str,
        locale: yozma_core::Locale,
        news: impl Fn(),
    ) -> Result<(), &'static str> {
        let link = self.signed_in()?;
        let Some(_writing) = Writing::begin(&self.writing, id) else { return Ok(()) };
        news();
        talks::summarize(&self.store, link, id, template, locale, news).await?;
        self.store.count_use("kotib.summary");
        Ok(())
    }

    /// The same for a meeting that has just ended, if the person wants every one summed up. What was
    /// said is sent only when the plan has summaries and enough was said.
    pub async fn summarize_finished(&self, id: i64, locale: yozma_core::Locale, news: impl Fn()) {
        if !self.store.hub_setting(SUMMARY_SETTING).is_ok_and(|value| value.as_deref() == Some("on")) {
            return;
        }
        let worth = self.store.meeting(id).ok().flatten().is_some_and(|meeting| talks::worth_summing(&meeting));
        if worth
            && self.has_kotib().await
            && let Err(code) = self.summarize_meeting(id, "general", locale, news).await
        {
            log::info!("meeting: not summed up by itself: {code}");
        }
    }

    /// Everything Kotib keeps on this computer for whoever is signed in. One being recorded ends.
    pub fn forget_meetings(&self) -> Result<(), yozma_store::StoreError> {
        self.meetings.stop();
        self.store.delete_meetings()?;
        self.calendars.remove_all()
    }

    /// The summary of a meeting in another language, kept beside it. Fails as `summarize_meeting` does.
    pub async fn translate_summary(&self, id: i64, to: yozma_core::Locale) -> Result<(), &'static str> {
        talks::translate(&self.store, self.signed_in().ok(), id, to).await?;
        self.store.count_use("kotib.translate");
        Ok(())
    }

    /// Tells whether the summary of a meeting was of use. Fails as `summarize_meeting` does.
    pub async fn rate_summary(&self, id: i64, useful: bool) -> Result<(), &'static str> {
        talks::rate(&self.store, self.signed_in()?, id, useful).await
    }

    /// Asks for a name for a meeting that has none and keeps it. Fails as `summarize_meeting` does.
    pub async fn name_meeting(&self, id: i64, locale: yozma_core::Locale, news: impl Fn()) -> Result<(), &'static str> {
        let link = self.signed_in()?;
        let Some(_naming) = Writing::begin(&self.naming, id) else { return Ok(()) };
        news();
        talks::name(&self.store, link, id, locale).await
    }

    /// The same for a meeting that has just ended, unless the person turned that off.
    pub async fn name_finished(&self, id: i64, locale: yozma_core::Locale, news: impl Fn()) {
        if self.store.hub_setting(TITLE_SETTING).is_ok_and(|value| value.as_deref() == Some("off")) {
            return;
        }
        let worth = self.store.meeting(id).ok().flatten().is_some_and(|meeting| talks::worth_naming(&meeting));
        if worth
            && self.has_kotib().await
            && let Err(code) = self.name_meeting(id, locale, news).await
        {
            log::info!("meeting: not named by itself: {code}");
        }
    }

    /// Whether the plan of whoever is signed in has summaries. Asked before any text is sent unasked.
    async fn has_kotib(&self) -> bool {
        let Ok(link) = self.signed_in() else { return false };
        link.account().await.is_ok_and(|account| account.entitlements.is_some_and(|plan| plan.features.kotib))
    }

    /// The meetings a name is being thought of for.
    pub fn being_named(&self) -> Vec<i64> {
        self.naming.lock().unwrap().clone()
    }

    /// The meetings a summary is being written for.
    pub fn being_summarized(&self) -> Vec<i64> {
        self.writing.lock().unwrap().clone()
    }

    /// Asks about a meeting, which may still be going on, and keeps the answer with it. A `command`
    /// takes the question's place; without either: what was missed. Fails as `summarize_meeting` does.
    pub async fn ask_meeting(
        &self,
        id: i64,
        question: &str,
        command: Option<String>,
        locale: yozma_core::Locale,
    ) -> Result<(), &'static str> {
        talks::ask(&self.store, self.signed_in()?, id, question, command, locale).await
    }

    /// Asks about all the meetings and keeps the answer. Fails as `ask_meeting` does, and with "none" when
    /// there was no meeting on the days it is about.
    pub async fn ask_meetings(&self, question: &str, locale: yozma_core::Locale, utc_offset_minutes: i32) -> Result<(), &'static str> {
        recall::ask(&self.store, self.signed_in()?, question, locale, utc_offset_minutes).await?;
        self.store.count_use("kotib.ask_all");
        Ok(())
    }

    fn signed_in(&self) -> Result<&CloudLink, &'static str> {
        self.cloud.as_ref().filter(|link| link.is_signed_in()).ok_or("signed_out")
    }

    /// From the next time the microphone opens.
    pub fn choose_mic(&self, name: &str) {
        name.clone_into(&mut self.mic_choice.lock().unwrap());
    }

    /// How the bar's "sign in" button reaches the Hub, which only the shell can open.
    /// Alt+Shift+K, while `set_meeting_key` has it on. On the keyboard's own thread, so be quick.
    pub fn on_meeting_key(&self, pressed: impl Fn() + Send + 'static) {
        *self.meeting_key.lock().unwrap() = Some(Box::new(pressed));
    }

    /// Off, as it is to begin with, the combination stays with the other apps.
    pub fn set_meeting_key(&self, on: bool) {
        self.hook_control.set_meeting_key(on);
    }

    /// A click on the clock the bar shows while a meeting is written down. On the bar's own thread.
    pub fn on_meeting_sign(&self, clicked: impl Fn() + Send + 'static) {
        *self.meeting_sign.lock().unwrap() = Some(Box::new(clicked));
    }

    pub fn on_open_hub(&self, open: impl Fn() + Send + 'static) {
        *self.open_hub.lock().unwrap() = Some(Box::new(open));
    }

    /// For the Hub to show what the account brought without being reopened.
    pub fn on_library_pulled(&self, listener: impl Fn() + Send + Sync + 'static) {
        *self.library_pulled.lock().unwrap() = Some(Box::new(listener));
    }

    /// Meetings came from another of the person's computers, or changed or went there.
    pub fn on_meetings_pulled(&self, listener: impl Fn() + Send + Sync + 'static) {
        *self.meetings_pulled.lock().unwrap() = Some(Box::new(listener));
    }

    /// For the Hub's "Yozma learned" note, with its Undo (`Store::unlearn`).
    pub fn on_word_learned(&self, listener: impl Fn(&[LearnedWord]) + Send + Sync + 'static) {
        *self.word_learned.lock().unwrap() = Some(Box::new(listener));
    }

    /// While the setup's page waits for the first sentence, it shows the text in its field itself
    /// wherever typing it there is not allowed.
    pub fn set_first_try(&self, on: bool) {
        self.first_try.store(on, Ordering::SeqCst);
    }

    /// Whether the bar asked for the plans since the Hub last looked. Asking clears it.
    pub fn take_plans_request(&self) -> bool {
        self.wants_plans.swap(false, Ordering::SeqCst)
    }

    /// A kept dictation's audio as a WAV file, 16 kHz mono, for playing or saving.
    pub fn session_wav(&self, session_id: &str) -> Option<Vec<u8>> {
        self.store.session_audio(session_id).map(|samples| yozma_stt::wav_bytes(&samples))
    }

    /// Transcribes a kept dictation again and keeps the new text. Cleanup runs as for a dictation
    /// with nowhere to go; a model's rewrite does not. Returns the new text.
    pub async fn retry_session(&self, session_id: &str) -> Result<String, String> {
        use yozma_core::ports::SessionStore;
        let link = self.cloud.as_ref().ok_or("signed out")?;
        let samples = self.store.session_audio(session_id).ok_or("no audio")?;
        let settings = self.store.settings();
        let dictionary = self.store.dictionary();
        let snippets = self.store.snippets();
        let request = yozma_core::ports::SttRequest {
            language_hints: settings.language_hints.clone(),
            vocabulary: dictionary.iter().map(|entry| entry.term.clone()).take(50).collect(),
            mode: settings.stt_mode,
            ..Default::default()
        };
        let raw = link.transcribe_again(samples, request).await?;
        if raw.is_empty() {
            return Err(yozma_core::ErrorCode::SttEmpty.as_str().into());
        }
        let context = yozma_core::pipeline::Context {
            settings: &settings,
            dictionary: &dictionary,
            snippets: &snippets,
            style: settings.style_other,
            plain: false,
        };
        let processed = yozma_core::pipeline::process(&raw, context);
        self.store.replace_text(session_id, &raw, &processed.normalized, &processed.final_text).map_err(|error| error.to_string())?;
        Ok(processed.final_text)
    }

    /// A file or voice message to text, Plus and Pro: the path of a dropped file, or the bytes of a
    /// picked one with its extension. The text goes through the same cleanup as a dictation and is
    /// kept, sealed, in the Files page's own history for as long as the retention setting says. Blocks while the parts go: call it from a thread of its own.
    /// `seconds_left` is the plan's, from the account; the backend checks it again either way.
    pub fn transcribe_file(
        &self,
        file: FileInput,
        seconds_left: Option<u64>,
        progress: &dyn Fn(FileProgress),
        cancel: &AtomicBool,
    ) -> Result<FileDone, FileError> {
        let link = self.cloud.as_ref().ok_or(FileError::Cloud { kind: ErrorKind::AuthExpired, text: String::new() })?;
        let settings = self.store.settings();
        let dictionary = self.store.dictionary();
        let options = yozma_files::FileOptions {
            language_hints: settings.language_hints.clone(),
            verbatim: settings.stt_mode == yozma_core::settings::SttMode::Verbatim,
            vocabulary: yozma_text::vocabulary(&dictionary, FILE_VOCABULARY),
            seconds_left,
        };
        let name = file.name();
        let mut source: Box<dyn yozma_files::AudioSource> = match file {
            FileInput::Path(path) => Box::new(yozma_files::decode::FileSource::new(path)),
            FileInput::Bytes { bytes, extension, .. } => Box::new(yozma_files::decode::BytesSource::new(bytes, Some(extension))),
        };
        let clean = |raw: &str| {
            let snippets = self.store.snippets();
            let context = yozma_core::pipeline::Context {
                settings: &settings,
                dictionary: &dictionary,
                snippets: &snippets,
                style: settings.style_other,
                plain: false,
            };
            yozma_core::pipeline::process(raw, context).final_text
        };
        match link.transcribe_file(source.as_mut(), &options, progress, cancel) {
            Ok(done) => {
                let text = clean(&done.text);
                let history_id = self.store.add_file_transcript(&name, done.seconds, &text).unwrap_or_else(|error| {
                    log::warn!("could not keep a file's text in the history: {error}");
                    None
                });
                self.store.count_use("feature.file");
                Ok(FileDone { text, seconds: done.seconds, seconds_left: done.usage.and_then(|usage| usage.remaining_seconds), history_id })
            }
            // What came back before the stop is still worth showing, cleaned up the same way.
            Err(FileError::Cancelled { text }) => Err(FileError::Cancelled { text: clean(&text) }),
            Err(FileError::Cloud { kind, text }) => Err(FileError::Cloud { kind, text: clean(&text) }),
            Err(other) => Err(other),
        }
    }

    /// `None` when dictation does not go through the backend: fake speech or a local key.
    pub fn cloud(&self) -> Option<&CloudLink> {
        self.cloud.as_ref()
    }

    /// Tells the engine to pick up changed settings and dictionary.
    pub fn settings_changed(&self) {
        let _ = self.sender.send(EngineEvent::SettingsChanged);
    }

    /// The same, and the keyboard hook hears which digits are now taken.
    pub fn transforms_changed(&self) {
        self.hook_control.set_transform_digits(transform_digits(&self.store));
        self.settings_changed();
    }

    /// The key for talking to an assistant was turned on or off, or is another one now.
    #[cfg(windows)]
    pub fn assistant_key_changed(&self) {
        self.hook_control.set_assistant_key(talk::key(&self.store));
    }

    /// After clearing history or signing out, "insert the last text" has nothing left to insert.
    pub fn forget_last_text(&self) {
        let _ = self.sender.send(EngineEvent::ForgetLastText);
    }

    /// The bar says this once it has nothing else to show.
    /// What the backend switched off for this account.
    pub fn flags(&self) -> &flags::Flags {
        &self.flags
    }

    /// Something failed that we should hear of. `place` is where in the code, never what was said.
    pub fn note_fault(&self, kind: FaultKind, place: &str) {
        self.faults.note(kind, place);
    }

    /// What can go with a message to us, for the person to read first.
    pub fn support_details(&self) -> String {
        support::details(&self.data_dir, self.store.settings().locale.as_str())
    }

    pub fn announce(&self, notice: Notice) {
        let _ = self.sender.send(EngineEvent::Announce(notice));
    }

    /// The same thing a click on the bar does.
    pub fn press_bar_button(&self, action: BarAction) {
        let _ = self.sender.send(EngineEvent::Bar(action));
    }
}

/// The store as the engine sees it, which also notices when the voice profile opens.
struct AnnouncingStore {
    store: Store,
    engine: std::sync::mpsc::Sender<EngineEvent>,
    /// Given each finished dictation; sends nothing unless the person agreed to donate.
    donor: Option<yozma_cloud::Donor>,
    uses: Mutex<uses::Uses>,
}

impl SessionStore for AnnouncingStore {
    fn count(&self, name: &'static str) {
        self.store.count_use(name);
    }

    fn save(&self, record: yozma_core::record::SessionRecord) {
        for name in self.uses.lock().unwrap().of(&record) {
            self.store.count_use(name);
        }
        let finished = record.word_count > 0 && matches!(record.state.as_str(), "done" | "copied");
        if finished && let Some(donor) = &self.donor {
            donor.finished(&record);
        }
        self.store.save(record);
        if finished {
            // Counting waits for the write, and the engine must not.
            let (store, engine) = (self.store.clone(), self.engine.clone());
            let _ = std::thread::Builder::new().name("yozma-voice-ready".into()).spawn(move || {
                if store.voice_profile_newly_ready().unwrap_or(false) {
                    let _ = engine.send(EngineEvent::Announce(Notice::VoiceReady));
                }
            });
        }
    }

    fn dictionary(&self) -> Vec<yozma_text::DictionaryEntry> {
        self.store.dictionary()
    }

    fn settings(&self) -> yozma_core::settings::Settings {
        self.store.settings()
    }

    fn snippets(&self) -> Vec<yozma_text::Snippet> {
        self.store.snippets()
    }

    fn transforms(&self) -> Vec<yozma_core::transforms::Transform> {
        self.store.transforms()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.meetings.close();
        let _ = self.sender.send(EngineEvent::Shutdown);
        if let Some(engine) = self.engine.take() {
            let _ = engine.join();
        }
        // Otherwise a paste in the last half second would leave the user's clipboard replaced.
        wait_for_pending_restore();
        self.store.flush();
        log::info!("stopped");
    }
}

/// Reads the store of a data folder without starting anything, for reports.
pub fn open_store(data_dir: &Path, credentials: CredentialChoice) -> Result<Store, StartError> {
    Store::open(&data_dir.join("yozma.db"), account::text_key(credentials)).map_err(StartError::Store)
}
