//! What first-run setup needs from the machine: hearing the microphone, with nothing dictated and
//! nothing kept. It stops when the Hub closes. Seeing the key is the hook's own job.

use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use yozma_audio::{MicChoice, MicSource};
use yozma_core::audio::{level_of, wipe_samples};
use yozma_core::ports::{AudioCapture, AudioEvent, AudioSource, BarSink, BarView};
use yozma_core::settings::BarPosition;
use yozma_core::{ErrorCode, Locale};

#[derive(Default)]
struct Reading {
    level_bits: AtomicU32,
    /// Whether a dictation is being said, and how: one of the constants below.
    listening: AtomicU8,
    failure: Mutex<Option<ErrorCode>>,
}

const NOT_LISTENING: u8 = 0;
const HELD: u8 = 1;
const HANDS_FREE: u8 = 2;

/// A level meter. The samples are measured and wiped on the spot, and the device closes on `stop`.
#[derive(Default)]
pub struct MicTest {
    capture: Mutex<Option<Box<dyn AudioCapture>>>,
    reading: Arc<Reading>,
    choice: MicChoice,
}

/// The Bar, with each level also kept for the setup's page, which draws it while the first sentence
/// is said. The microphone is not opened a second time for that.
pub(crate) struct Metered<B> {
    bar: B,
    reading: Arc<Reading>,
}

impl<B: BarSink> BarSink for Metered<B> {
    fn show(&self, view: BarView) {
        let listening = match view {
            BarView::Listening { hands_free: true, .. } => HANDS_FREE,
            BarView::Listening { .. } => HELD,
            _ => NOT_LISTENING,
        };
        self.reading.listening.store(listening, Ordering::SeqCst);
        if listening == NOT_LISTENING {
            self.reading.level_bits.store(0, Ordering::SeqCst);
        }
        self.bar.show(view);
    }

    fn level(&self, level: f32) {
        self.reading.level_bits.store(level.to_bits(), Ordering::SeqCst);
        self.bar.level(level);
    }

    fn set_locale(&self, locale: Locale) {
        self.bar.set_locale(locale);
    }

    fn set_position(&self, position: BarPosition, x: u16) {
        self.bar.set_position(position, x);
    }

    fn live(&self, text: &str) {
        self.bar.live(text);
    }
}

impl MicTest {
    pub(crate) fn metered<B: BarSink>(&self, bar: B) -> Metered<B> {
        Metered { bar, reading: self.reading.clone() }
    }

    /// Listens on the same microphone a dictation would.
    pub(crate) fn new(choice: MicChoice) -> Self {
        Self { choice, ..Self::default() }
    }

    pub fn start(&self) {
        // Its own source, opened for the meter and closed with it; the dictation's stays as it is.
        self.start_with(&mut MicSource::new(self.choice.clone()));
    }

    fn start_with(&self, source: &mut dyn AudioSource) {
        let mut capture = self.capture.lock().unwrap();
        if capture.is_some() {
            return;
        }
        self.reading.level_bits.store(0, Ordering::SeqCst);
        *self.reading.failure.lock().unwrap() = None;
        let reading = self.reading.clone();
        *capture = Some(source.start(Arc::new(move |event| match event {
            AudioEvent::Opened => {}
            AudioEvent::Chunk(samples) => {
                let mut samples = samples.into_vec();
                reading.level_bits.store(level_of(&samples).to_bits(), Ordering::SeqCst);
                wipe_samples(&mut samples);
            }
            AudioEvent::Failed(code) => *reading.failure.lock().unwrap() = Some(code),
        })));
    }

    pub fn stop(&self) {
        *self.capture.lock().unwrap() = None;
        self.reading.level_bits.store(0, Ordering::SeqCst);
    }

    /// 0..1, as the Bar shows it.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.reading.level_bits.load(Ordering::SeqCst))
    }

    /// Whether a dictation is being said right now: `no`, `held` or `handsFree`. The meter alone, with
    /// nothing dictated, is `no`.
    pub fn listening(&self) -> &'static str {
        match self.reading.listening.load(Ordering::SeqCst) {
            HELD => "held",
            HANDS_FREE => "handsFree",
            _ => "no",
        }
    }

    pub fn failure(&self) -> Option<&'static str> {
        self.reading.failure.lock().unwrap().map(ErrorCode::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use yozma_core::fake::FakeAudio;

    fn wait_for(what: &str, done: impl Fn() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("waited too long for {what}");
    }

    #[test]
    fn the_meter_rises_with_sound_and_the_device_closes_on_stop() {
        let test = MicTest::default();
        let mut audio = FakeAudio::speech(40);
        let open = audio.open.clone();
        test.start_with(&mut audio);
        wait_for("the level to rise", || test.level() > 0.0);
        assert!(test.failure().is_none());
        assert!(open.load(Ordering::SeqCst));

        test.stop();
        assert!(!open.load(Ordering::SeqCst), "the microphone must not stay on");
        assert_eq!(test.level(), 0.0);
    }

    #[test]
    fn a_dictation_moves_the_meter_without_a_test_and_leaves_it_still() {
        struct Quiet;
        impl BarSink for Quiet {
            fn show(&self, _view: BarView) {}
            fn level(&self, _level: f32) {}
        }
        let test = MicTest::default();
        let bar = test.metered(Quiet);
        assert_eq!(test.listening(), "no");
        bar.show(BarView::Listening { hands_free: false, warning: None });
        bar.level(0.5);
        assert_eq!((test.level(), test.listening()), (0.5, "held"));
        bar.show(BarView::Listening { hands_free: true, warning: None });
        assert_eq!(test.listening(), "handsFree");
        bar.show(BarView::Processing);
        assert_eq!((test.level(), test.listening()), (0.0, "no"));
    }

    #[test]
    fn a_second_start_does_not_open_a_second_device() {
        let test = MicTest::default();
        let mut first = FakeAudio::speech(40);
        let mut second = FakeAudio::speech(40);
        let second_open = second.open.clone();
        test.start_with(&mut first);
        test.start_with(&mut second);
        assert!(!second_open.load(Ordering::SeqCst));
        test.stop();
    }
}
