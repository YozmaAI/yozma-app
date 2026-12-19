//! Plus with the cloud model chosen: the backend hears the dictation, and the device hears the
//! same audio alongside it. The backend's text wins. When the backend fails, or has not answered
//! a while after the device has, the device's text goes in instead, so a bad connection or a
//! spent quota never costs the person what they said. The device also gives the words to show
//! while speaking, which the backend's routes do not.

use std::sync::{Arc, Mutex};
use std::time::Duration;
use yozma_core::ports::{SttEvent, SttEvents, SttFailure, SttSession};

/// How long the backend may take after the device has the whole text.
pub const BACKEND_GRACE: Duration = Duration::from_secs(4);

#[derive(Default)]
struct State {
    /// Whatever was sent on: once a final text or failure has gone, nothing more does.
    done: bool,
    /// The backend failed: what it kept of a long dictation, and why.
    backend_failed: Option<(Option<SttEvent>, SttFailure)>,
    /// A `Kept` from the backend, held until it is clear whether the device covers it.
    backend_kept: Option<SttEvent>,
    device_text: Option<String>,
    device_failed: bool,
}

struct Shared {
    state: Mutex<State>,
    events: SttEvents,
    grace: Duration,
}

impl Shared {
    fn send(&self, state: &mut State, event: SttEvent) {
        if matches!(event, SttEvent::Final(_) | SttEvent::Failed(_)) {
            state.done = true;
        }
        (self.events)(event);
    }

    fn from_backend(self: &Arc<Self>, event: SttEvent) {
        let mut state = self.state.lock().unwrap();
        if state.done {
            return;
        }
        match event {
            SttEvent::Final(_) => self.send(&mut state, event),
            // The words shown while speaking come from the device only, so they never jump
            // between two models.
            SttEvent::Live(_) => {}
            SttEvent::Kept { .. } => state.backend_kept = Some(event),
            SttEvent::Failed(failure) => {
                if let Some(text) = state.device_text.clone() {
                    self.send(&mut state, SttEvent::Final(text));
                } else if state.device_failed {
                    let kept = state.backend_kept.take();
                    self.give_up(&mut state, kept, failure);
                } else {
                    let kept = state.backend_kept.take();
                    state.backend_failed = Some((kept, failure));
                }
            }
            other => self.send(&mut state, other),
        }
    }

    fn from_device(self: &Arc<Self>, event: SttEvent) {
        let mut state = self.state.lock().unwrap();
        if state.done {
            return;
        }
        match event {
            SttEvent::Live(_) => self.send(&mut state, event),
            SttEvent::Final(text) => {
                if state.backend_failed.is_some() {
                    self.send(&mut state, SttEvent::Final(text));
                    return;
                }
                state.device_text = Some(text);
                let shared = Arc::clone(self);
                let grace = self.grace;
                std::thread::Builder::new()
                    .name("yozma-tee-grace".into())
                    .spawn(move || {
                        std::thread::sleep(grace);
                        let mut state = shared.state.lock().unwrap();
                        if !state.done {
                            log::info!("tee: the backend was too slow, the device's text goes in");
                            let text = state.device_text.clone().unwrap_or_default();
                            shared.send(&mut state, SttEvent::Final(text));
                        }
                    })
                    .ok();
            }
            SttEvent::Failed(_) => {
                state.device_failed = true;
                if let Some((kept, failure)) = state.backend_failed.take() {
                    self.give_up(&mut state, kept, failure);
                }
            }
            // The backend's own Ready counts; the device's progress is not the dictation's.
            _ => {}
        }
    }

    /// Both failed: the backend's failure goes on as it was, so the engine's own fallback runs,
    /// with what the backend kept so the retry sends only the rest.
    fn give_up(&self, state: &mut State, kept: Option<SttEvent>, failure: SttFailure) {
        if let Some(kept) = kept {
            (self.events)(kept);
        }
        self.send(state, SttEvent::Failed(failure));
    }
}

/// One dictation heard by both. `open_device` is handed the events it should report to.
pub fn both(
    events: SttEvents,
    grace: Duration,
    open_backend: impl FnOnce(SttEvents) -> Box<dyn SttSession>,
    open_device: impl FnOnce(SttEvents) -> Box<dyn SttSession>,
) -> Box<dyn SttSession> {
    let shared = Arc::new(Shared { state: Mutex::default(), events, grace });
    let to_backend = Arc::clone(&shared);
    let to_device = Arc::clone(&shared);
    let backend = open_backend(Arc::new(move |event| to_backend.from_backend(event)));
    let device = open_device(Arc::new(move |event| to_device.from_device(event)));
    Box::new(Both { backend, device })
}

struct Both {
    backend: Box<dyn SttSession>,
    device: Box<dyn SttSession>,
}

impl SttSession for Both {
    fn push(&mut self, samples: &[i16]) {
        self.backend.push(samples);
        self.device.push(samples);
    }

    fn finish(&mut self) {
        self.backend.finish();
        self.device.finish();
    }

    /// The device keeps the whole dictation, but a retry by the engine goes to the backend's
    /// own fallback, which needs the engine's copy unless the backend keeps the rest itself.
    fn owns_audio(&self) -> bool {
        self.backend.owns_audio()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_core::errors::ErrorCode;
    use yozma_core::fake::{FakeReply, FakeStt};
    use yozma_core::ports::{SttProvider, SttRequest};

    fn failure() -> SttFailure {
        SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: String::new() }
    }

    fn run(backend: FakeStt, device: FakeStt, grace: Duration) -> Vec<SttEvent> {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = log.clone();
        let mut session = both(
            Arc::new(move |event| sink.lock().unwrap().push(event)),
            grace,
            |events| backend.open(SttRequest::default(), events),
            |events| device.open(SttRequest::default(), events),
        );
        session.push(&[0; 1_600]);
        session.finish();
        for _ in 0..300 {
            if log.lock().unwrap().iter().any(|event| matches!(event, SttEvent::Final(_) | SttEvent::Failed(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Long enough for anything late to show up, which it must not.
        std::thread::sleep(Duration::from_millis(150));
        log.lock().unwrap().iter().filter(|event| !matches!(event, SttEvent::Ready)).cloned().collect()
    }

    fn slow(mut stt: FakeStt, after: Duration) -> FakeStt {
        stt.reply_after = after;
        stt
    }

    #[test]
    fn the_cloud_text_wins_when_it_comes() {
        let device = slow(FakeStt::text("qurilmadan"), Duration::from_millis(30));
        let events = run(FakeStt::text("bulutdan"), device, BACKEND_GRACE);
        assert_eq!(events, [SttEvent::Final("bulutdan".into())]);
    }

    #[test]
    fn a_failed_cloud_leaves_the_device_text() {
        let backend = FakeStt::new("cloud", vec![FakeReply::Fail(failure())]);
        let device = slow(FakeStt::text("qurilmadan"), Duration::from_millis(30));
        assert_eq!(run(backend, device, BACKEND_GRACE), [SttEvent::Final("qurilmadan".into())]);
    }

    #[test]
    fn a_slow_cloud_is_waited_for_only_so_long() {
        let backend = FakeStt::new("cloud", vec![FakeReply::Silence]);
        let events = run(backend, FakeStt::text("qurilmadan"), Duration::from_millis(50));
        assert_eq!(events, [SttEvent::Final("qurilmadan".into())]);
    }

    #[test]
    fn when_both_fail_the_cloud_failure_goes_on_for_the_engine_to_retry() {
        let backend = FakeStt::new("cloud", vec![FakeReply::Fail(failure())]);
        let device = FakeStt::new("device", vec![FakeReply::Fail(failure())]);
        assert_eq!(run(backend, device, BACKEND_GRACE), [SttEvent::Failed(failure())]);
    }
}
