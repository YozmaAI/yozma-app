//! Test only: dictation heard on the device by tinyasr (github.com/dkaraush/tinyasr, Zipformers
//! of about 39 MB each), with the backend's own routes as the way out. Yozma's two speech settings
//! each get a model: Uzbek (with English) from `uz.tzf`, Russian (with English) from `en-ru-uk.tzf`.
//!
//! tinyasr and its models are GPL-3.0-or-later. Whether Yozma uses it, and opens its source for
//! it, is still to be decided, so only test builds turn this on.
//!
//! A [`LocalFirst`] sits where each of the backend's routes sat. A signed-in account dictates on
//! the device; the backend hears a dictation only when the device cannot (no model for that
//! setting, a model that will not load, a dictation that fails or runs past the engine's deadline),
//! so the backend is the backup. Dictations heard here are recorded under [`PROVIDER`] and are not
//! reported to the backend, so the word limit does not apply to them.
//!
//! On the device the audio never leaves it. Usage is still counted: the engine
//! reports words and seconds for every dictation, whichever provider heard it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use yozma_core::errors::ErrorCode;
use yozma_core::ports::{SttEvent, SttEvents, SttFailure, SttProvider, SttRequest, SttSession};
use yozma_core::sentences::Said;

pub mod tee;

/// What the person dictates in, from the app's speech setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// "uz-UZ,en-US": Uzbek, English words and all.
    Uzbek,
    /// "ru-RU,en-US".
    Russian,
}

impl Voice {
    /// The setting's first hint names the language; none means the default, Uzbek. Anything else
    /// is not heard here.
    pub fn of(request: &SttRequest) -> Option<Self> {
        match request.language_hints.first().map(|hint| hint.to_ascii_lowercase()) {
            None => Some(Voice::Uzbek),
            Some(hint) if hint.starts_with("uz") => Some(Voice::Uzbek),
            Some(hint) if hint.starts_with("ru") => Some(Voice::Russian),
            Some(_) => None,
        }
    }

    fn file(self) -> &'static str {
        match self {
            Voice::Uzbek => "uz.tzf",
            Voice::Russian => "en-ru-uk.tzf",
        }
    }

    /// The model's languages a dictation may use. With two, each pass runs in both and the surer
    /// one wins, so English heard in an Uzbek or Russian setting comes out as English.
    fn languages(self) -> &'static [&'static str] {
        match self {
            // The Uzbek model writes Uzbek in the 2026 Latin alphabet, with punctuation.
            Voice::Uzbek => UZBEK_LANGUAGES,
            Voice::Russian => &["ru", "en"],
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// As the history names it.
    fn model(self) -> &'static str {
        match self {
            Voice::Uzbek => "uz",
            Voice::Russian => "en-ru-uk",
        }
    }
}

/// Uzbek alone: English words still come out well, Russian ones in Latin, and it is the fastest.
const UZBEK_LANGUAGES: &[&str] = &["uz-Latn"];
/// Past four threads the model gets little faster, and the rest of the app wants some CPU too.
const MOST_THREADS: usize = 4;

#[cfg(embedded_model)]
static EMBEDDED_UZBEK: &[u8] = include_bytes!(concat!(env!("YOZMA_TINYASR_DIR"), "/uz.tzf"));
#[cfg(embedded_russian)]
static EMBEDDED_RUSSIAN: &[u8] = include_bytes!(concat!(env!("YOZMA_TINYASR_DIR"), "/en-ru-uk.tzf"));
#[cfg(embedded_model)]
static EMBEDDED_VAD: &[u8] = include_bytes!(concat!(env!("YOZMA_TINYASR_DIR"), "/silero_vad.onnx"));

/// Where the model files come from.
#[derive(Debug, Clone)]
pub enum ModelSource {
    /// Built into the binary (`YOZMA_TINYASR_DIR` at build time).
    Embedded,
    /// A folder with `uz.tzf`, `silero_vad.onnx` and, for Russian, `en-ru-uk.tzf`, ungzipped.
    Folder(PathBuf),
}

impl ModelSource {
    /// Built in when this build has them, else the first folder that holds them: the one named by
    /// `YOZMA_TINYASR_DIR` at run time, then `tinyasr` beside the program (on a Mac also in its
    /// Resources). None when there are no models anywhere.
    pub fn find() -> Option<Self> {
        if cfg!(embedded_model) {
            return Some(ModelSource::Embedded);
        }
        let mut folders: Vec<PathBuf> = std::env::var_os("YOZMA_TINYASR_DIR").map(PathBuf::from).into_iter().collect();
        if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
            folders.push(dir.join("tinyasr"));
            folders.push(dir.join("../Resources/tinyasr"));
        }
        folders.into_iter().find(|dir| dir.join("uz.tzf").is_file() && dir.join("silero_vad.onnx").is_file()).map(ModelSource::Folder)
    }

    /// Whether this voice has a model here, without loading it.
    fn has(&self, voice: Voice) -> bool {
        match (self, voice) {
            (ModelSource::Embedded, Voice::Uzbek) => cfg!(embedded_model),
            (ModelSource::Embedded, Voice::Russian) => cfg!(embedded_russian),
            (ModelSource::Folder(dir), voice) => dir.join(voice.file()).is_file(),
        }
    }

    #[cfg(embedded_model)]
    fn embedded(voice: Voice) -> Option<&'static [u8]> {
        match voice {
            #[cfg(embedded_model)]
            Voice::Uzbek => Some(EMBEDDED_UZBEK),
            #[cfg(embedded_russian)]
            Voice::Russian => Some(EMBEDDED_RUSSIAN),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    fn load(&self, voice: Voice) -> Result<tinyasr::Models, String> {
        let started = Instant::now();
        let mut models = match self {
            #[cfg(embedded_model)]
            ModelSource::Embedded => {
                let asr = Self::embedded(voice).ok_or_else(|| format!("this build has no {}", voice.file()))?;
                tinyasr::Models::load(tinyasr::Files { asr, vad: EMBEDDED_VAD })
            }
            #[cfg(not(embedded_model))]
            ModelSource::Embedded => return Err(format!("this build has no models built in ({voice:?})")),
            ModelSource::Folder(dir) => {
                let read = |name: &str| std::fs::read(dir.join(name)).map_err(|error| format!("reading {name}: {error}"));
                let (asr, vad) = (read(voice.file())?, read("silero_vad.onnx")?);
                tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad })
            }
        }
        .map_err(|error| format!("loading {}: {error}", voice.file()))?;
        if let Some(missing) = voice.languages().iter().find(|code| !models.langs().contains(code)) {
            return Err(format!("{} has no {missing}", voice.file()));
        }
        let threads = threads();
        models.set_threads(threads);
        log::info!("tinyasr {} loaded in {} ms, {threads} threads", voice.file(), started.elapsed().as_millis());
        Ok(models)
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from).clamp(1, MOST_THREADS)
}

type Slot = Arc<OnceLock<Result<tinyasr::Models, String>>>;

/// Speech to text on this device. One model per voice, each loaded the first time it is needed.
pub struct TinyAsr {
    source: ModelSource,
    models: [Slot; 2],
}

impl TinyAsr {
    pub fn new(source: ModelSource) -> Self {
        Self { source, models: Default::default() }
    }

    /// Whether this voice can be heard here: its model is present and has not failed to load.
    /// Once it fails, that voice goes to the backend from then on.
    fn usable(&self, voice: Voice) -> bool {
        self.source.has(voice) && !matches!(self.models[voice.index()].get(), Some(Err(_)))
    }

    /// Loads one voice's model in the background, so the first dictation does not wait for it.
    fn prepare_voice(&self, voice: Voice) {
        if !self.source.has(voice) {
            return;
        }
        let (cell, source) = (self.models[voice.index()].clone(), self.source.clone());
        std::thread::Builder::new()
            .name("yozma-tinyasr-load".into())
            .spawn(move || {
                models(&cell, &source, voice);
            })
            .ok();
    }

    /// A finished stretch of speech, in one careful pass. Loads the model if need be. Takes about a
    /// tenth of the audio's length. With `within`, only words said in one of those spans (seconds)
    /// are given back: the audio may hold others that are not wanted.
    pub fn hear(&self, voice: Voice, audio: &[f32], within: Option<&[(f32, f32)]>) -> Result<Vec<Said>, String> {
        let models = models(&self.models[voice.index()], &self.source, voice).as_ref().map_err(Clone::clone)?;
        let wanted = |word: &tinyasr::Word| {
            let middle = (word.start + word.end) / 2.0;
            within.is_none_or(|spans| spans.iter().any(|&(from, to)| (from..=to).contains(&middle)))
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tinyasr::Transcription::new(models, audio, voice.languages(), tinyasr::DEFAULT_BEAM)
                .filter_map(|mut words| {
                    words.retain(wanted);
                    let start = words.first()?.start;
                    Some(Said { start, words: words.iter().map(|word| (word.start, word.end)).collect(), text: text_of(&words, voice) })
                })
                .collect()
        }))
        .map_err(|_| "tinyasr stopped on an internal error".into())
    }

    fn open_voice(&self, voice: Voice, events: SttEvents) -> Box<dyn SttSession> {
        let (sender, receiver) = channel();
        let (cell, source) = (self.models[voice.index()].clone(), self.source.clone());
        let spawned =
            std::thread::Builder::new().name("yozma-tinyasr".into()).spawn(move || listen(&cell, &source, voice, &receiver, &events));
        if let Err(error) = spawned {
            log::error!("tinyasr: no thread: {error}");
        }
        Box::new(LocalSession { sender: Some(sender) })
    }
}

fn models<'a>(
    cell: &'a OnceLock<Result<tinyasr::Models, String>>,
    source: &ModelSource,
    voice: Voice,
) -> &'a Result<tinyasr::Models, String> {
    cell.get_or_init(|| {
        let loaded = source.load(voice);
        if let Err(error) = &loaded {
            log::error!("tinyasr: {error}");
        }
        loaded
    })
}

enum Message {
    Audio(Vec<f32>),
    Finish,
}

struct LocalSession {
    sender: Option<Sender<Message>>,
}

impl SttSession for LocalSession {
    fn push(&mut self, samples: &[i16]) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Message::Audio(samples.iter().map(|&sample| f32::from(sample) / 32_768.0).collect()));
        }
    }

    fn finish(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Message::Finish);
        }
    }
}

fn failed(events: &SttEvents, detail: impl Into<String>) {
    // The engine still holds the audio and sends it to the backend.
    events(SttEvent::Failed(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: detail.into() }));
}

/// One dictation, on its own thread: words are worked out while the person is still speaking,
/// so little is left to do once they let go.
fn listen(
    cell: &OnceLock<Result<tinyasr::Models, String>>,
    source: &ModelSource,
    voice: Voice,
    audio: &Receiver<Message>,
    events: &SttEvents,
) {
    let models = match models(cell, source, voice) {
        Ok(models) => models,
        Err(error) => return failed(events, format!("tinyasr: {error}")),
    };
    events(SttEvent::Ready);
    let started = Instant::now();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let options = tinyasr::Options {
            clock: Some(Box::new(move || started.elapsed().as_secs_f64())),
            low_cpu: threads() <= 2,
            ..Default::default()
        };
        let mut session = tinyasr::Session::new(models, voice.languages(), options);
        let mut heard = Heard::default();
        // Nothing heard is shown as nothing, so an empty start sends nothing.
        let mut shown: (Option<Instant>, String) = (None, String::new());
        let mut unshown = false;
        let mut seconds = 0.0;
        loop {
            match audio.recv() {
                Ok(Message::Audio(samples)) => {
                    seconds += samples.len() as f64 / f64::from(tinyasr::SAMPLE_RATE);
                    // A change that came too soon after the last one waits for the next audio, so
                    // the bar never stays behind once the person pauses.
                    unshown |= heard.take(session.push(&samples));
                    if unshown && shown.0.is_none_or(|at| at.elapsed() >= LIVE_EVERY) {
                        unshown = false;
                        let text = text_of(&heard.so_far(), voice);
                        if shown.1 != text {
                            events(SttEvent::Live(text.clone()));
                            shown = (Some(Instant::now()), text);
                        }
                    }
                }
                Ok(Message::Finish) => {
                    let finishing = Instant::now();
                    heard.take(session.finish());
                    // Never the words: only how long it took.
                    log::info!("tinyasr: {seconds:.1} s of audio, {} ms after the key", finishing.elapsed().as_millis());
                    return Some((heard.committed, seconds));
                }
                // Abandoned: nobody wants the text.
                Err(_) => return None,
            }
        }
    }));
    match outcome {
        Ok(Some((words, seconds))) => {
            let text = text_of(&words, voice);
            events(SttEvent::Final(if is_noise_tag(&text, seconds) { String::new() } else { text }));
        }
        Ok(None) => {}
        Err(_) => failed(events, "tinyasr stopped on an internal error"),
    }
}

/// Seconds in which a person says far more than one word.
const TAG_AFTER_SECONDS: f64 = 4.0;

/// The model learned from captioned videos, where a stretch with nobody speaking is marked `Musiqa`.
/// Over noise or a tune it writes that mark as if it were said. The word alone for so long a recording
/// is the mark; said by a person, it takes a second.
fn is_noise_tag(text: &str, seconds: f64) -> bool {
    let word: String = text.chars().filter(|ch| ch.is_alphabetic()).flat_map(char::to_lowercase).collect();
    seconds >= TAG_AFTER_SECONDS && matches!(word.as_str(), "musiqa" | "мусиқа" | "музыка" | "music")
}

/// How often the words heard so far are sent while the person speaks: often enough to look live,
/// rarely enough that the bar is not redrawn for every scrap of audio.
const LIVE_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

/// The words of one dictation: those that are final, and after them those that may still change.
#[derive(Default)]
struct Heard {
    committed: Vec<tinyasr::Word>,
    open: Vec<tinyasr::Word>,
}

impl Heard {
    /// Whether anything changed.
    fn take(&mut self, events: Vec<tinyasr::Event>) -> bool {
        let mut changed = false;
        for event in events {
            match event {
                tinyasr::Event::Commit(more) => {
                    // The committed words were the start of what was still open.
                    self.committed.extend(more);
                    self.open.clear();
                    changed = true;
                }
                tinyasr::Event::Replace(all) => {
                    self.committed = all;
                    changed = true;
                }
                tinyasr::Event::Partial { open, tail } => {
                    self.open = open.into_iter().chain(tail).collect();
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Everything heard so far, final or not: only for showing.
    fn so_far(&self) -> Vec<tinyasr::Word> {
        self.committed.iter().chain(&self.open).cloned().collect()
    }
}

/// The Uzbek model writes the 2026 alphabet. The text layer works from the 1995 spelling (the
/// dictionary keys and the Cyrillic conversion use it), as it gets from the backend's models,
/// and puts the person's chosen alphabet back at the end. Russian and English pass as they are.
fn text_of(words: &[tinyasr::Word], voice: Voice) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    match voice {
        Voice::Uzbek => yozma_text::new_to_legacy_latin(&text, yozma_text::ApostropheStyle::Official),
        Voice::Russian => text,
    }
}

/// Whether this account may dictate on the device: it is signed in. The backend's word limit is
/// not asked, because dictation heard here costs the backend nothing.
#[derive(Clone)]
pub struct Gate {
    signed_in: Arc<dyn Fn() -> bool + Send + Sync>,
    cloud_first: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Gate {
    pub fn new(signed_in: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self { signed_in: Arc::new(signed_in), cloud_first: Arc::new(|| false) }
    }

    /// Whether the person chose the cloud model and their plan has it (Plus and up). Asked as each
    /// dictation opens. The backend checks the plan again on its side; this only picks the order.
    #[must_use]
    pub fn with_cloud_first(mut self, cloud_first: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.cloud_first = Arc::new(cloud_first);
        self
    }

    fn allowed(&self) -> bool {
        (self.signed_in)()
    }

    fn cloud_first(&self) -> bool {
        (self.cloud_first)()
    }
}

/// The provider name dictations heard on the device are recorded under. The store does not report
/// their words to the backend, so they never count toward a plan's word limit.
pub const PROVIDER: &str = "tinyasr";

/// On the device whenever the setting's voice has a model and the account is signed in; the
/// backend's route as before otherwise. A local dictation that fails asks for the engine's
/// fallback, which is the backend, so the backend is the backup. The app puts one in front of each
/// backend route (Uzbek and Russian), all sharing one [`TinyAsr`].
pub struct LocalFirst {
    local: Arc<TinyAsr>,
    /// The voice this route is for. Each dictation still goes by its own setting.
    voice: Voice,
    backend: Arc<dyn SttProvider>,
    gate: Gate,
}

impl LocalFirst {
    pub fn new(local: Arc<TinyAsr>, voice: Voice, backend: Arc<dyn SttProvider>, gate: Gate) -> Self {
        Self { local, voice, backend, gate }
    }

    fn here(&self, voice: Voice) -> bool {
        self.gate.allowed() && self.local.usable(voice)
    }

    /// The backend hears first, with the device beside it as the backup.
    fn cloud_with_backup(&self, voice: Voice) -> bool {
        self.here(voice) && self.gate.cloud_first()
    }
}

impl SttProvider for LocalFirst {
    /// Asked just before each dictation opens, so the history says who heard it.
    fn name(&self) -> &str {
        if self.here(self.voice) && !self.cloud_with_backup(self.voice) { PROVIDER } else { self.backend.name() }
    }

    fn model(&self) -> &str {
        if !self.here(self.voice) || self.cloud_with_backup(self.voice) {
            return self.backend.model();
        }
        self.voice.model()
    }

    fn prepare(&self) {
        self.local.prepare_voice(self.voice);
        self.backend.prepare();
    }

    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        match Voice::of(&request).filter(|&voice| self.here(voice)) {
            Some(voice) if self.cloud_with_backup(voice) => tee::both(
                events,
                tee::BACKEND_GRACE,
                |events| self.backend.open(request, events),
                |events| self.local.open_voice(voice, events),
            ),
            Some(voice) => self.local.open_voice(voice, events),
            None => self.backend.open(request, events),
        }
    }
}

/// On the device or not at all: nothing said goes to the backend, even when the device fails.
pub struct OnDevice {
    local: Arc<TinyAsr>,
    voice: Voice,
    gate: Gate,
}

impl OnDevice {
    pub fn new(local: Arc<TinyAsr>, voice: Voice, gate: Gate) -> Self {
        Self { local, voice, gate }
    }
}

impl SttProvider for OnDevice {
    fn name(&self) -> &str {
        PROVIDER
    }

    fn model(&self) -> &str {
        self.voice.model()
    }

    fn prepare(&self) {
        self.local.prepare_voice(self.voice);
    }

    fn open(&self, _request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        let refused = if !self.gate.allowed() {
            Some(ErrorCode::AuthExpired)
        } else if !self.local.usable(self.voice) {
            Some(ErrorCode::SttFailed)
        } else {
            None
        };
        let Some(code) = refused else { return self.local.open_voice(self.voice, events) };
        events(SttEvent::Failed(SttFailure { code, try_fallback: false, detail: "not heard on the device".into() }));
        Box::new(LocalSession { sender: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use yozma_core::fake::FakeStt;

    fn word(text: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word { text: text.into(), start: 0.0, end: 0.0, join }
    }

    #[test]
    fn a_caption_mark_over_noise_is_no_dictation() {
        assert!(is_noise_tag("Musiqa.", 8.8));
        assert!(is_noise_tag("Музыка", 5.0));
        // Said on its own, or within a sentence, it is a word like any other.
        assert!(!is_noise_tag("Musiqa.", 1.2));
        assert!(!is_noise_tag("Musiqa yoqdi.", 8.8));
        assert!(!is_noise_tag("", 8.8));
    }

    #[test]
    fn words_become_the_1995_spelling_the_text_layer_expects() {
        let words = [word("Bugun", false), word("şaharga", false), word("boramiz", false), word(".", true)];
        assert_eq!(text_of(&words, Voice::Uzbek), "Bugun shaharga boramiz.");
        assert_eq!(text_of(&[word("Öqituvçi", false), word("keldi.", false)], Voice::Uzbek), "Oʻqituvchi keldi.");
    }

    #[test]
    fn russian_passes_as_it_is() {
        assert_eq!(text_of(&[word("Привет", false), word(",", true), word("мир", false)], Voice::Russian), "Привет, мир");
    }

    #[test]
    fn the_setting_picks_the_voice() {
        let request =
            |hints: &[&str]| SttRequest { language_hints: hints.iter().map(ToString::to_string).collect(), ..SttRequest::default() };
        assert_eq!(Voice::of(&request(&["uz-UZ", "en-US"])), Some(Voice::Uzbek));
        assert_eq!(Voice::of(&request(&["ru-RU", "en-US"])), Some(Voice::Russian));
        assert_eq!(Voice::of(&request(&[])), Some(Voice::Uzbek));
        assert_eq!(Voice::of(&request(&["en-US"])), None);
    }

    #[test]
    fn replace_takes_the_place_of_everything_committed() {
        let mut heard = Heard { committed: vec![word("a", false)], open: Vec::new() };
        heard.take(vec![tinyasr::Event::Commit(vec![word("b", false)]), tinyasr::Event::Replace(vec![word("c", false)])]);
        assert_eq!(heard.committed, [word("c", false)]);
    }

    #[test]
    fn what_is_still_open_is_shown_after_the_final_words_but_never_kept() {
        let mut heard = Heard::default();
        assert!(!heard.take(vec![tinyasr::Event::Language("uz-Latn".into())]));
        assert!(heard.take(vec![tinyasr::Event::Partial { open: vec![word("bugun", false)], tail: vec![word("şa", false)] }]));
        assert_eq!(text_of(&heard.so_far(), Voice::Uzbek), "bugun sha");
        assert!(heard.committed.is_empty());
        heard.take(vec![
            tinyasr::Event::Commit(vec![word("Bugun", false)]),
            tinyasr::Event::Partial { open: Vec::new(), tail: vec![word("şahar", false)] },
        ]);
        assert_eq!(text_of(&heard.so_far(), Voice::Uzbek), "Bugun shahar");
        assert_eq!(heard.committed, [word("Bugun", false)]);
    }

    fn heard(provider: &dyn SttProvider, hints: &[&str]) -> Vec<SttEvent> {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = log.clone();
        let request = SttRequest { language_hints: hints.iter().map(ToString::to_string).collect(), ..SttRequest::default() };
        let mut session = provider.open(request, Arc::new(move |event| sink.lock().unwrap().push(event)));
        session.push(&[0; 16_000]);
        session.finish();
        // A debug build of the model is slow, and other tests share the machine.
        for _ in 0..3_000 {
            if log.lock().unwrap().iter().any(|event| matches!(event, SttEvent::Final(_) | SttEvent::Failed(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        log.lock().unwrap().clone()
    }

    fn missing() -> Arc<TinyAsr> {
        Arc::new(TinyAsr::new(ModelSource::Folder(PathBuf::from("/nowhere/at/all"))))
    }

    /// A folder whose model files are there but are not models.
    fn broken() -> Arc<TinyAsr> {
        let dir = std::env::temp_dir().join(format!("yozma-local-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["uz.tzf", "en-ru-uk.tzf", "silero_vad.onnx"] {
            std::fs::write(dir.join(name), b"not a model").unwrap();
        }
        Arc::new(TinyAsr::new(ModelSource::Folder(dir)))
    }

    #[test]
    fn signed_out_the_backend_hears_and_is_named() {
        let provider = LocalFirst::new(broken(), Voice::Uzbek, Arc::new(FakeStt::text("bulutdan")), Gate::new(|| false));
        assert_eq!(provider.name(), "fake");
        assert!(heard(&provider, &["uz-UZ"]).contains(&SttEvent::Final("bulutdan".into())));
    }

    #[test]
    fn a_voice_without_a_model_stays_with_the_backend() {
        let provider = LocalFirst::new(missing(), Voice::Russian, Arc::new(FakeStt::text("из облака")), Gate::new(|| true));
        assert_eq!(provider.name(), "fake");
        assert!(heard(&provider, &["ru-RU"]).contains(&SttEvent::Final("из облака".into())));
    }

    #[test]
    fn a_setting_the_device_does_not_hear_stays_with_the_backend() {
        let provider = LocalFirst::new(broken(), Voice::Uzbek, Arc::new(FakeStt::text("from the cloud")), Gate::new(|| true));
        assert!(heard(&provider, &["en-US"]).contains(&SttEvent::Final("from the cloud".into())));
    }

    #[test]
    fn a_model_that_will_not_load_asks_for_the_backend_then_steps_aside() {
        let provider = LocalFirst::new(broken(), Voice::Russian, Arc::new(FakeStt::text("из облака")), Gate::new(|| true));
        assert_eq!(provider.name(), PROVIDER);
        let first = heard(&provider, &["ru-RU"]);
        assert!(first.iter().any(|event| matches!(event, SttEvent::Failed(SttFailure { try_fallback: true, .. }))), "{first:?}");
        assert_eq!(provider.name(), "fake");
        assert!(heard(&provider, &["ru-RU"]).contains(&SttEvent::Final("из облака".into())));
    }

    #[test]
    fn with_the_cloud_model_chosen_the_backend_hears_and_is_named() {
        let gate = Gate::new(|| true).with_cloud_first(|| true);
        let provider = LocalFirst::new(broken(), Voice::Uzbek, Arc::new(FakeStt::text("bulutdan")), gate);
        assert_eq!(provider.name(), "fake");
        assert!(heard(&provider, &["uz-UZ"]).contains(&SttEvent::Final("bulutdan".into())));
    }

    #[cfg(embedded_model)]
    #[test]
    fn signed_in_the_device_hears_without_the_backend() {
        let backend = Arc::new(FakeStt::text("bulutdan"));
        let provider = LocalFirst::new(Arc::new(TinyAsr::new(ModelSource::Embedded)), Voice::Uzbek, backend.clone(), Gate::new(|| true));
        assert_eq!(provider.name(), PROVIDER);
        let events = heard(&provider, &["uz-UZ", "en-US"]);
        assert!(events.iter().any(|event| matches!(event, SttEvent::Final(text) if text != "bulutdan")), "{events:?}");
        assert_eq!(backend.received_samples.load(std::sync::atomic::Ordering::Relaxed), 0);
    }
}
