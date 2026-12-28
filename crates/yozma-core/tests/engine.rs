//! Whole dictations through the real engine and session machine, with fakes at the edges.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use yozma_core::Assistant;
use yozma_core::ErrorCode;
use yozma_core::Trigger;
use yozma_core::audio::CHUNK_SAMPLES;
use yozma_core::engine::{Deps, Engine, EngineEvent, Hotkey};
use yozma_core::fake::{FakeAudio, FakeBar, FakeDesktop, FakeReply, FakeRewriter, FakeStore, FakeStt};
use yozma_core::ports::{
    BarAction, BarView, Cue, Notice, PlanLimits, RewriteTask, Rewriter, ShortText, SttEvent, SttEvents, SttFailure, SttProvider,
    SttRequest, SttSession,
};
use yozma_core::session::TAIL_MS;
use yozma_core::settings::{BAR_X_MIDDLE, BarPosition, Cleanup, SpeechEngine};
use yozma_core::transforms::{Transform, builtin_transforms};
use yozma_text::{DictionaryEntry, Snippet, TermKind, TextStyle};

struct Rig {
    sender: Sender<EngineEvent>,
    thread: Option<JoinHandle<()>>,
    bar: FakeBar,
    desktop: FakeDesktop,
    store: FakeStore,
    mic_open: Arc<std::sync::atomic::AtomicBool>,
    audio_delivered: Arc<std::sync::atomic::AtomicU64>,
    audio_chunks: u64,
}

struct Setup {
    audio: FakeAudio,
    stt: Arc<FakeStt>,
    other_stt: Option<Arc<dyn SttProvider>>,
    limits: Arc<PlanLimits>,
    russian: Option<Arc<FakeStt>>,
    fallback: Option<Arc<FakeStt>>,
    on_device: Option<Arc<FakeStt>>,
    rewriter: Option<Arc<FakeRewriter>>,
    store: FakeStore,
    desktop: FakeDesktop,
}

impl Setup {
    /// With cleanup off: most of these are about what happens to a dictation, not to its text.
    fn new(stt: FakeStt) -> Self {
        let store = FakeStore::default();
        store.settings.lock().unwrap().cleanup = Cleanup::None;
        Self {
            audio: FakeAudio::speech(10),
            stt: Arc::new(stt),
            other_stt: None,
            limits: Arc::default(),
            russian: None,
            fallback: None,
            on_device: None,
            rewriter: None,
            store,
            desktop: FakeDesktop::default(),
        }
    }

    fn start(self) -> Rig {
        let (sender, events) = mpsc::channel();
        let bar = FakeBar::default();
        let desktop = self.desktop;
        let store = self.store;
        let mic_open = self.audio.open.clone();
        let audio_delivered = self.audio.delivered.clone();
        let audio_chunks = self.audio.chunks.len() as u64;
        let deps = Deps {
            limits: self.limits.clone(),
            audio: Box::new(self.audio),
            stt: self.other_stt.unwrap_or(self.stt as Arc<dyn SttProvider>),
            russian: self.russian.map(|russian| russian as Arc<dyn SttProvider>),
            fallback: self.fallback.map(|fallback| fallback as Arc<dyn SttProvider>),
            on_device: self.on_device.map(|device| [device.clone() as Arc<dyn SttProvider>, device]),
            rewriter: self.rewriter.map(|rewriter| rewriter as Arc<dyn Rewriter>),
            desktop: Box::new(desktop.clone()),
            bar: Box::new(bar.clone()),
            store: Box::new(store.clone()),
        };
        let engine = Engine::new(deps, events, sender.clone());
        let thread = std::thread::spawn(move || engine.run());
        Rig { sender, thread: Some(thread), bar, desktop, store, mic_open, audio_delivered, audio_chunks }
    }
}

impl Rig {
    fn press(&self) {
        self.send(EngineEvent::Hotkey(Hotkey::Start(Trigger::PushToTalk)));
    }

    fn release(&self) {
        self.send(EngineEvent::Hotkey(Hotkey::Stop));
    }

    fn send(&self, event: EngineEvent) {
        self.sender.send(event).unwrap();
    }

    fn views(&self) -> Vec<BarView> {
        self.bar.views.lock().unwrap().clone()
    }

    fn last_state(&self) -> Option<String> {
        self.store.saved.lock().unwrap().last().map(|record| record.state.clone())
    }

    fn wait_for_view(&self, wanted: BarView) {
        wait_until(|| self.views().contains(&wanted), &format!("{wanted:?}, saw {:?}", self.views()));
    }

    fn wait_for_state(&self, wanted: &str) {
        wait_until(|| self.last_state().as_deref() == Some(wanted), &format!("state {wanted}, saw {:?}", self.last_state()));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.sender.send(EngineEvent::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn wait_until(mut condition: impl FnMut() -> bool, what: &str) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Presses, and returns once every chunk is on its way. Chunks and keys share one channel, so what
/// is sent next reaches the engine after all of them, however busy the machine is. A fixed wait
/// here once cut a dictation short on a loaded machine, and it failed as "too short".
fn press_and_speak(rig: &Rig) {
    let before = rig.audio_delivered.load(Ordering::SeqCst);
    rig.press();
    wait_until(|| rig.mic_open.load(Ordering::SeqCst), "mic open");
    wait_until(|| rig.audio_delivered.load(Ordering::SeqCst) >= before + rig.audio_chunks, "all the audio");
}

fn press_and_release(rig: &Rig) {
    press_and_speak(rig);
    rig.release();
}

fn failure(code: ErrorCode, try_fallback: bool) -> SttFailure {
    SttFailure { code, try_fallback, detail: String::new() }
}

#[test]
fn a_dictation_ends_with_normalised_text_in_the_target() {
    let rig = Setup::new(FakeStt::text("Ўзбекистон гўзал.")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");

    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Özbekiston gözal. "]);
    assert!(!rig.mic_open.load(Ordering::SeqCst), "the mic closes after the tail");
    assert!(rig.views().contains(&BarView::Inserted { can_restore_original: true }));

    let saved = rig.store.saved.lock().unwrap();
    let record = saved.last().unwrap();
    assert_eq!(record.raw.as_deref(), Some("Ўзбекистон гўзал."));
    assert_eq!(record.final_text.as_deref(), Some("Özbekiston gözal."));
    assert_eq!(record.word_count, 2);
    assert_eq!(record.duration_ms, 1_000, "kept even though the audio is gone");
    assert_eq!(record.app_category, "notes");
    assert_eq!(record.locale_hint, "uz-UZ,en-US");
    assert_eq!(record.attempts.len(), 1);
    assert_eq!(record.attempts[0].result, "ok");
    assert!(record.latency.release_to_text_ms.unwrap() >= TAIL_MS, "includes the tail");
}

#[test]
fn the_sounds_mark_the_start_and_the_closed_microphone_and_can_be_turned_off() {
    let rig = Setup::new(FakeStt::text("salom")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.cues.lock().unwrap(), [Cue::Start, Cue::Stop]);

    let quiet = Setup::new(FakeStt::text("salom"));
    quiet.store.settings.lock().unwrap().sounds = false;
    let rig = quiet.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rig.desktop.cues.lock().unwrap().is_empty());
}

#[test]
fn the_bar_learns_where_to_sit_at_the_start_and_when_it_changes() {
    let setup = Setup::new(FakeStt::text("salom"));
    let store = setup.store.clone();
    let rig = setup.start();
    assert_eq!(*rig.bar.position.lock().unwrap(), Some((BarPosition::Bottom, BAR_X_MIDDLE)));

    {
        let mut settings = store.settings.lock().unwrap();
        settings.bar_position = BarPosition::Top;
        settings.bar_x = 120;
    }
    rig.send(EngineEvent::SettingsChanged);
    wait_until(|| *rig.bar.position.lock().unwrap() == Some((BarPosition::Top, 120)), "the new position");
}

#[test]
fn whoever_chose_russian_goes_to_its_own_provider_and_can_change_their_mind() {
    let mut setup = Setup::new(FakeStt::text("salom"));
    setup.russian = Some(Arc::new(FakeStt::text("Привет")));
    let store = setup.store.clone();
    let rig = setup.start();

    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["salom "], "the main provider unless Russian was chosen");

    store.settings.lock().unwrap().language_hints = vec!["ru-RU".into(), "en-US".into()];
    rig.send(EngineEvent::SettingsChanged);
    press_and_release(&rig);
    wait_until(|| rig.desktop.inserted.lock().unwrap().len() == 2, "a second insertion");
    assert_eq!(rig.desktop.inserted.lock().unwrap()[1], "Привет ");
}

#[test]
fn nothing_said_is_lost_while_the_connection_is_still_setting_up() {
    let mut stt = FakeStt::text("salom");
    stt.ready_after = Duration::from_millis(200);
    let mut setup = Setup::new(stt);
    setup.audio = FakeAudio::speech(25);
    let received = setup.stt.received_samples.clone();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(received.load(Ordering::SeqCst), 25 * CHUNK_SAMPLES as u64);
}

#[test]
fn the_text_is_written_down_before_insertion() {
    let rig = Setup::new(FakeStt::text("salom")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    let saved = rig.store.saved.lock().unwrap();
    let inserting = saved.iter().find(|record| record.state == "inserting").unwrap();
    assert_eq!(inserting.final_text.as_deref(), Some("salom"));
    assert!(inserting.attempts.is_empty());
}

#[test]
fn a_refused_insert_keeps_the_text_and_copy_works() {
    let rig = Setup::new(FakeStt::text("maxfiy gap")).start();
    *rig.desktop.refuse_with.lock().unwrap() = Some(ErrorCode::TargetPassword);
    press_and_release(&rig);
    rig.wait_for_state("copied");

    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
    assert!(rig.views().contains(&BarView::TextReady { code: ErrorCode::TargetPassword }));
    {
        let saved = rig.store.saved.lock().unwrap();
        let record = saved.last().unwrap();
        assert_eq!(record.final_text, None, "a password must not reach the history");
        assert_eq!(record.raw, None);
        assert_eq!(record.error_code, Some("TARGET_PASSWORD"));
        assert_eq!(record.attempts[0].result, "refused");
    }
    rig.send(EngineEvent::Bar(BarAction::Copy));
    wait_until(|| !rig.desktop.copied.lock().unwrap().is_empty(), "copy");
    assert_eq!(*rig.desktop.copied.lock().unwrap(), ["maxfiy gap"]);
}

#[test]
fn the_fallback_finishes_what_a_dead_connection_could_not() {
    let primary = FakeStt::new("live", vec![FakeReply::Fail(failure(ErrorCode::SttFailed, true))]);
    let mut setup = Setup::new(primary);
    let fallback = Arc::new(FakeStt::new("file", vec![FakeReply::Text("zaxira matni".into())]));
    setup.fallback = Some(fallback.clone());
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["zaxira matni "]);
    assert_eq!(fallback.received_samples.load(Ordering::SeqCst), 10 * CHUNK_SAMPLES as u64, "all audio is resent");
    assert_eq!(rig.store.saved.lock().unwrap().last().unwrap().stt_provider, "file");
}

#[test]
fn offline_keeps_the_audio_and_retry_works() {
    let stt = FakeStt::new("live", vec![FakeReply::Fail(failure(ErrorCode::NetOffline, false)), FakeReply::Text("internet qaytdi".into())]);
    let rig = Setup::new(stt).start();
    press_and_release(&rig);
    rig.wait_for_view(BarView::Failed { code: ErrorCode::NetOffline, can_retry: true });
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());

    rig.send(EngineEvent::Bar(BarAction::Retry));
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["internet qaytdi "]);
}

#[test]
fn esc_cancels_and_undo_brings_it_back() {
    let rig = Setup::new(FakeStt::text("qaytarilgan")).start();
    press_and_speak(&rig);
    wait_until(|| rig.desktop.cancel_armed.load(Ordering::SeqCst), "esc armed");
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
    rig.wait_for_view(BarView::Cancelled);
    assert!(!rig.mic_open.load(Ordering::SeqCst));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
    // The engine lets go of Esc right after showing the view, so this can take a moment.
    wait_until(|| !rig.desktop.cancel_armed.load(Ordering::SeqCst), "Esc going back to the app");

    rig.send(EngineEvent::Bar(BarAction::UndoCancel));
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["qaytarilgan "]);
}

#[test]
fn a_shortcut_on_the_dictation_key_leaves_nothing_behind() {
    let rig = Setup::new(FakeStt::text("ishlatilmaydi")).start();
    press_and_speak(&rig);
    rig.send(EngineEvent::Hotkey(Hotkey::Discard));
    rig.wait_for_view(BarView::Idle);
    assert!(!rig.mic_open.load(Ordering::SeqCst));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
    assert!(rig.store.saved.lock().unwrap().is_empty(), "nothing in the history");
}

#[test]
fn a_too_short_press_is_not_sent_anywhere() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio = FakeAudio::speech(1);
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_view(BarView::Notice(Notice::TooShort));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
    assert_eq!(rig.last_state().as_deref(), Some("cancelled"));
}

#[test]
fn mic_failure_reports_its_own_reason_and_opens_the_right_settings() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio.open_error = Some(ErrorCode::MicDeniedDesktop);
    let rig = setup.start();
    rig.press();
    rig.wait_for_view(BarView::Failed { code: ErrorCode::MicDeniedDesktop, can_retry: false });
    rig.send(EngineEvent::Bar(BarAction::OpenSettings));
    wait_until(|| !rig.desktop.opened_settings.lock().unwrap().is_empty(), "settings opened");
    assert_eq!(*rig.desktop.opened_settings.lock().unwrap(), [ErrorCode::MicDeniedDesktop]);
}

const SILENT_WARNING: BarView = BarView::Listening { hands_free: false, warning: Some(ErrorCode::MicSilent) };

#[test]
fn a_muted_mic_warns_while_listening() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio.chunks = vec![vec![0; CHUNK_SAMPLES]; 25];
    let rig = setup.start();
    rig.press();
    rig.wait_for_view(SILENT_WARNING);
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
}

#[test]
fn a_mic_that_opens_but_sends_nothing_still_gets_the_warning() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio.chunks = Vec::new();
    let rig = setup.start();
    rig.press();
    rig.wait_for_view(SILENT_WARNING);
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
}

#[test]
fn a_mic_that_opens_late_is_not_called_silent_before_it_was_heard() {
    let mut setup = Setup::new(FakeStt::text("salom"));
    // As on the Realtek array in a user's log: 1.4 s to open, then a moment of zeros while it settles.
    setup.audio.open_after = Duration::from_millis(1_400);
    setup.audio.chunks = [vec![vec![0; CHUNK_SAMPLES]; 3], vec![vec![4_000; CHUNK_SAMPLES]; 30]].concat();
    setup.audio.pace = Duration::from_millis(100);
    let rig = setup.start();
    rig.press();
    // Past the old 1.5 s from the press, and past 2 s of the device's own audio.
    wait_until(|| rig.audio_delivered.load(Ordering::SeqCst) >= 24, "2.4 s of audio");
    assert!(!rig.views().contains(&SILENT_WARNING), "{:?}", rig.views());
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
}

#[test]
fn the_warning_goes_once_the_mic_is_heard() {
    let mut setup = Setup::new(FakeStt::text("salom"));
    setup.audio.chunks = [vec![vec![0; CHUNK_SAMPLES]; 25], vec![vec![4_000; CHUNK_SAMPLES]; 10]].concat();
    setup.audio.pace = Duration::from_millis(100);
    let rig = setup.start();
    rig.press();
    rig.wait_for_view(SILENT_WARNING);
    let recovered = BarView::Listening { hands_free: false, warning: None };
    wait_until(
        || {
            let views = rig.views();
            views.iter().position(|view| *view == SILENT_WARNING).is_some_and(|warned| views[warned..].contains(&recovered))
        },
        "the warning to go",
    );
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
}

#[test]
fn a_held_key_keeps_what_was_said_before_push_to_talk_began() {
    let setup = Setup::new(FakeStt::text("salom"));
    let starts = setup.audio.starts.clone();
    let received = setup.stt.received_samples.clone();
    let rig = setup.start();
    rig.send(EngineEvent::Hotkey(Hotkey::Prime));
    wait_until(|| rig.audio_delivered.load(Ordering::SeqCst) >= 10, "the audio heard during the hold");
    rig.press();
    rig.send(EngineEvent::Hotkey(Hotkey::Unprime));
    rig.release();
    rig.wait_for_state("done");
    assert_eq!(received.load(Ordering::SeqCst), 10 * CHUNK_SAMPLES as u64, "nothing said during the hold was lost");
    assert_eq!(starts.load(Ordering::SeqCst), 1, "the device was taken over, not opened again");
    let saved = rig.store.saved.lock().unwrap().last().cloned().unwrap();
    assert!(saved.latency.mic_open_ms.is_some_and(|ms| ms < 100), "{:?}", saved.latency);
}

#[test]
fn a_tap_lets_the_primed_mic_go_and_leaves_nothing() {
    let setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    let stt = setup.stt.clone();
    let rig = setup.start();
    rig.send(EngineEvent::Hotkey(Hotkey::Prime));
    wait_until(|| rig.mic_open.load(Ordering::SeqCst), "mic open");
    rig.send(EngineEvent::Hotkey(Hotkey::Unprime));
    wait_until(|| !rig.mic_open.load(Ordering::SeqCst), "mic closed");
    std::thread::sleep(Duration::from_millis(100));
    assert!(rig.views().is_empty(), "the bar never moved: {:?}", rig.views());
    assert!(rig.store.saved.lock().unwrap().is_empty());
    assert!(stt.requests.lock().unwrap().is_empty(), "nothing went anywhere");
}

#[test]
fn a_primed_mic_closes_by_itself_when_no_dictation_follows() {
    let rig = Setup::new(FakeStt::text("ishlatilmaydi")).start();
    rig.send(EngineEvent::Hotkey(Hotkey::Prime));
    wait_until(|| rig.mic_open.load(Ordering::SeqCst), "mic open");
    wait_until(|| !rig.mic_open.load(Ordering::SeqCst), "mic closed after the safety timeout");
}

#[test]
fn nothing_is_primed_while_a_dictation_is_being_finished() {
    let mut stt = FakeStt::text("salom");
    stt.reply_after = Duration::from_millis(1_000);
    let setup = Setup::new(stt);
    let starts = setup.audio.starts.clone();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_view(BarView::Processing);
    rig.send(EngineEvent::Hotkey(Hotkey::Prime));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    rig.wait_for_state("done");
}

#[test]
fn a_primed_mic_that_is_denied_fails_the_dictation_with_its_own_reason() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio.open_error = Some(ErrorCode::MicDeniedDesktop);
    let rig = setup.start();
    rig.send(EngineEvent::Hotkey(Hotkey::Prime));
    rig.press();
    rig.wait_for_view(BarView::Failed { code: ErrorCode::MicDeniedDesktop, can_retry: false });
}

#[test]
fn undo_and_restore_original_go_through_the_desktop() {
    let rig = Setup::new(FakeStt::text("Ўзбекистон")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    rig.send(EngineEvent::Bar(BarAction::RestoreOriginal));
    wait_until(|| rig.desktop.inserted.lock().unwrap().len() == 2, "original text");
    assert_eq!(rig.desktop.undo_count.load(Ordering::SeqCst), 1);
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Özbekiston ", "Ўзбекистон "]);
}

#[test]
fn a_refused_undo_inserts_nothing_more() {
    let rig = Setup::new(FakeStt::text("Ўзбекистон")).start();
    rig.desktop.undo_allowed.store(false, Ordering::SeqCst);
    press_and_release(&rig);
    rig.wait_for_state("done");
    rig.send(EngineEvent::Bar(BarAction::RestoreOriginal));
    rig.wait_for_view(BarView::Notice(Notice::UndoRefused));
    assert_eq!(rig.desktop.inserted.lock().unwrap().len(), 1);
}

#[test]
fn the_last_text_can_be_inserted_and_copied_again_by_hotkey() {
    let rig = Setup::new(FakeStt::text("salom")).start();
    rig.send(EngineEvent::Hotkey(Hotkey::InsertLast));
    rig.wait_for_view(BarView::Notice(Notice::NothingToInsert));

    press_and_release(&rig);
    rig.wait_for_state("done");
    rig.send(EngineEvent::Hotkey(Hotkey::InsertLast));
    wait_until(|| rig.desktop.inserted.lock().unwrap().len() == 2, "second insertion");
    rig.send(EngineEvent::Hotkey(Hotkey::CopyLast));
    wait_until(|| !rig.desktop.copied.lock().unwrap().is_empty(), "copy");
    assert_eq!(*rig.desktop.copied.lock().unwrap(), ["salom"]);
}

/// Says what was kept of a long dictation, then finishes the rest.
struct KeepsThenFinishes;

struct KeepsSession(SttEvents);

impl SttSession for KeepsSession {
    fn push(&mut self, _samples: &[i16]) {}

    fn finish(&mut self) {
        (self.0)(SttEvent::Kept { text: "birinchi qism".into(), unsent: vec![1; 16_000] });
        (self.0)(SttEvent::Final("oxirgi qism".into()));
    }
}

impl SttProvider for KeepsThenFinishes {
    fn name(&self) -> &str {
        "keeps"
    }

    fn model(&self) -> &str {
        "keeps"
    }

    fn open(&self, _request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        events(SttEvent::Ready);
        Box::new(KeepsSession(events))
    }
}

#[test]
fn what_a_long_dictation_kept_comes_before_what_the_retry_brings() {
    let mut setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    setup.other_stt = Some(Arc::new(KeepsThenFinishes));
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["birinçi qism oxirgi qism "]);
}

#[test]
fn how_long_a_dictation_may_be_comes_from_the_plan() {
    let setup = Setup::new(FakeStt::text("salom"));
    setup.limits.set(1, false);
    let rig = setup.start();
    rig.send(EngineEvent::Hotkey(Hotkey::Start(Trigger::HandsFree)));
    rig.wait_for_state("done");
}

#[test]
fn after_clearing_history_or_signing_out_the_last_text_is_gone() {
    let rig = Setup::new(FakeStt::text("maxfiy gap")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    rig.send(EngineEvent::ForgetLastText);
    rig.send(EngineEvent::Hotkey(Hotkey::InsertLast));
    rig.wait_for_view(BarView::Notice(Notice::NothingToInsert));
    assert_eq!(rig.desktop.inserted.lock().unwrap().len(), 1, "only the dictation itself");
}

#[test]
fn dictionary_terms_reach_the_provider_and_the_output() {
    let setup = Setup::new(FakeStt::text("peymi orqali"));
    *setup.store.dictionary.lock().unwrap() =
        vec![DictionaryEntry { term: "Payme".into(), sounds_like: vec!["peymi".into()], kind: TermKind::User }];
    let stt = setup.stt.clone();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Payme orqali "]);
    let requests = stt.requests.lock().unwrap();
    assert_eq!(requests[0].vocabulary, ["Payme"]);
    assert_eq!(requests[0].heard_as, [("Payme".to_string(), vec!["peymi".to_string()])], "the model hears how it was misheard");
    assert_eq!(requests[0].language_hints, ["uz-UZ", "en-US"]);
}

#[test]
fn the_model_hears_the_kind_of_app_and_the_style_never_the_program() {
    for paid in [true, false] {
        let setup = Setup::new(FakeStt::text("salom"));
        setup.limits.set_paid(paid);
        setup.store.settings.lock().unwrap().style_personal = TextStyle::Casual;
        "telegram.exe".clone_into(&mut setup.desktop.program.lock().unwrap());
        let stt = setup.stt.clone();
        let rig = setup.start();
        press_and_release(&rig);
        rig.wait_for_state("done");
        let requests = stt.requests.lock().unwrap();
        assert_eq!(requests[0].app, Some("chat"));
        assert_eq!(requests[0].style, Some("casual"), "the three styles are on every plan");
    }
}

#[test]
fn a_second_press_during_processing_gets_a_soft_message() {
    let mut stt = FakeStt::text("birinchi");
    stt.reply_after = Duration::from_millis(400);
    let rig = Setup::new(stt).start();
    press_and_release(&rig);
    // Past the tail, so the text is being worked on, and well before the answer comes.
    std::thread::sleep(Duration::from_millis(TAIL_MS + 120));
    rig.press();
    rig.wait_for_view(BarView::Notice(Notice::Busy));
    rig.release();
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["birinçi "]);
    assert!(rig.desktop.gesture_resets.load(Ordering::SeqCst) >= 1);
}

// ---- What happens to the text ------------------------------------------------------------

/// Cleanup as it is by default, with a model standing by if `rewriter` is given.
/// Editing by a model is for paid plans, so a setup with a model standing by is on one.
fn with_cleanup(said: &str, rewriter: Option<FakeRewriter>) -> Setup {
    let mut setup = Setup::new(FakeStt::text(said));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Light;
    setup.limits.set_paid(rewriter.is_some());
    setup.rewriter = rewriter.map(Arc::new);
    setup
}

#[test]
fn cleanup_by_rule_is_on_by_default_and_counts_its_fixes() {
    let rig = with_cleanup("ee salom salom.", None).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom. "]);
    let saved = rig.store.saved.lock().unwrap();
    let record = saved.last().unwrap();
    assert_eq!(record.raw.as_deref(), Some("ee salom salom."), "what was heard is kept, for undoing");
    assert_eq!(record.fixes, 2);
}

#[test]
fn medium_cleanup_lets_a_model_edit_what_the_rules_already_cleaned() {
    let setup = with_cleanup("ee peymi orqali", Some(FakeRewriter::answering("Пейми орқали тўладим.")));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Medium;
    *setup.store.dictionary.lock().unwrap() =
        vec![DictionaryEntry { term: "Payme".into(), sounds_like: vec!["peymi".into()], kind: TermKind::User }];
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(rewriter.asked(), [(RewriteTask::Style("smooth"), "Payme orqali".to_string())]);
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Payme orqali töladim. "], "the answer goes through the same rules");
}

#[test]
fn without_medium_cleanup_nothing_leaves_this_machine() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("boshqa")));
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rewriter.asked().is_empty());
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom "]);
}

#[test]
fn when_the_model_fails_the_text_from_the_rules_goes_in() {
    let setup = with_cleanup("ee salom", Some(FakeRewriter::failing()));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Medium;
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom "]);
}

#[test]
fn a_model_that_never_answers_does_not_hold_the_text_back() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("kech javob")));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Medium;
    *setup.rewriter.as_ref().unwrap().delay.lock().unwrap() = Duration::from_secs(30);
    let rig = setup.start();
    press_and_release(&rig);
    let started = Instant::now();
    while rig.last_state().as_deref() != Some("done") {
        assert!(started.elapsed() < Duration::from_secs(8), "the deadline did not end the wait");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom "]);
}

#[test]
fn cancelling_while_the_model_thinks_inserts_nothing() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("javob")));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Medium;
    *setup.rewriter.as_ref().unwrap().delay.lock().unwrap() = Duration::from_millis(150);
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    wait_until(|| !rewriter.asked().is_empty(), "the model to be asked");
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
    rig.wait_for_view(BarView::Cancelled);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
}

#[test]
fn a_snippet_is_never_sent_to_a_model() {
    let setup = with_cleanup("manzilim", Some(FakeRewriter::answering("boshqa")));
    setup.store.settings.lock().unwrap().cleanup = Cleanup::Medium;
    *setup.store.snippets.lock().unwrap() = vec![Snippet { trigger: "manzilim".into(), body: "Navoiy koʻchasi 12".into() }];
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rewriter.asked().is_empty());
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Navoiy koʻchasi 12 "]);
    let saved = rig.store.saved.lock().unwrap();
    let record = saved.last().unwrap();
    assert_eq!(record.word_count, 1, "what was said counts, not what the snippet holds");
    assert_eq!(record.fixes, 0, "a snippet's body is no fix");
}

#[test]
fn the_dictionary_fixes_are_counted_apart() {
    let setup = with_cleanup("ee peymi orqali", None);
    *setup.store.dictionary.lock().unwrap() =
        vec![DictionaryEntry { term: "Payme".into(), sounds_like: vec!["peymi".into()], kind: TermKind::User }];
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    let saved = rig.store.saved.lock().unwrap();
    let record = saved.last().unwrap();
    assert_eq!((record.fixes, record.dictionary_fixes), (2, 1), "the filler is cleanup's, the name the dictionary's");
}

#[test]
fn the_style_follows_the_program_being_written_in_on_every_plan() {
    for paid in [true, false] {
        let setup = with_cleanup("Salom, bugun keldim.", None);
        setup.limits.set_paid(paid);
        setup.store.settings.lock().unwrap().style_personal = TextStyle::VeryCasual;
        "telegram.exe".clone_into(&mut setup.desktop.program.lock().unwrap());
        let rig = setup.start();
        press_and_release(&rig);
        rig.wait_for_state("done");
        assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["salom, bugun keldim "], "paid: {paid}");
    }
}

#[test]
fn a_style_left_from_official_uzbek_asks_no_model_and_changes_no_word() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("Assalomu alaykum, hurmatli rahbar.")));
    setup.limits.set_paid(true);
    setup.store.settings.lock().unwrap().style_email = TextStyle::Official;
    "outlook.exe".clone_into(&mut setup.desktop.program.lock().unwrap());
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rewriter.asked().is_empty(), "a style never sends the text to a model");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom "]);
}

#[test]
fn the_own_style_has_the_model_rewrite_the_text_on_plus_with_the_cloud_model_only() {
    let own_with = |paid: bool, cloud: bool, written: &str| {
        let setup = with_cleanup("salom bugun keldim", Some(FakeRewriter::answering("Salom! Bugun keldim.")));
        setup.limits.set_paid(paid);
        setup.limits.set_cloud_speech(paid);
        setup.limits.set_device_model(true);
        setup.store.settings.lock().unwrap().speech_engine = if cloud { SpeechEngine::Cloud } else { SpeechEngine::Device };
        {
            let mut settings = setup.store.settings.lock().unwrap();
            settings.style_other = TextStyle::Own;
            written.clone_into(&mut settings.style_own);
        }
        let rewriter = setup.rewriter.clone().unwrap();
        let rig = setup.start();
        press_and_release(&rig);
        rig.wait_for_state("done");
        (rewriter.asked(), rig.desktop.inserted.lock().unwrap().clone())
    };
    let own = |paid: bool, written: &str| own_with(paid, true, written);

    let (asked, inserted) = own(true, "Do'stona, undov belgilari bilan");
    assert_eq!(asked.len(), 1);
    let RewriteTask::Instruction(instruction) = &asked[0].0 else { panic!("the own style is an instruction") };
    assert!(instruction.ends_with("Do'stona, undov belgilari bilan"));
    assert_eq!(inserted, ["Salom! Bugun keldim. "]);

    let (asked, _) = own(false, "Do'stona");
    assert!(!asked.iter().any(|(task, _)| matches!(task, RewriteTask::Instruction(_))), "Free keeps the text as it was said");

    let (asked, _) = own(true, "   ");
    assert!(!asked.iter().any(|(task, _)| matches!(task, RewriteTask::Instruction(_))), "nothing written is no style yet");

    let (asked, inserted) = own_with(true, false, "Do'stona");
    assert!(!asked.iter().any(|(task, _)| matches!(task, RewriteTask::Instruction(_))), "the model on the computer keeps the three styles");
    assert_eq!(inserted, ["Salom bugun keldim "], "and the own style counts as Formal there");
}

#[test]
fn a_build_with_no_model_on_the_device_keeps_the_own_style_on_plus() {
    let setup = with_cleanup("salom bugun keldim", Some(FakeRewriter::answering("Salom! Bugun keldim.")));
    setup.limits.set_paid(true);
    {
        let mut settings = setup.store.settings.lock().unwrap();
        settings.style_other = TextStyle::Own;
        "Do'stona".clone_into(&mut settings.style_own);
    }
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(matches!(rewriter.asked()[0].0, RewriteTask::Instruction(_)), "the cloud hears, so the own style applies");
}

#[test]
fn on_free_nothing_goes_to_a_model_after_a_dictation() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("Javob.")));
    setup.limits.set_paid(false);
    let mine = Transform { key: "custom-1".into(), name: "Qisqa".into(), digit: None, prompt: "Qisqartir".into(), custom: true };
    *setup.store.transforms.lock().unwrap() = vec![mine];
    {
        let mut settings = setup.store.settings.lock().unwrap();
        "custom-1".clone_into(&mut settings.transform_auto);
        settings.cleanup = Cleanup::Medium;
    }
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rewriter.asked().is_empty());
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom "]);
}

#[test]
fn a_chosen_transform_runs_on_every_dictation_while_transforms_are_on() {
    let setup = with_cleanup("salom", Some(FakeRewriter::answering("Javob.")));
    let mine = Transform { key: "custom-1".into(), name: "Qisqa".into(), digit: None, prompt: "Qisqartir".into(), custom: true };
    *setup.store.transforms.lock().unwrap() = vec![mine];
    "custom-1".clone_into(&mut setup.store.settings.lock().unwrap().transform_auto);
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(rewriter.asked()[0].0, RewriteTask::Instruction("Qisqartir".into()));
}

// ---- Transforms on selected text ---------------------------------------------------------

fn transforming(selected: Option<&str>, rewriter: Option<FakeRewriter>) -> Setup {
    let setup = with_cleanup("salom", rewriter);
    *setup.store.transforms.lock().unwrap() = builtin_transforms();
    *setup.desktop.selected.lock().unwrap() = selected.map(String::from);
    setup
}

#[test]
fn a_transform_replaces_the_selection_with_what_the_model_wrote() {
    let setup = transforming(Some("salom dunyo"), Some(FakeRewriter::answering("Salom, dunyo!")));
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::Transformed));
    assert_eq!(rewriter.asked(), [(RewriteTask::Style("smooth"), "salom dunyo".to_string())]);
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Salom, dunyo!"], "no trailing space: it replaces a selection");
    assert!(rig.views().contains(&BarView::Processing), "the bar shows something is happening");
}

#[test]
fn changing_the_alphabet_needs_no_model() {
    let setup = transforming(Some("Oʻzbekiston"), Some(FakeRewriter::answering("kerak emas")));
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    rig.send(EngineEvent::Transform(3));
    rig.wait_for_view(BarView::Notice(Notice::Transformed));
    assert!(rewriter.asked().is_empty());
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["Ўзбекистон"]);
}

#[test]
fn on_free_a_transform_by_a_model_says_it_is_for_paid_plans_and_the_alphabet_still_changes() {
    let setup = transforming(Some("salom"), Some(FakeRewriter::answering("Salom!")));
    setup.limits.set_paid(false);
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::PaidTransform));
    assert!(rewriter.asked().is_empty());
    assert!(rig.desktop.inserted.lock().unwrap().is_empty(), "the selection stays as it was");
    rig.send(EngineEvent::Transform(3));
    rig.wait_for_view(BarView::Notice(Notice::Transformed));
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["салом"]);
}

#[test]
fn with_nothing_selected_the_bar_says_so() {
    let rig = transforming(None, Some(FakeRewriter::answering("x"))).start();
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::NothingSelected));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
}

#[test]
fn when_the_model_fails_the_selection_stays_and_the_bar_says_so() {
    let rig = transforming(Some("salom"), Some(FakeRewriter::failing())).start();
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::TransformFailed));
    assert!(rig.desktop.inserted.lock().unwrap().is_empty());
}

#[test]
fn a_transform_that_may_not_be_inserted_waits_on_the_clipboard() {
    let setup = transforming(Some("salom"), Some(FakeRewriter::answering("Salom!")));
    *setup.desktop.refuse_with.lock().unwrap() = Some(ErrorCode::TargetPassword);
    let rig = setup.start();
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::Copied));
    assert_eq!(*rig.desktop.copied.lock().unwrap(), ["Salom!"]);
}

#[test]
fn transforms_switched_off_or_on_an_unused_digit_do_nothing() {
    let setup = transforming(Some("salom"), Some(FakeRewriter::answering("x")));
    setup.store.settings.lock().unwrap().transforms_enabled = false;
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    rig.send(EngineEvent::Transform(1));
    std::thread::sleep(Duration::from_millis(50));
    assert!(rewriter.asked().is_empty());

    let setup = transforming(Some("salom"), Some(FakeRewriter::answering("x")));
    let rewriter = setup.rewriter.clone().unwrap();
    let rig = setup.start();
    rig.send(EngineEvent::Transform(7));
    std::thread::sleep(Duration::from_millis(50));
    assert!(rewriter.asked().is_empty());
}

#[test]
fn a_transform_during_a_dictation_is_told_to_wait() {
    let rig = transforming(Some("salom"), Some(FakeRewriter::answering("x"))).start();
    rig.press();
    wait_until(|| rig.mic_open.load(Ordering::SeqCst), "mic open");
    rig.send(EngineEvent::Transform(1));
    rig.wait_for_view(BarView::Notice(Notice::Busy));
}

#[test]
fn an_announcement_is_said_at_once_when_the_bar_is_free() {
    let rig = Setup::new(FakeStt::text("salom")).start();
    rig.send(EngineEvent::Announce(Notice::UpdateReady));
    rig.wait_for_view(BarView::Notice(Notice::UpdateReady));
}

#[test]
fn an_announcement_waits_for_the_dictation_and_for_the_notice_after_it() {
    let mut setup = Setup::new(FakeStt::text("xato"));
    setup.audio = FakeAudio::speech(1);
    let rig = setup.start();
    press_and_speak(&rig);
    rig.send(EngineEvent::Announce(Notice::Answered));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!rig.views().contains(&BarView::Notice(Notice::Answered)));
    rig.release();
    rig.wait_for_view(BarView::Notice(Notice::TooShort));
    assert!(!rig.views().contains(&BarView::Notice(Notice::Answered)));
    rig.wait_for_view(BarView::Notice(Notice::Answered));
}

#[test]
fn the_audio_is_kept_with_the_dictation_unless_turned_off() {
    let rig = Setup::new(FakeStt::text("ovoz bilan")).start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    let audio = rig.store.saved.lock().unwrap().iter().rev().find_map(|record| record.audio.clone()).expect("the audio was kept");
    let samples = yozma_core::adpcm::decode(&audio.0).unwrap();
    assert_eq!(samples.len(), 10 * CHUNK_SAMPLES, "all of it, though the session let go of what it sent");
    drop(rig);

    let setup = Setup::new(FakeStt::text("ovozsiz"));
    setup.store.settings.lock().unwrap().save_audio = false;
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rig.store.saved.lock().unwrap().iter().all(|record| record.audio.is_none()));
}

#[test]
fn free_writes_in_the_style_chosen_too() {
    let setup = Setup::new(FakeStt::text("Salom, qalaysiz."));
    setup.store.settings.lock().unwrap().style_other = TextStyle::VeryCasual;
    setup.store.settings.lock().unwrap().style_personal = TextStyle::VeryCasual;
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["salom, qalaysiz "], "lowercase, no dot");
}

/// Says what it has heard after each piece of audio, then the whole sentence at the end.
struct SpeaksAsItHears;

struct SpeakingSession {
    events: SttEvents,
    heard: Vec<&'static str>,
}

impl SttSession for SpeakingSession {
    fn push(&mut self, _samples: &[i16]) {
        let words = ["chiroyli", "kun"];
        if self.heard.len() < words.len() {
            self.heard.push(words[self.heard.len()]);
            (self.events)(SttEvent::Live(self.heard.join(" ")));
        }
    }

    fn finish(&mut self) {
        (self.events)(SttEvent::Final("chiroyli kun".into()));
    }
}

impl SttProvider for SpeaksAsItHears {
    fn name(&self) -> &str {
        "live"
    }

    fn model(&self) -> &str {
        "live"
    }

    fn open(&self, _request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        events(SttEvent::Ready);
        Box::new(SpeakingSession { events, heard: Vec::new() })
    }
}

#[test]
fn a_paid_plan_sees_the_words_while_speaking_and_only_the_final_text_lands() {
    let mut setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    setup.other_stt = Some(Arc::new(SpeaksAsItHears));
    setup.limits.set_live_text(true);
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert_eq!(*rig.bar.live.lock().unwrap(), ["çiroyli", "çiroyli kun"]);
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["çiroyli kun "]);
}

#[test]
fn without_the_plan_the_words_wait_for_the_end() {
    let mut setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    setup.other_stt = Some(Arc::new(SpeaksAsItHears));
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rig.bar.live.lock().unwrap().is_empty());
    assert_eq!(*rig.desktop.inserted.lock().unwrap(), ["çiroyli kun "]);
}

#[test]
fn whoever_turned_live_text_off_sees_none_even_on_a_paid_plan() {
    let mut setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    setup.other_stt = Some(Arc::new(SpeaksAsItHears));
    setup.limits.set_live_text(true);
    setup.store.settings.lock().unwrap().live_text = false;
    let rig = setup.start();
    press_and_release(&rig);
    rig.wait_for_state("done");
    assert!(rig.bar.live.lock().unwrap().is_empty());
}

/// Hears what the test says, when it says so, and ends with the last of it.
#[derive(Clone, Default)]
struct Heard {
    events: Arc<std::sync::Mutex<Option<SttEvents>>>,
    last: Arc<std::sync::Mutex<String>>,
}

impl Heard {
    fn say(&self, text: &str) {
        *self.last.lock().unwrap() = text.to_string();
        let events = self.events.lock().unwrap().clone().expect("a dictation is open");
        events(SttEvent::Live(text.to_string()));
    }
}

struct HeardSession(Heard);

impl SttSession for HeardSession {
    fn push(&mut self, _samples: &[i16]) {}

    fn finish(&mut self) {
        let events = self.0.events.lock().unwrap().clone().unwrap();
        events(SttEvent::Final(self.0.last.lock().unwrap().clone()));
    }
}

impl SttProvider for Heard {
    fn name(&self) -> &str {
        "heard"
    }

    fn model(&self) -> &str {
        "heard"
    }

    fn open(&self, _request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        events(SttEvent::Ready);
        *self.events.lock().unwrap() = Some(events);
        Box::new(HeardSession(self.clone()))
    }
}

/// A dictation into a field that takes words while they are said, long enough under way to write.
fn writing_in_place() -> (Rig, Heard) {
    let heard = Heard::default();
    let mut setup = Setup::new(FakeStt::text("ishlatilmaydi"));
    setup.audio = FakeAudio::speech(30);
    setup.other_stt = Some(Arc::new(heard.clone()));
    setup.limits.set_live_text(true);
    setup.desktop.writes_live.store(true, Ordering::SeqCst);
    let rig = setup.start();
    rig.press();
    wait_until(|| heard.events.lock().unwrap().is_some(), "the dictation");
    wait_until(|| rig.audio_delivered.load(Ordering::SeqCst) >= rig.audio_chunks, "the audio");
    (rig, heard)
}

fn field_becomes(rig: &Rig, wanted: &str) {
    wait_until(|| *rig.desktop.field.lock().unwrap() == wanted, &format!("{wanted:?}, saw {:?}", rig.desktop.field_was.lock().unwrap()));
}

#[test]
fn words_are_written_where_the_cursor_is_while_they_are_said() {
    let (rig, heard) = writing_in_place();
    heard.say("bugun");
    heard.say("bugun havo");
    heard.say("bugun havo yaxshi");
    field_becomes(&rig, "bugun havo yaxşi");
    rig.release();
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.field.lock().unwrap(), "bugun havo yaxşi ", "only the space that ends every dictation is added");
    assert!(rig.desktop.inserted.lock().unwrap().is_empty(), "nothing is pasted over it");
    assert!(rig.bar.live.lock().unwrap().is_empty(), "and the bar does not repeat it");
}

#[test]
fn the_final_text_puts_right_only_what_was_heard_differently() {
    let (rig, heard) = writing_in_place();
    heard.say("bugun havo yomon");
    field_becomes(&rig, "bugun havo yomon");
    *heard.last.lock().unwrap() = "bugun havo yaxshi".into();
    rig.release();
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.field_was.lock().unwrap(), ["bugun havo yomon", "bugun havo yaxşi "]);
}

#[test]
fn cancelling_takes_back_what_was_written() {
    let (rig, heard) = writing_in_place();
    rig.desktop.field.lock().unwrap().push_str("Eski matn. ");
    heard.say("adashdim");
    field_becomes(&rig, "Eski matn. adaşdim");
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
    rig.wait_for_state("cancelled");
    field_becomes(&rig, "Eski matn. ");
}

#[test]
fn undo_takes_back_the_whole_dictation() {
    let (rig, heard) = writing_in_place();
    heard.say("bir ikki");
    field_becomes(&rig, "bir ikki");
    rig.release();
    rig.wait_for_state("done");
    rig.send(EngineEvent::Bar(BarAction::UndoInsert));
    field_becomes(&rig, "");
    assert_eq!(rig.desktop.undo_count.load(Ordering::SeqCst), 0, "the app's own undo would take back only the end of it");
}

#[test]
fn a_key_the_person_presses_ends_the_writing_and_nothing_of_theirs_is_touched() {
    let (rig, heard) = writing_in_place();
    heard.say("salom dunyo");
    field_becomes(&rig, "salom dunyo");
    rig.desktop.field.lock().unwrap().push('!');
    rig.desktop.touches.lock().unwrap().keys += 1;
    heard.say("salom Dilnoza qalaysan");
    wait_until(|| !rig.bar.live.lock().unwrap().is_empty(), "the bar takes over");
    rig.release();
    rig.wait_for_view(BarView::TextReady { code: ErrorCode::TargetFocusChanged });
    assert_eq!(*rig.desktop.field.lock().unwrap(), "salom dunyo!");
}

#[test]
fn a_click_on_the_bars_own_button_is_not_a_click_in_the_app() {
    let (rig, heard) = writing_in_place();
    heard.say("tayyor");
    field_becomes(&rig, "tayyor");
    rig.desktop.touches.lock().unwrap().clicks += 1;
    rig.send(EngineEvent::Bar(BarAction::FinishDictation));
    rig.wait_for_state("done");
    assert_eq!(*rig.desktop.field.lock().unwrap(), "tayyor ");
}

#[test]
fn after_a_click_somewhere_else_undo_takes_nothing_back() {
    let (rig, heard) = writing_in_place();
    heard.say("bir ikki");
    field_becomes(&rig, "bir ikki");
    rig.release();
    rig.wait_for_state("done");
    // Somewhere in the text, and then on the bar's own button.
    rig.desktop.touches.lock().unwrap().clicks += 2;
    rig.send(EngineEvent::Bar(BarAction::UndoInsert));
    rig.wait_for_view(BarView::Notice(Notice::UndoRefused));
    assert_eq!(*rig.desktop.field.lock().unwrap(), "bir ikki ", "the characters before the cursor may be others by now");
}

#[test]
fn clicks_are_no_longer_watched_once_the_dictation_is_history() {
    let (rig, heard) = writing_in_place();
    heard.say("bir ikki");
    field_becomes(&rig, "bir ikki");
    assert!(rig.desktop.watching.load(Ordering::SeqCst));
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
    rig.wait_for_state("cancelled");
    wait_until(|| !rig.desktop.watching.load(Ordering::SeqCst), "the watch to end");
}

/// Something said to an assistant on the other key. The provider for typing hears something else.
fn telling(said: &str, open: &[Assistant]) -> Rig {
    let mut setup = Setup::new(FakeStt::text("bulutdan"));
    setup.on_device = Some(Arc::new(FakeStt::text(said)));
    setup.store.settings.lock().unwrap().save_audio = true;
    *setup.desktop.assistants.lock().unwrap() = open.to_vec();
    setup.start()
}

fn tell(rig: &Rig) {
    rig.send(EngineEvent::Hotkey(Hotkey::Start(Trigger::Assistant)));
    wait_until(|| rig.mic_open.load(Ordering::SeqCst), "mic open");
    wait_until(|| rig.audio_delivered.load(Ordering::SeqCst) >= rig.audio_chunks, "all the audio");
    rig.release();
}

#[test]
fn what_is_said_to_an_assistant_goes_to_the_one_used_last_and_nowhere_else() {
    let rig = telling("Testlarni yurit,\nyiqilganini tuzat.", &[Assistant::Claude, Assistant::Codex]);
    tell(&rig);
    let shown = ShortText::new("Testlarni yurit, yiqilganini tuzat.");
    rig.wait_for_view(BarView::Telling { to: Assistant::Claude, text: shown, asks: false });
    assert!(rig.desktop.told.lock().unwrap().is_empty(), "shown before it goes");
    assert!(rig.desktop.cancel_armed.load(Ordering::SeqCst));
    assert!(rig.bar.live.lock().unwrap().iter().any(|text| text == "Claude Code tinglayapti"));

    rig.wait_for_view(BarView::Notice(Notice::Told(Assistant::Claude)));
    assert_eq!(*rig.desktop.told.lock().unwrap(), [(Assistant::Claude, "Testlarni yurit, yiqilganini tuzat.".to_string())]);
    assert!(rig.desktop.inserted.lock().unwrap().is_empty(), "nothing where the cursor is");
    assert!(rig.store.saved.lock().unwrap().is_empty(), "not in the history, so not among the counted words");
}

#[test]
fn an_assistant_named_at_the_start_gets_it_without_the_name() {
    let rig = telling("Kodeksga ayt, testlarni yurit", &[Assistant::Claude, Assistant::Codex]);
    tell(&rig);
    rig.wait_for_view(BarView::Notice(Notice::Told(Assistant::Codex)));
    assert_eq!(*rig.desktop.told.lock().unwrap(), [(Assistant::Codex, "testlarni yurit".to_string())]);
}

#[test]
fn one_named_but_not_open_gets_nothing_and_neither_does_the_other() {
    let rig = telling("Kodeksga ayt, testlarni yurit", &[Assistant::Claude]);
    tell(&rig);
    rig.wait_for_view(BarView::TextReady { code: ErrorCode::AssistantGone });
    rig.send(EngineEvent::Bar(BarAction::Copy));
    wait_until(|| !rig.desktop.copied.lock().unwrap().is_empty(), "the words to be copied");
    assert_eq!(*rig.desktop.copied.lock().unwrap(), ["testlarni yurit"]);
    assert!(rig.desktop.told.lock().unwrap().is_empty());
}

#[test]
fn esc_while_it_is_shown_sends_nothing() {
    let rig = telling("Hammasini oʻchir", &[Assistant::Claude]);
    tell(&rig);
    wait_until(|| rig.views().iter().any(|view| matches!(view, BarView::Telling { .. })), "the words on the bar");
    rig.send(EngineEvent::Hotkey(Hotkey::Cancel));
    rig.wait_for_view(BarView::Cancelled);
    std::thread::sleep(Duration::from_millis(yozma_core::session::CONFIRM_MS + 200));
    assert!(rig.desktop.told.lock().unwrap().is_empty());
}

#[test]
fn with_no_assistant_open_nothing_is_heard() {
    let rig = telling("Testlarni yurit", &[]);
    rig.send(EngineEvent::Hotkey(Hotkey::Start(Trigger::Assistant)));
    rig.wait_for_view(BarView::Notice(Notice::NoAssistant));
    wait_until(|| !rig.mic_open.load(Ordering::SeqCst), "the microphone to close");
}

#[test]
fn without_speech_on_this_device_the_other_key_does_nothing() {
    let setup = Setup::new(FakeStt::text("bulutdan"));
    *setup.desktop.assistants.lock().unwrap() = vec![Assistant::Claude];
    let rig = setup.start();
    rig.send(EngineEvent::Hotkey(Hotkey::Start(Trigger::Assistant)));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!rig.mic_open.load(Ordering::SeqCst));
    assert!(rig.views().is_empty());
}
