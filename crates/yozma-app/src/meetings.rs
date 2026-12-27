//! Kotib: records a meeting and writes down what each side says, all on this computer. The
//! microphone is "you" and what the computer plays is "them"; nobody joins the call.
//!
//! No audio is kept or sent anywhere. Each sentence goes to the store as soon as it is heard.

use crate::Device;
use crate::calendar::Calendars;
use crate::voices::Voices;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use yozma_audio::meeting::{Ear, Side, Speech};
use yozma_audio::{InStep, MicChoice, MicSource, SystemSound};
use yozma_bar::MeetingSign;
use yozma_core::ErrorCode;
use yozma_core::audio::wipe_samples;
use yozma_core::ports::{AudioCapture, AudioEvent, AudioSource, SessionStore};
use yozma_core::sentences::Said;
use yozma_store::{MeetingSide, MeetingTurn, Store};

/// One left on by mistake ends by itself.
const LONGEST: Duration = Duration::from_secs(3 * 60 * 60);
const SAMPLES_PER_MS: usize = 16;
/// Quieter than this, on average over a chunk, what the computer plays is silence (0.4%).
const AUDIBLE: f64 = 0.004 * 32_768.0;
/// As long as between two words of someone speaking.
const STILL_HEARD: Duration = Duration::from_millis(1_500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingError {
    /// This build has no speech model.
    Unavailable,
    /// One is being recorded, or its last words are still being worked out.
    Busy,
    /// Neither the microphone nor the computer's sound can be heard.
    NoSound,
    /// It could not be written down.
    Storage,
}

impl MeetingError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Busy => "busy",
            Self::NoSound => "no_sound",
            Self::Storage => "storage",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetingNews {
    Said {
        id: i64,
        turn: MeetingTurn,
    },
    /// One began or ended.
    Changed,
    /// One has all its text.
    Finished {
        id: i64,
    },
}

/// What is going on now, for the Hub.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeetingState {
    pub available: bool,
    pub recording: Option<i64>,
    /// Stopped, with its last sentences still being worked out.
    pub finishing: Option<i64>,
    /// Why the microphone is not heard, if it is not.
    pub mic_problem: Option<ErrorCode>,
    /// Only the microphone is heard: the system does not let us hear what the computer plays.
    pub only_mic: bool,
}

type Listener = Box<dyn Fn(&MeetingNews) + Send + Sync>;
/// Speech to text. With spans, in seconds, only what was said within them.
pub(crate) type Hear = Box<dyn Fn(&[f32], Option<&[(f32, f32)]>) -> Result<Vec<Said>, String> + Send>;
/// The two versions of the microphone place a word a little differently.
const WORD_MARGIN: f32 = 0.4;

struct Recording {
    id: i64,
    /// Dropping these closes the devices.
    mic: Box<dyn AudioCapture>,
    system: Option<SystemSound>,
    to_worker: Sender<Heard>,
}

struct Shared {
    device: Option<Device>,
    store: Store,
    mic_choice: MicChoice,
    calendars: Calendars,
    recording: Mutex<Option<Recording>>,
    finishing: Mutex<Option<i64>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    mic_problem: Mutex<Option<ErrorCode>>,
    /// When the computer last played something.
    others_heard: Mutex<Option<Instant>>,
    listener: Mutex<Option<Listener>>,
    /// The clock on the bar.
    sign: Option<MeetingSign>,
}

#[derive(Clone)]
pub struct Meetings(Arc<Shared>);

/// Does not keep Yozma from closing.
pub(crate) struct WeakMeetings(Weak<Shared>);

impl WeakMeetings {
    pub(crate) fn upgrade(&self) -> Option<Meetings> {
        self.0.upgrade().map(Meetings)
    }
}

/// Audio comes with the moment it arrived: by the time it is looked at, seconds may have passed.
enum Heard {
    You(Box<[i16]>, Instant),
    Them(Box<[i16]>, Instant),
    Stop,
}

impl Meetings {
    pub(crate) fn new(
        device: Option<Device>,
        store: Store,
        mic_choice: MicChoice,
        calendars: Calendars,
        sign: Option<MeetingSign>,
    ) -> Self {
        Self(Arc::new(Shared {
            device,
            store,
            mic_choice,
            calendars,
            recording: Mutex::default(),
            finishing: Mutex::default(),
            worker: Mutex::default(),
            mic_problem: Mutex::default(),
            others_heard: Mutex::default(),
            listener: Mutex::default(),
            sign,
        }))
    }

    pub fn on_news(&self, listener: impl Fn(&MeetingNews) + Send + Sync + 'static) {
        *self.0.listener.lock().unwrap() = Some(Box::new(listener));
    }

    pub(crate) fn downgrade(&self) -> WeakMeetings {
        WeakMeetings(Arc::downgrade(&self.0))
    }

    /// In the meeting being recorded, just now.
    pub(crate) fn others_are_heard(&self) -> bool {
        self.0.others_heard.lock().unwrap().is_some_and(|at| at.elapsed() < STILL_HEARD)
    }

    pub fn state(&self) -> MeetingState {
        let recording = self.0.recording.lock().unwrap();
        MeetingState {
            available: self.0.device.is_some(),
            recording: recording.as_ref().map(|recording| recording.id),
            finishing: *self.0.finishing.lock().unwrap(),
            mic_problem: *self.0.mic_problem.lock().unwrap(),
            only_mic: recording.as_ref().is_some_and(|recording| recording.system.is_none()),
        }
    }

    /// Opens both devices, which can take a second: not for the thread that draws.
    pub fn start(&self) -> Result<i64, MeetingError> {
        let device = self.0.device.clone().ok_or(MeetingError::Unavailable)?;
        let mut recording = self.0.recording.lock().unwrap();
        if recording.is_some() || self.0.finishing.lock().unwrap().is_some() {
            return Err(MeetingError::Busy);
        }
        let (to_worker, heard) = channel();

        *self.0.others_heard.lock().unwrap() = None;
        let (them, shared) = (to_worker.clone(), Arc::downgrade(&self.0));
        let system = SystemSound::start(move |chunk| {
            if audible(&chunk)
                && let Some(shared) = shared.upgrade()
            {
                *shared.others_heard.lock().unwrap() = Some(Instant::now());
            }
            let _ = them.send(Heard::Them(chunk, Instant::now()));
        })
        .inspect_err(|error| log::warn!("meeting: {error}"))
        .ok();
        let began = system.as_ref().map_or_else(Instant::now, SystemSound::began);

        *self.0.mic_problem.lock().unwrap() = None;
        // Whether the microphone opens is known a little later; until then nothing is assumed.
        let (answered, answer) = channel();
        let (you, shared) = (to_worker.clone(), Arc::downgrade(&self.0));
        let mic = MicSource::new(self.0.mic_choice.clone()).start(Arc::new(move |event| match event {
            AudioEvent::Opened => {
                let _ = answered.send(true);
            }
            AudioEvent::Chunk(chunk) => {
                let _ = you.send(Heard::You(chunk, Instant::now()));
            }
            AudioEvent::Failed(code) => {
                let _ = answered.send(false);
                if let Some(shared) = shared.upgrade() {
                    *shared.mic_problem.lock().unwrap() = Some(code);
                    shared.tell(&MeetingNews::Changed);
                }
            }
        }));
        if system.is_none() && !answer.recv_timeout(Duration::from_secs(8)).unwrap_or(false) {
            return Err(MeetingError::NoSound);
        }

        let id = match self.0.store.start_meeting() {
            Ok(Some(id)) => id,
            Ok(None) => return Err(MeetingError::Storage),
            Err(error) => {
                log::error!("meeting: {error}");
                return Err(MeetingError::Storage);
            }
        };
        self.0.name(id);
        let hear = crate::hear_with(device, self.0.store.settings().language_hints);
        let (weak, only_mic) = (Arc::downgrade(&self.0), system.is_none());
        let worker = std::thread::Builder::new().name("yozma-meeting".into()).spawn(move || {
            let keep = |turn: MeetingTurn| {
                if let Some(shared) = weak.upgrade() {
                    shared.keep(id, turn);
                }
            };
            let too_long = || {
                if let Some(shared) = weak.upgrade() {
                    log::info!("meeting: ended by itself after {} minutes", LONGEST.as_secs() / 60);
                    // Closing the devices waits for their threads: not from this one.
                    let _ = std::thread::Builder::new().name("yozma-meeting-end".into()).spawn(move || Self(shared).stop());
                }
            };
            let voices = if only_mic { None } else { Voices::start() };
            let whose = listen(&heard, began, only_mic, &hear, voices, keep, too_long);
            if let Some(shared) = weak.upgrade() {
                if let Err(error) = shared.store.set_meeting_people(id, &whose) {
                    log::error!("meeting: {error}");
                }
                shared.finished(id);
            }
        });
        match worker {
            Ok(worker) => *self.0.worker.lock().unwrap() = Some(worker),
            Err(error) => {
                log::error!("meeting: no thread: {error}");
                let _ = self.0.store.delete_meeting(id);
                return Err(MeetingError::Storage);
            }
        }
        *recording = Some(Recording { id, mic, system, to_worker });
        self.0.store.count_use("kotib.start");
        drop(recording);
        self.0.show_clock(Some(began));
        log::info!("meeting: started{}", if only_mic { ", microphone only" } else { "" });
        self.0.tell(&MeetingNews::Changed);
        Ok(id)
    }

    /// Closes the devices at once. The last sentences are still worked out after this returns.
    pub fn stop(&self) {
        let mut current = self.0.recording.lock().unwrap();
        let Some(Recording { id, mic, system, to_worker }) = current.take() else { return };
        *self.0.finishing.lock().unwrap() = Some(id);
        drop(current);
        self.0.show_clock(None);
        drop(mic);
        drop(system);
        // Whatever the devices sent goes first.
        let _ = to_worker.send(Heard::Stop);
        self.0.tell(&MeetingNews::Changed);
    }

    /// Yozma is closing: the last sentences are waited for, so they are not lost.
    pub(crate) fn close(&self) {
        self.stop();
        let worker = self.0.worker.lock().unwrap().take();
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }
}

impl Shared {
    /// As the calendar has it, if it has a meeting now. The person can still call it otherwise.
    fn name(&self, id: i64) {
        let Some(event) = self.calendars.now() else { return };
        let guests = serde_json::to_string(&event.guests).expect("names are plain data");
        let kept = self.store.set_meeting_title(id, &event.title).and_then(|()| self.store.set_meeting_guests(id, &guests));
        if let Err(error) = kept {
            log::error!("meeting: {error}");
        }
    }

    fn show_clock(&self, since: Option<Instant>) {
        if let Some(sign) = &self.sign {
            sign.set(since);
        }
    }

    fn tell(&self, news: &MeetingNews) {
        if let Some(listener) = self.listener.lock().unwrap().as_ref() {
            listener(news);
        }
    }

    /// Cleaned up as a dictation is: the person's alphabet and words. Snippets are for dictating.
    fn keep(&self, id: i64, mut turn: MeetingTurn) {
        let (settings, dictionary) = (self.store.settings(), self.store.dictionary());
        let context = yozma_core::pipeline::Context {
            settings: &settings,
            dictionary: &dictionary,
            snippets: &[],
            style: yozma_text::TextStyle::default(),
            plain: false,
        };
        turn.text = yozma_core::pipeline::process(&turn.text, context).final_text;
        if turn.text.trim().is_empty() {
            return;
        }
        if let Err(error) = self.store.add_meeting_turn(id, &turn) {
            log::error!("meeting: a sentence could not be kept: {error}");
        }
        self.tell(&MeetingNews::Said { id, turn });
    }

    fn finished(&self, id: i64) {
        if let Err(error) = self.store.end_meeting(id) {
            log::error!("meeting: {error}");
        }
        *self.finishing.lock().unwrap() = None;
        self.store.count_use("kotib.finish");
        self.tell(&MeetingNews::Finished { id });
    }
}

fn audible(chunk: &[i16]) -> bool {
    let power: f64 = chunk.iter().map(|&sample| f64::from(sample).powi(2)).sum();
    power > AUDIBLE.powi(2) * chunk.len() as f64
}

/// Until told to stop: takes the audio as it comes, and hands on each sentence when it is over.
/// Answers which of the others said what: when it began, and a number.
fn listen(
    heard: &Receiver<Heard>,
    began: Instant,
    only_mic: bool,
    hear: &Hear,
    voices: Option<Voices>,
    keep: impl Fn(MeetingTurn),
    too_long: impl Fn(),
) -> Vec<(u64, u32)> {
    let (mut ear, mut in_step) = (Ear::default(), InStep::with(began));
    let told = AtomicBool::new(false);
    let mut theirs = Vec::new();
    let mut work_out = |pieces: Vec<Speech>| {
        for mut piece in pieces {
            let side = match piece.side {
                Side::You => MeetingSide::You,
                Side::Them => MeetingSide::Them,
            };
            let start = piece.start / SAMPLES_PER_MS;
            match words_of(&piece, hear) {
                Ok(said) => {
                    // Someone may begin where another ends: each sentence of theirs is given to one of them.
                    let said = if side == MeetingSide::Them { said.into_iter().flat_map(sentences).collect() } else { said };
                    for Said { start: at, text, words } in said {
                        let start_ms = (start + (at * 1_000.0) as usize) as u64;
                        if side == MeetingSide::Them {
                            let from = piece.start as f32 / 16_000.0;
                            theirs.push((start_ms, from + at, from + words.last().map_or(at, |word| word.1)));
                        }
                        keep(MeetingTurn { side, start_ms, text, person: None });
                    }
                }
                // Never the words: only that it failed.
                Err(error) => log::error!("meeting: a sentence was not heard: {error}"),
            }
            piece.audio.fill(0.0);
            piece.sure.iter_mut().flatten().for_each(|sample| *sample = 0.0);
        }
    };
    loop {
        match heard.recv_timeout(Duration::from_millis(500)) {
            Ok(Heard::You(mut chunk, arrived)) => {
                let silence = vec![0; in_step.silence_before(chunk.len(), arrived)];
                ear.you(&silence);
                ear.you(&chunk);
                if only_mic {
                    ear.them(&vec![0; silence.len() + chunk.len()]);
                }
                wipe_samples(&mut chunk);
            }
            Ok(Heard::Them(mut chunk, arrived)) => {
                if let Some(voices) = &voices {
                    voices.hear(&chunk);
                }
                ear.them(&chunk);
                wipe_samples(&mut chunk);
                // The others are heard even when the microphone gives nothing.
                ear.you(&vec![0; in_step.silence_until(arrived)]);
            }
            Ok(Heard::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        work_out(ear.pieces());
        if began.elapsed() > LONGEST && !told.swap(true, Ordering::SeqCst) {
            too_long();
        }
    }
    work_out(ear.finish());
    let (late, removed) = ear.echo();
    log::info!("meeting: the speakers' echo came {late} ms late, {removed:.0} dB of it taken out");
    voices.map_or_else(Vec::new, |voices| voices.whose(&theirs))
}

/// Quiet for this long between two words, another may be speaking.
const PAUSE_SECONDS: f32 = 0.8;

/// Cut after each sentence and at each pause, by when the words were said. Whole, when it is not
/// clear which word is which.
fn sentences(said: Said) -> Vec<Said> {
    let words: Vec<&str> = said.text.split_whitespace().collect();
    if words.len() != said.words.len() {
        return vec![said];
    }
    let mut parts: Vec<Said> = Vec::new();
    let mut ended = true;
    for (word, &(from, to)) in words.into_iter().zip(&said.words) {
        match parts.last_mut() {
            Some(part) if !ended && part.words.last().is_some_and(|last| from - last.1 < PAUSE_SECONDS) => {
                part.text = format!("{} {word}", part.text);
                part.words.push((from, to));
            }
            _ => parts.push(Said { start: from, text: word.into(), words: vec![(from, to)] }),
        }
        ended = word.trim_end_matches(['"', '”', '»', ')']).ends_with(['.', '?', '!', '…']);
    }
    parts
}

/// While the speakers play, what is left of them in the microphone can still sound like words. So
/// the person's words are first looked for where nothing but the person is left. None there, and
/// it was the speakers; else those moments are read again from the version that spares the voice.
fn words_of(piece: &Speech, hear: &Hear) -> Result<Vec<Said>, String> {
    let Some(sure) = &piece.sure else { return hear(&piece.audio, None) };
    let surely = hear(sure, None)?;
    let spans: Vec<(f32, f32)> =
        surely.iter().flat_map(|said| &said.words).map(|&(from, to)| (from - WORD_MARGIN, to + WORD_MARGIN)).collect();
    if spans.is_empty() {
        return Ok(Vec::new());
    }
    let read = hear(&piece.audio, Some(&spans))?;
    Ok(if read.is_empty() { surely } else { read })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "local-stt")]
    use std::path::PathBuf;

    /// A second of sound every other second, so there are pauses to cut at.
    fn beeps(seconds: usize) -> Vec<i16> {
        (0..seconds * 16_000).map(|index| if index / 16_000 % 2 == 0 { ((index as f32 * 0.3).sin() * 6_000.0) as i16 } else { 0 }).collect()
    }

    fn gap() -> Said {
        Said { start: 0.0, text: "gap".into(), words: vec![(0.0, 0.5)] }
    }

    #[test]
    fn what_only_the_speakers_said_is_not_put_in_the_persons_mouth() {
        let piece = |sure: Option<Vec<f32>>| Speech { side: Side::You, start: 0, audio: vec![0.5; 16], sure };
        // Stands in for the model: the gentle version has the speakers' words in it as well.
        let hear: Hear = Box::new(|audio, within| {
            let said = |start: f32, text: &str| Said { start, text: text.into(), words: vec![(start, start + 0.5)] };
            Ok(match (audio[0], within) {
                (0.0, _) => vec![],
                (0.1, _) => vec![said(3.0, "buzuq gap")],
                (_, None) => vec![said(1.0, "ularniki"), said(3.0, "meniki")],
                (_, Some(spans)) => vec![said(1.0, "ularniki"), said(3.0, "meniki")]
                    .into_iter()
                    .filter(|said| spans.iter().any(|span| span.0 <= said.start && said.start <= span.1))
                    .collect(),
            })
        });
        let texts = |piece: Speech| words_of(&piece, &hear).unwrap().into_iter().map(|said| said.text).collect::<Vec<_>>();
        assert_eq!(texts(piece(Some(vec![0.0; 16]))), Vec::<String>::new());
        assert_eq!(texts(piece(Some(vec![0.1; 16]))), ["meniki"]);
        assert_eq!(texts(piece(None)), ["ularniki", "meniki"]);
    }

    #[test]
    fn a_recording_takes_its_name_and_guests_from_the_calendar() {
        let path = std::env::temp_dir().join(format!("yozma-named-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path, Some(yozma_store::TextKey::from_bytes([7; 32]))).unwrap();
        let now = yozma_store::now_ms();
        let event = yozma_calendar::Event {
            id: "1".into(),
            title: "Yangi versiya".into(),
            start_ms: now - 60_000,
            end_ms: now + 60_000,
            join_url: None,
            guests: vec!["Zarina".into(), "Aziz".into()],
            meeting: true,
        };
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let calendars = Calendars::with(store.clone(), runtime.handle().clone(), vec![event]);
        let meetings = Meetings::new(None, store.clone(), MicChoice::default(), calendars, None);
        let id = store.start_meeting().unwrap().unwrap();
        meetings.0.name(id);
        let meeting = store.meeting(id).unwrap().unwrap();
        assert_eq!((meeting.title.as_str(), meeting.guests.as_deref()), ("Yangi versiya", Some(r#"["Zarina","Aziz"]"#)));
        drop((meetings, store));
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
    }

    #[test]
    fn what_the_others_say_is_cut_into_sentences() {
        let said = |text: &str, words: &[(f32, f32)]| Said { start: words[0].0, text: text.into(), words: words.into() };
        let whole = said("Ha, roziman. Kim yozadi? Men", &[(0.0, 0.3), (0.4, 0.9), (1.0, 1.2), (1.3, 1.8), (3.0, 3.2)]);
        let parts = sentences(whole);
        assert_eq!(
            parts.iter().map(|part| (part.start, part.text.as_str())).collect::<Vec<_>>(),
            [(0.0, "Ha, roziman."), (1.0, "Kim yozadi?"), (3.0, "Men")]
        );
        assert_eq!(sentences(said("uzun bir gap", &[(0.0, 0.2), (0.3, 0.5), (1.9, 2.2)])).len(), 2, "a pause");
        let unclear = said("ikki soʻz bor", &[(0.0, 0.2)]);
        assert_eq!(sentences(unclear.clone()), [unclear]);
    }

    fn run(send: impl FnOnce(&Sender<Heard>, Instant), only_mic: bool) -> Vec<(MeetingSide, u64)> {
        let (sender, heard) = channel();
        // As if it had been going on for long enough for all of it to have arrived.
        let began = Instant::now().checked_sub(Duration::from_secs(20)).unwrap();
        send(&sender, began);
        sender.send(Heard::Stop).unwrap();
        let kept = Mutex::new(Vec::new());
        let hear: Hear = Box::new(|_, _| Ok(vec![gap()]));
        listen(&heard, began, only_mic, &hear, None, |turn| kept.lock().unwrap().push((turn.side, turn.start_ms)), || {});
        kept.into_inner().unwrap()
    }

    #[test]
    fn the_microphone_alone_is_enough() {
        let said = run(
            |sender, began| {
                for (index, chunk) in beeps(6).chunks(1_600).enumerate() {
                    let arrived = began + Duration::from_millis(100 * (index as u64 + 1));
                    sender.send(Heard::You(chunk.into(), arrived)).unwrap();
                }
            },
            true,
        );
        assert_eq!(said.iter().map(|(side, _)| *side).collect::<Vec<_>>(), [MeetingSide::You; 3]);
        // The second beep is at 2 s, and a piece opens a little before what it holds.
        assert!((1_600..=2_000).contains(&said[1].1), "{said:?}");
    }

    /// Working a sentence out takes seconds on a slow computer, and audio waits meanwhile. That must
    /// not look like a microphone gone quiet: the two sides would drift apart for good, and the
    /// speakers could no longer be taken out of the microphone.
    #[test]
    fn a_slow_recogniser_does_not_pull_the_two_sides_apart() {
        let (sender, heard) = channel();
        let began = Instant::now();
        let feeding = std::thread::spawn(move || {
            for (index, chunk) in beeps(8).chunks(1_600).enumerate() {
                let due = began + Duration::from_millis(100 * (index as u64 + 1));
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                sender.send(Heard::Them(vec![0; chunk.len()].into(), Instant::now())).unwrap();
                sender.send(Heard::You(chunk.into(), Instant::now())).unwrap();
            }
            sender.send(Heard::Stop).unwrap();
        });
        let kept = Mutex::new(Vec::new());
        let hear: Hear = Box::new(|_, _| {
            std::thread::sleep(Duration::from_millis(3_500));
            Ok(vec![gap()])
        });
        listen(&heard, began, false, &hear, None, |turn| kept.lock().unwrap().push(turn.start_ms), || {});
        feeding.join().unwrap();
        let starts = kept.into_inner().unwrap();
        assert_eq!(starts.len(), 4, "{starts:?}");
        // Spoken at 0, 2, 4 and 6 s; each piece begins a little before its first loud step.
        for (start, said) in starts.iter().zip([0, 2_000, 4_000, 6_000]) {
            assert!(start.abs_diff(said) < 450, "{starts:?}");
        }
    }

    #[test]
    fn the_others_are_heard_when_the_microphone_gives_nothing() {
        let said = run(
            |sender, began| {
                for (index, chunk) in beeps(6).chunks(1_600).enumerate() {
                    sender.send(Heard::Them(chunk.into(), began + Duration::from_millis(100 * (index as u64 + 1)))).unwrap();
                }
            },
            false,
        );
        assert_eq!(said.iter().map(|(side, _)| *side).collect::<Vec<_>>(), [MeetingSide::Them; 3]);
    }

    /// A recording from `meeting_record`, heard at the pace it was made, with the real model:
    /// `YOZMA_MEETING_DIR=... YOZMA_TINYASR_DIR=... cargo test --release -p yozma-app --features local-stt
    /// --lib a_recording -- --ignored --nocapture`
    #[cfg(feature = "local-stt")]
    #[test]
    #[ignore = "needs a recording and the speech model, and takes as long as the recording"]
    fn a_recording_as_if_it_were_live() {
        let dir = PathBuf::from(std::env::var_os("YOZMA_MEETING_DIR").expect("YOZMA_MEETING_DIR"));
        let read = |name: &str| yozma_audio::decode_wav(&std::fs::read(dir.join(name)).unwrap()).unwrap();
        let (you, them) = (read("siz.wav"), read("ular.wav"));
        let language = std::env::var("YOZMA_MEETING_LANGUAGE").unwrap_or("uz-UZ".into());
        let (sender, heard) = channel();
        let began = Instant::now();
        let feeding = std::thread::spawn(move || {
            for (index, (you, them)) in you.into_iter().zip(them).enumerate() {
                let due = began + Duration::from_millis(100 * (index as u64 + 1));
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                sender.send(Heard::Them(them, Instant::now())).unwrap();
                sender.send(Heard::You(you, Instant::now())).unwrap();
            }
            sender.send(Heard::Stop).unwrap();
        });
        let hear = crate::hear_with(crate::device_speech().expect("the model"), vec![language]);
        let keep = |turn: MeetingTurn| {
            let late = began.elapsed().as_secs_f64() - turn.start_ms as f64 / 1_000.0;
            println!("[{:6.1}] {:4} (+{late:.1} s) {}", turn.start_ms as f64 / 1_000.0, turn.side.as_str(), turn.text);
        };
        let voices = Voices::start();
        println!("voices are told apart: {}", voices.is_some());
        let whose = listen(&heard, began, false, &hear, voices, keep, || {});
        feeding.join().unwrap();
        whose.iter().for_each(|(start_ms, person)| println!("[{:6.1}] person {person}", *start_ms as f64 / 1_000.0));
    }
}
