//! What first-run setup needs from the machine: hearing the microphone, with nothing dictated and
//! nothing kept. It stops when the Hub closes. Seeing the key is the hook's own job.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use yozma_audio::{MicChoice, MicSource};
use yozma_core::ErrorCode;
use yozma_core::audio::{level_of, wipe_samples};
use yozma_core::ports::{AudioCapture, AudioEvent, AudioSource};

#[derive(Default)]
struct Reading {
    level_bits: AtomicU32,
    failure: Mutex<Option<ErrorCode>>,
}

/// A level meter. The samples are measured and wiped on the spot, and the device closes on `stop`.
#[derive(Default)]
pub struct MicTest {
    capture: Mutex<Option<Box<dyn AudioCapture>>>,
    reading: Arc<Reading>,
    choice: MicChoice,
}

impl MicTest {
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
