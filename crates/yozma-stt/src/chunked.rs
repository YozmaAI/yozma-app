//! Long dictations, and which way a dictation starts.
//!
//! How long someone will speak is not known when the key goes down. So a dictation starts on the
//! quick route for its plan, and if it passes ten seconds it moves here: the audio is cut at a
//! silence into stretches that go one after another to a file route. Text lands only when the key
//! is released, so nothing is lost by not transcribing word by word, and the file route costs far
//! less, has no 5-minute end, and passes through the backend, which counts its seconds.
//!
//! A stretch is wiped as soon as its text is back, which is what keeps an hour of speech from
//! sitting in memory. If the network or the limit stops it, nothing more is sent: what is done and
//! what is left go back to the engine, and "try again" sends only the rest.

use crate::file::FileRoute;
use crate::protocol::wav_bytes;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use yozma_core::ErrorCode;
use yozma_core::audio::wipe_samples;
use yozma_core::ports::{PlanLimits, SttEvent, SttEvents, SttFailure, SttProvider, SttRequest, SttSession};

const SAMPLES_PER_MS: usize = 16;
const SHORT_MS: usize = 10_000;
/// Clarion bills at least 15 s a request, so nothing here is shorter unless the speaker stopped.
/// Sent this early, it also wakes a sleeping GPU well before the speaker is done.
const FIRST_STRETCH_MS: usize = 15_000;
/// The speaker waits only for the last stretch, and a shorter one comes back sooner.
const STRETCH_MS: usize = 30_000;
const CUT_SEARCH_MS: usize = 5_000;
const CUT_FRAME_MS: usize = 100;
/// While the speaker talks there is time for a sleeping GPU to wake.
const PATIENCE_WHILE_SPEAKING: Duration = Duration::from_secs(30);
/// Once they stopped there is not. An awake GPU answers in about a second.
const PATIENCE_AFTER_RELEASE: Duration = Duration::from_millis(2_500);
/// The backend's own model takes a few seconds for a stretch and has its own fallback behind it.
/// Asking a second time after 2.5 s only doubled the wait and the bill.
const MODEL_PATIENCE_AFTER_RELEASE: Duration = Duration::from_secs(8);

/// With the backend's model, which bills by what it hears and not by the request, a stretch ends
/// at the first real pause after this much speech. Whatever was said before that pause is being
/// written while the speaker goes on, and after the release only the last sentence is left.
const PAUSE_CUT_AFTER_MS: usize = 5_000;
const LOUDNESS_FRAME: usize = 50 * SAMPLES_PER_MS;
/// A breath between sentences. A gap between words is shorter.
const PAUSE_FRAMES: usize = 6;
/// Quieter than an eighth of the loudest moment so far counts as nobody speaking.
const PAUSE_BELOW_PEAK: u64 = 8;
/// Stretches that may be with the model at once. Their texts still join in order.
const MOST_IN_FLIGHT: usize = 3;
/// What may wait in memory while nothing can be sent: about 19 MB.
const MOST_HELD_MS: usize = 10 * 60 * 1_000;
/// The backend takes up to 15 MB in one request.
const MOST_IN_ONE_REQUEST_MS: usize = 7 * 60 * 1_000;

/// Where a stretch of length `samples.len()` is best ended: the quietest frame in its last seconds.
fn quietest_cut(samples: &[i16]) -> usize {
    let frame = CUT_FRAME_MS * SAMPLES_PER_MS;
    let from = samples.len().saturating_sub(CUT_SEARCH_MS * SAMPLES_PER_MS);
    let mut best = samples.len();
    let mut quietest = u64::MAX;
    let mut start = from;
    while start + frame <= samples.len() {
        let loudness: u64 = samples[start..start + frame].iter().map(|sample| u64::from(sample.unsigned_abs())).sum();
        if loudness < quietest {
            quietest = loudness;
            best = start + frame / 2;
        }
        start += frame;
    }
    best
}

/// Chooses the way a dictation starts by the plan, and takes it over if it goes on.
pub struct DictationRouter {
    /// The quick route on a paid plan.
    paid: Arc<dyn SttProvider>,
    /// The quick route on Free. Goes through the backend, where its seconds are counted.
    free: Arc<dyn SttProvider>,
    limits: Arc<PlanLimits>,
    stretches: Arc<dyn FileRoute>,
    /// Tried when `stretches` has trouble that another route could get around.
    spare: Option<Arc<dyn FileRoute>>,
    runtime: Handle,
    /// Starts on `stretches` whenever the backend asks for files first.
    follows_file_first: bool,
}

impl DictationRouter {
    pub fn new(
        paid: Arc<dyn SttProvider>,
        free: Arc<dyn SttProvider>,
        limits: Arc<PlanLimits>,
        stretches: Arc<dyn FileRoute>,
        spare: Option<Arc<dyn FileRoute>>,
        runtime: Handle,
    ) -> Self {
        Self { paid, free, limits, stretches, spare, runtime, follows_file_first: false }
    }

    /// For Uzbek: Russian stays on the routes that know Russian whatever the backend says.
    pub fn following_file_first(mut self) -> Self {
        self.follows_file_first = true;
        self
    }

    fn first(&self) -> &Arc<dyn SttProvider> {
        if self.limits.clarion_first() { &self.paid } else { &self.free }
    }

    fn files_from_the_start(&self) -> bool {
        self.follows_file_first && self.limits.file_first()
    }
}

impl SttProvider for DictationRouter {
    fn name(&self) -> &str {
        if self.files_from_the_start() { "backend-file" } else { self.first().name() }
    }

    fn model(&self) -> &str {
        if self.files_from_the_start() { "stretches" } else { self.first().model() }
    }

    fn prepare(&self) {
        if !self.files_from_the_start() {
            self.first().prepare();
        }
    }

    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        // The backend's model sits behind the stretches whenever it asks for files first.
        let to_the_model = self.limits.file_first();
        if self.files_from_the_start() {
            let mut session = RoutedSession {
                phase: Phase::Moving,
                request,
                events,
                stretches: self.stretches.clone(),
                spare: self.spare.clone(),
                runtime: self.runtime.clone(),
                to_the_model,
            };
            session.start_stretches(Vec::new());
            return Box::new(session);
        }
        let listening = Arc::new(AtomicBool::new(true));
        let guard = listening.clone();
        let outer = events.clone();
        // Once the dictation moves on, whatever the abandoned route still says does not count.
        let inner = self.first().open(
            request.clone(),
            Arc::new(move |event| {
                if guard.load(Ordering::SeqCst) {
                    outer(event);
                }
            }),
        );
        Box::new(RoutedSession {
            phase: Phase::Quick { inner, head: Vec::new(), listening },
            request,
            events,
            stretches: self.stretches.clone(),
            spare: self.spare.clone(),
            runtime: self.runtime.clone(),
            to_the_model,
        })
    }
}

enum Phase {
    Quick { inner: Box<dyn SttSession>, head: Vec<i16>, listening: Arc<AtomicBool> },
    Stretches(Stretches),
    Moving,
}

struct RoutedSession {
    phase: Phase,
    request: SttRequest,
    events: SttEvents,
    stretches: Arc<dyn FileRoute>,
    spare: Option<Arc<dyn FileRoute>>,
    runtime: Handle,
    to_the_model: bool,
}

impl RoutedSession {
    fn move_on(&mut self) {
        let Phase::Quick { inner, head, listening } = std::mem::replace(&mut self.phase, Phase::Moving) else { return };
        listening.store(false, Ordering::SeqCst);
        drop(inner);
        self.start_stretches(head);
    }

    fn start_stretches(&mut self, mut head: Vec<i16>) {
        let (send, receive) = mpsc::unbounded_channel();
        let released = Arc::new(AtomicBool::new(false));
        let job = Arc::new(Job {
            stretches: self.stretches.clone(),
            spare: self.spare.clone(),
            request: self.request.clone(),
            events: self.events.clone(),
            released: released.clone(),
            patience_after_release: if self.to_the_model { MODEL_PATIENCE_AFTER_RELEASE } else { PATIENCE_AFTER_RELEASE },
        });
        // The key is down: the connection and the login get ready while the speaker talks.
        if let Some(warming) = self.stretches.warm() {
            self.runtime.spawn(warming);
        }
        self.runtime.spawn(job.run(receive));
        (self.events)(SttEvent::Ready);
        let mut stretches = Stretches::new(send, released, self.to_the_model);
        stretches.push(&head);
        wipe_samples(&mut head);
        self.phase = Phase::Stretches(stretches);
    }
}

impl SttSession for RoutedSession {
    fn push(&mut self, samples: &[i16]) {
        match &mut self.phase {
            Phase::Quick { inner, head, .. } => {
                inner.push(samples);
                head.extend_from_slice(samples);
                if head.len() >= SHORT_MS * SAMPLES_PER_MS {
                    self.move_on();
                }
            }
            Phase::Stretches(stretches) => stretches.push(samples),
            Phase::Moving => {}
        }
    }

    fn finish(&mut self) {
        match &mut self.phase {
            Phase::Quick { inner, .. } => inner.finish(),
            Phase::Stretches(stretches) => stretches.finish(),
            Phase::Moving => {}
        }
    }

    fn owns_audio(&self) -> bool {
        matches!(self.phase, Phase::Stretches(_))
    }
}

impl Drop for RoutedSession {
    fn drop(&mut self) {
        if let Phase::Quick { head, .. } = &mut self.phase {
            wipe_samples(head);
        }
    }
}

enum Message {
    Stretch(Vec<i16>),
    Released,
}

/// How loud the stretch being gathered is, kept as it grows so a pause is seen the moment it is long enough.
#[derive(Default)]
struct Loudness {
    sum: u64,
    counted: usize,
    peak: u64,
    /// The last frames, newest at the end.
    recent: std::collections::VecDeque<u64>,
}

impl Loudness {
    /// Takes the next samples in. Returns the offset into them, if any, where a pause has just
    /// lasted long enough: the middle of that pause.
    fn take(&mut self, samples: &[i16]) -> Option<usize> {
        let mut found = None;
        for (index, sample) in samples.iter().enumerate() {
            self.sum += u64::from(sample.unsigned_abs());
            self.counted += 1;
            if self.counted < LOUDNESS_FRAME {
                continue;
            }
            let frame = self.sum / LOUDNESS_FRAME as u64;
            self.sum = 0;
            self.counted = 0;
            self.peak = self.peak.max(frame);
            if self.recent.len() == PAUSE_FRAMES {
                self.recent.pop_front();
            }
            self.recent.push_back(frame);
            let quiet = self.recent.len() == PAUSE_FRAMES && self.recent.iter().all(|&frame| frame * PAUSE_BELOW_PEAK < self.peak);
            if quiet && found.is_none() {
                found = Some((index + 1).saturating_sub(PAUSE_FRAMES * LOUDNESS_FRAME / 2));
            }
        }
        found
    }
}

struct Stretches {
    waiting: Vec<i16>,
    sent_any: bool,
    send: mpsc::UnboundedSender<Message>,
    released: Arc<AtomicBool>,
    /// Cut at pauses, for the backend's model. Clarion bills by the request, so it waits longer.
    at_pauses: bool,
    loudness: Loudness,
}

impl Stretches {
    fn new(send: mpsc::UnboundedSender<Message>, released: Arc<AtomicBool>, at_pauses: bool) -> Self {
        Self { waiting: Vec::new(), sent_any: false, send, released, at_pauses, loudness: Loudness::default() }
    }

    fn push(&mut self, samples: &[i16]) {
        let before = self.waiting.len();
        self.waiting.extend_from_slice(samples);
        if self.at_pauses
            && let Some(offset) = self.loudness.take(samples)
            && before + offset >= PAUSE_CUT_AFTER_MS * SAMPLES_PER_MS
        {
            self.cut(before + offset);
            return;
        }
        let length = if self.sent_any { STRETCH_MS } else { FIRST_STRETCH_MS } * SAMPLES_PER_MS;
        if self.waiting.len() >= length {
            let cut = quietest_cut(&self.waiting);
            self.cut(cut);
        }
    }

    fn cut(&mut self, at: usize) {
        let rest = self.waiting.split_off(at);
        let stretch = std::mem::replace(&mut self.waiting, rest);
        self.sent_any = true;
        // What follows starts in the middle of a pause; its own loudness starts over.
        self.loudness = Loudness::default();
        let _ = self.send.send(Message::Stretch(stretch));
    }

    fn finish(&mut self) {
        self.released.store(true, Ordering::SeqCst);
        if !self.waiting.is_empty() {
            let _ = self.send.send(Message::Stretch(std::mem::take(&mut self.waiting)));
        }
        let _ = self.send.send(Message::Released);
    }
}

impl Drop for Stretches {
    fn drop(&mut self) {
        wipe_samples(&mut self.waiting);
    }
}

struct Job {
    stretches: Arc<dyn FileRoute>,
    spare: Option<Arc<dyn FileRoute>>,
    request: SttRequest,
    events: SttEvents,
    released: Arc<AtomicBool>,
    patience_after_release: Duration,
}

fn join(text: &mut String, more: &str) {
    let more = more.trim();
    if more.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
}

/// A stretch on its way, kept until its text is joined in order. Its audio is what a retry needs
/// if it, or one before it, fails.
struct InFlight {
    samples: Vec<i16>,
    answer: Option<tokio::task::JoinHandle<Result<String, SttFailure>>>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer.abort();
        }
        wipe_samples(&mut self.samples);
    }
}

/// The answer for the oldest stretch, or never if it has not been sent.
async fn oldest_answer(queue: &mut std::collections::VecDeque<InFlight>) -> Result<String, SttFailure> {
    match queue.front_mut().and_then(|oldest| oldest.answer.as_mut()) {
        Some(answer) => answer.await.unwrap_or_else(|_| Err(gave_up("the request was dropped"))),
        None => std::future::pending().await,
    }
}

impl Job {
    /// Several at once, joined in order, so that the text so far never has a hole in it.
    async fn run(self: Arc<Self>, mut messages: mpsc::UnboundedReceiver<Message>) {
        let mut text = String::new();
        let mut queue: std::collections::VecDeque<InFlight> = std::collections::VecDeque::new();
        let mut held: Vec<i16> = Vec::new();
        let mut stopped_by: Option<SttFailure> = None;
        let mut released = false;
        loop {
            self.send_more(&mut queue);
            if released && queue.is_empty() {
                self.settle(text, held, stopped_by);
                return;
            }
            tokio::select! {
                message = messages.recv(), if !released => match message {
                    // No `Released` means the dictation was abandoned, and nothing more is wanted.
                    None => {
                        wipe_samples(&mut held);
                        return;
                    }
                    Some(Message::Released) => released = true,
                    Some(Message::Stretch(stretch)) if stopped_by.is_none() => queue.push_back(InFlight { samples: stretch, answer: None }),
                    Some(Message::Stretch(mut stretch)) => {
                        held.extend_from_slice(&stretch);
                        wipe_samples(&mut stretch);
                        if held.len() > MOST_HELD_MS * SAMPLES_PER_MS {
                            let failure = stopped_by.take().unwrap_or_else(|| gave_up("too much audio is waiting"));
                            self.give_back(text, held, failure);
                            return;
                        }
                    }
                },
                answer = oldest_answer(&mut queue) => {
                    let mut oldest = queue.pop_front().expect("an answer came for a stretch on its way");
                    match answer {
                        Ok(more) => {
                            join(&mut text, &more);
                            (self.events)(SttEvent::Progress(text.clone()));
                        }
                        Err(failure) => {
                            log::warn!("a stretch was not transcribed: {} ({})", failure.code.as_str(), failure.detail);
                            stopped_by = Some(failure);
                            // This one and every one after it wait for a retry, in order.
                            held = std::mem::take(&mut oldest.samples);
                            for mut later in queue.drain(..) {
                                held.extend_from_slice(&later.samples);
                                wipe_samples(&mut later.samples);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Starts the stretches that are waiting, oldest first, as far as the limit allows.
    fn send_more(self: &Arc<Self>, queue: &mut std::collections::VecDeque<InFlight>) {
        let on_their_way = queue.iter().filter(|entry| entry.answer.is_some()).count();
        let room = MOST_IN_FLIGHT.saturating_sub(on_their_way);
        for entry in queue.iter_mut().filter(|entry| entry.answer.is_none()).take(room) {
            let job = self.clone();
            let wav = wav_bytes(&entry.samples);
            let audio_ms = entry.samples.len() / SAMPLES_PER_MS;
            // Asked here, in order; only the waiting happens apart.
            let first = (audio_ms <= MOST_IN_ONE_REQUEST_MS).then(|| self.stretches.transcribe(wav.clone(), self.request.clone()));
            entry.answer = Some(tokio::spawn(async move { job.transcribe(first, wav, audio_ms).await }));
        }
    }

    /// The connection may be back by the time they let go. If not, the rest waits for a retry.
    fn settle(&self, text: String, held: Vec<i16>, stopped_by: Option<SttFailure>) {
        match stopped_by {
            None if text.is_empty() => (self.events)(SttEvent::Failed(SttFailure {
                code: ErrorCode::SttEmpty,
                try_fallback: false,
                detail: "the model heard no speech".into(),
            })),
            None => (self.events)(SttEvent::Final(text)),
            Some(failure) => self.give_back(text, held, failure),
        }
    }

    fn give_back(&self, text: String, held: Vec<i16>, failure: SttFailure) {
        (self.events)(SttEvent::Kept { text, unsent: held });
        (self.events)(SttEvent::Failed(SttFailure { try_fallback: false, ..failure }));
    }

    async fn transcribe(
        &self,
        first: Option<crate::file::TranscribeFuture>,
        mut wav: Vec<u8>,
        audio_ms: usize,
    ) -> Result<String, SttFailure> {
        let Some(first) = first else {
            wav.fill(0);
            return Err(gave_up("this much audio does not fit in one request"));
        };
        let started = Instant::now();
        let released_before = self.released.load(Ordering::SeqCst);
        let result = self.patiently(first, &wav).await;
        log::info!(
            "stretch audio={audio_ms}ms size={}kB answered_in={}ms sent_after_release={released_before} ok={}",
            wav.len() / 1_000,
            started.elapsed().as_millis(),
            result.is_ok(),
        );
        wav.fill(0);
        result
    }

    /// Waits for the main route. If it is slow past the patience the moment allows, the spare
    /// route is asked too and whichever answers first stands; the first is not given up on.
    async fn patiently(&self, mut first: crate::file::TranscribeFuture, wav: &[u8]) -> Result<String, SttFailure> {
        let started = Instant::now();
        let spare = loop {
            tokio::select! {
                result = &mut first => match (result, &self.spare) {
                    (Err(failure), Some(spare)) if failure.try_fallback => {
                        log::info!("a stretch moves to the other route: {}", failure.detail);
                        return spare.transcribe(wav.to_vec(), self.request.clone()).await;
                    }
                    (result, _) => return result,
                },
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    let patience = if self.released.load(Ordering::SeqCst) { self.patience_after_release } else { PATIENCE_WHILE_SPEAKING };
                    if started.elapsed() > patience && let Some(spare) = &self.spare {
                        break spare;
                    }
                }
            }
        };
        log::info!("a stretch is slow, the other route is asked as well");
        let second = spare.transcribe(wav.to_vec(), self.request.clone());
        tokio::pin!(second);
        tokio::select! {
            result = &mut first => match result {
                Ok(text) => Ok(text),
                Err(_) => second.await,
            },
            result = &mut second => match result {
                Ok(text) => Ok(text),
                Err(_) => first.await,
            },
        }
    }
}

fn gave_up(detail: &str) -> SttFailure {
    SttFailure { code: ErrorCode::SttFailed, try_fallback: false, detail: detail.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, channel};
    use yozma_core::fake::FakeStt;

    const SECOND: usize = 16_000;

    fn request() -> SttRequest {
        SttRequest { language_hints: vec![], vocabulary: vec![], mode: yozma_core::settings::SttMode::Verbatim, ..Default::default() }
    }

    /// Answers with a number per request, or as told.
    struct Route {
        calls: Mutex<Vec<usize>>,
        answer: fn(usize) -> Result<String, SttFailure>,
        /// How long the answer to each call takes.
        delay: fn(usize) -> Duration,
    }

    impl Route {
        fn new(answer: fn(usize) -> Result<String, SttFailure>) -> Arc<Self> {
            Self::slow(answer, |_| Duration::ZERO)
        }

        fn slow(answer: fn(usize) -> Result<String, SttFailure>, delay: fn(usize) -> Duration) -> Arc<Self> {
            Arc::new(Self { calls: Mutex::new(Vec::new()), answer, delay })
        }

        /// The length in seconds of the audio in each call, in the order they were asked.
        fn seconds(&self) -> Vec<f32> {
            self.calls.lock().unwrap().iter().map(|bytes| (bytes - 44) as f32 / 32_000.0).collect()
        }
    }

    impl FileRoute for Route {
        fn transcribe(&self, wav: Vec<u8>, _request: SttRequest) -> crate::file::TranscribeFuture {
            let mut calls = self.calls.lock().unwrap();
            calls.push(wav.len());
            let result = (self.answer)(calls.len());
            let delay = (self.delay)(calls.len());
            Box::pin(async move {
                tokio::time::sleep(delay).await;
                result
            })
        }
    }

    fn numbered(call: usize) -> Result<String, SttFailure> {
        Ok(format!("qism{call}"))
    }

    fn offline(_call: usize) -> Result<String, SttFailure> {
        Err(SttFailure { code: ErrorCode::NetOffline, try_fallback: false, detail: "offline".into() })
    }

    fn their_trouble(_call: usize) -> Result<String, SttFailure> {
        Err(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: "their trouble".into() })
    }

    struct Rig {
        _runtime: tokio::runtime::Runtime,
        session: Box<dyn SttSession>,
        events: Receiver<SttEvent>,
    }

    fn start(stretches: Arc<Route>, spare: Option<Arc<Route>>) -> Rig {
        start_with(stretches, spare, false, false)
    }

    fn start_with(stretches: Arc<Route>, spare: Option<Arc<Route>>, file_first: bool, follows: bool) -> Rig {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let limits = Arc::new(PlanLimits::default());
        limits.set_file_first(file_first);
        let mut router = DictationRouter::new(
            Arc::new(FakeStt::text("tez yo'l")),
            Arc::new(FakeStt::text("tez yo'l")),
            limits,
            stretches,
            spare.map(|spare| spare as Arc<dyn FileRoute>),
            runtime.handle().clone(),
        );
        if follows {
            router = router.following_file_first();
        }
        let (send, events) = channel();
        let session = router.open(request(), Arc::new(move |event| drop(send.send(event))));
        Rig { _runtime: runtime, session, events }
    }

    fn speak(rig: &mut Rig, seconds: usize) {
        for _ in 0..seconds {
            rig.session.push(&vec![500_i16; SECOND]);
        }
    }

    /// Speech and pauses, in milliseconds, in the 20 ms pieces a microphone delivers.
    fn talk(rig: &mut Rig, parts: &[(usize, bool)]) {
        for &(ms, speaking) in parts {
            for _ in 0..ms / 20 {
                rig.session.push(&vec![if speaking { 2_000_i16 } else { 20 }; 20 * SAMPLES_PER_MS]);
            }
        }
    }

    fn file_first(stretches: Arc<Route>, spare: Option<Arc<Route>>) -> Rig {
        start_with(stretches, spare, true, true)
    }

    fn until_settled(rig: &Rig) -> Vec<SttEvent> {
        let mut seen = Vec::new();
        while let Ok(event) = rig.events.recv_timeout(Duration::from_secs(5)) {
            let end = matches!(event, SttEvent::Final(_) | SttEvent::Failed(_));
            seen.push(event);
            if end {
                break;
            }
        }
        seen
    }

    #[test]
    fn a_stretch_ends_in_the_quietest_place_near_its_end() {
        let mut samples = vec![1_000_i16; 40 * SECOND];
        let silence = 38 * SECOND;
        samples[silence..silence + SECOND / 2].fill(0);
        let cut = quietest_cut(&samples);
        assert!(cut >= silence && cut <= silence + SECOND / 2, "cut at {cut}");
        assert_eq!(quietest_cut(&[]), 0);
    }

    #[test]
    fn a_short_dictation_never_leaves_the_quick_route() {
        let route = Route::new(numbered);
        let mut rig = start(route.clone(), None);
        speak(&mut rig, 5);
        assert!(!rig.session.owns_audio());
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("tez yo'l".into())), "{events:?}");
        assert!(route.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn when_the_backend_asks_for_files_a_short_dictation_goes_as_one() {
        let route = Route::new(numbered);
        let mut rig = start_with(route.clone(), None, true, true);
        assert!(rig.session.owns_audio(), "no quick route was opened");
        speak(&mut rig, 4);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("qism1".into())), "{events:?}");
        assert_eq!(route.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_router_that_does_not_follow_the_switch_keeps_its_quick_route() {
        let route = Route::new(numbered);
        let mut rig = start_with(route.clone(), None, true, false);
        speak(&mut rig, 4);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("tez yo'l".into())), "{events:?}");
        assert!(route.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_long_one_goes_in_stretches_and_comes_back_whole_and_in_order() {
        let route = Route::new(numbered);
        let mut rig = start(route.clone(), None);
        speak(&mut rig, 70);
        assert!(rig.session.owns_audio(), "the engine can let go of the audio now");
        rig.session.finish();
        let events = until_settled(&rig);
        let Some(SttEvent::Final(text)) = events.last() else { panic!("{events:?}") };
        let calls = route.calls.lock().unwrap().len();
        assert!(calls >= 3, "70 s in {calls} requests");
        let expected: Vec<String> = (1..=calls).map(|call| format!("qism{call}")).collect();
        assert_eq!(text, &expected.join(" "));
        assert!(events.iter().any(|event| matches!(event, SttEvent::Progress(_))), "text so far is reported, in case the app dies");
        assert!(
            !events.iter().any(|event| matches!(event, SttEvent::Final(found) if found.contains("tez"))),
            "the abandoned route does not count"
        );
    }

    #[test]
    fn trouble_on_their_side_moves_a_stretch_to_the_other_route() {
        let spare = Route::new(numbered);
        let mut rig = start(Route::new(their_trouble), Some(spare.clone()));
        speak(&mut rig, 20);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(matches!(events.last(), Some(SttEvent::Final(_))), "{events:?}");
        assert!(!spare.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn with_no_network_what_is_done_and_what_is_left_go_back_for_a_retry() {
        let mut rig = start(Route::new(offline), None);
        speak(&mut rig, 50);
        rig.session.finish();
        let events = until_settled(&rig);
        let kept = events.iter().find_map(|event| match event {
            SttEvent::Kept { text, unsent } => Some((text.clone(), unsent.len())),
            _ => None,
        });
        let (text, unsent) = kept.expect("the audio must not be lost");
        assert_eq!(text, "");
        assert_eq!(unsent, 50 * SECOND, "every sample is still here");
        let Some(SttEvent::Failed(failure)) = events.last() else { panic!("{events:?}") };
        assert_eq!(failure.code, ErrorCode::NetOffline);
        assert!(!failure.try_fallback, "the retry has to be asked for");
    }

    #[test]
    fn silence_all_the_way_is_said_to_be_silence() {
        fn nothing(_call: usize) -> Result<String, SttFailure> {
            Ok("  ".into())
        }
        let mut rig = start(Route::new(nothing), None);
        speak(&mut rig, 20);
        rig.session.finish();
        let events = until_settled(&rig);
        let Some(SttEvent::Failed(failure)) = events.last() else { panic!("{events:?}") };
        assert_eq!(failure.code, ErrorCode::SttEmpty);
    }

    #[test]
    fn for_the_model_a_stretch_ends_at_a_pause_while_the_speaker_goes_on() {
        let route = Route::new(numbered);
        let mut rig = file_first(route.clone(), None);
        talk(&mut rig, &[(6_000, true), (500, false), (2_000, true)]);
        std::thread::sleep(Duration::from_millis(200));
        let sent = route.seconds();
        assert_eq!(sent.len(), 1, "the first sentence left before the release: {sent:?}");
        assert!((6.0..6.5).contains(&sent[0]), "cut inside the pause: {sent:?}");
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("qism1 qism2".into())), "{events:?}");
    }

    #[test]
    fn a_gap_between_words_or_an_early_pause_does_not_cut() {
        let route = Route::new(numbered);
        let mut rig = file_first(route.clone(), None);
        talk(&mut rig, &[(2_000, true), (600, false), (2_000, true), (150, false), (3_000, true)]);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("qism1".into())), "{events:?}");
        assert_eq!(route.seconds().len(), 1);
    }

    #[test]
    fn clarion_still_gets_long_stretches() {
        let route = Route::new(numbered);
        let mut rig = start(route.clone(), None);
        for _ in 0..4 {
            talk(&mut rig, &[(5_500, true), (500, false)]);
        }
        rig.session.finish();
        until_settled(&rig);
        let sent = route.seconds();
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent[0] >= 10.0, "no cut at the first pause: {sent:?}");
    }

    #[test]
    fn stretches_are_heard_side_by_side_and_still_join_in_order() {
        // The first answer is the slowest; the text still starts with it.
        let route = Route::slow(numbered, |call| Duration::from_millis(if call == 1 { 600 } else { 50 }));
        let mut rig = file_first(route.clone(), None);
        for _ in 0..3 {
            talk(&mut rig, &[(5_200, true), (400, false)]);
        }
        std::thread::sleep(Duration::from_millis(200));
        let asked = route.seconds().len();
        assert_eq!(asked, 3, "all three were asked before the first answered");
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(matches!(events.last(), Some(SttEvent::Final(text)) if text.starts_with("qism1 qism2 qism3")), "{events:?}");
    }

    #[test]
    fn when_a_middle_stretch_fails_it_and_everything_after_it_wait_for_a_retry() {
        fn second_fails(call: usize) -> Result<String, SttFailure> {
            if call == 2 { offline(call) } else { numbered(call) }
        }
        let route = Route::slow(second_fails, |call| Duration::from_millis(if call == 2 { 300 } else { 10 }));
        let mut rig = file_first(route.clone(), None);
        for _ in 0..3 {
            talk(&mut rig, &[(5_200, true), (400, false)]);
        }
        rig.session.finish();
        let events = until_settled(&rig);
        let sent = route.seconds();
        let kept = events.iter().find_map(|event| match event {
            SttEvent::Kept { text, unsent } => Some((text.clone(), unsent.len())),
            _ => None,
        });
        let (text, unsent) = kept.expect("the audio must not be lost");
        assert_eq!(text, "qism1", "the third answered, but after a hole it cannot count");
        let after_the_first: f32 = sent[1..].iter().sum();
        assert!((unsent as f32 / SECOND as f32 - after_the_first).abs() < 0.01, "{unsent} vs {sent:?}");
    }

    #[test]
    fn a_slow_answer_after_the_release_is_not_thrown_away() {
        fn spare_fails(_call: usize) -> Result<String, SttFailure> {
            Err(SttFailure { code: ErrorCode::SttFailed, try_fallback: false, detail: "spare".into() })
        }
        let main = Route::slow(numbered, |_| Duration::from_millis(3_200));
        let spare = Route::new(spare_fails);
        let mut rig = start(main.clone(), Some(spare.clone()));
        speak(&mut rig, 20);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(matches!(events.last(), Some(SttEvent::Final(_))), "{events:?}");
        assert!(!spare.calls.lock().unwrap().is_empty(), "the spare was asked as well");
    }

    #[test]
    fn with_no_spare_a_slow_answer_is_waited_for() {
        let main = Route::slow(numbered, |_| Duration::from_millis(3_000));
        let mut rig = file_first(main, None);
        speak(&mut rig, 3);
        rig.session.finish();
        let events = until_settled(&rig);
        assert!(events.contains(&SttEvent::Final("qism1".into())), "{events:?}");
    }
}
