//! What the computer plays: the other side of a call, for Kotib. The microphone is "you", this is
//! "them", and keeping the two apart tells two speakers from each other with no work at all.
//!
//! An output device opened as an input gives back what it is playing (WASAPI loopback on Windows,
//! a Core Audio tap on macOS 14.6 and later). Everything the computer plays comes with it, not
//! only the call.
//!
//! Windows delivers nothing at all while nothing is playing, so the samples alone do not say when
//! something was said. A [`Timeline`] fills those gaps with silence by the clock: the audio sent
//! out is always as long as the time that has passed, and lines up with the microphone's.
//!
//! Like the microphone, this keeps nothing and writes nothing to disk.

use crate::{Chunker, Resampler};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use yozma_core::audio::SAMPLE_RATE;

/// Audio that arrives this much behind the clock is late, not lost. Past it, there was a gap.
const LATE_MS: u64 = 200;
/// A microphone this far behind is taken to give nothing for now.
const LOST: Duration = Duration::from_secs(2);
/// How often the worker looks at the stream and fills silence.
const TICK: Duration = Duration::from_millis(100);
/// How long to wait before trying again when no output device can be opened mid-meeting.
const RETRY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemSoundError {
    /// No speakers or headphones.
    NoOutput,
    /// The system does not let us listen: an older macOS, or permission not given.
    NotAllowed(String),
    Failed(String),
}

impl std::fmt::Display for SystemSoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOutput => write!(f, "no output device"),
            Self::NotAllowed(detail) => write!(f, "listening to the system's sound is not allowed: {detail}"),
            Self::Failed(detail) => write!(f, "cannot listen to the system's sound: {detail}"),
        }
    }
}

impl std::error::Error for SystemSoundError {}

impl From<cpal::Error> for SystemSoundError {
    fn from(error: cpal::Error) -> Self {
        match error.kind() {
            ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => Self::NoOutput,
            ErrorKind::PermissionDenied | ErrorKind::UnsupportedOperation => Self::NotAllowed(error.to_string()),
            _ => Self::Failed(error.to_string()),
        }
    }
}

type OnChunk = Box<dyn FnMut(Box<[i16]>) + Send>;

/// 16 kHz mono, exactly as long as the time that has passed since it began.
struct Timeline {
    channels: usize,
    resampler: Resampler,
    mono: Vec<f32>,
    converted: Vec<f32>,
    chunker: Chunker,
    on_chunk: OnChunk,
    /// Samples sent on so far, silence included, at 16 kHz.
    sent: u64,
    /// Nothing was playing just now: the next audio starts at its own time, not after the last.
    quiet: bool,
}

impl Timeline {
    fn new(on_chunk: OnChunk) -> Self {
        Self {
            channels: 1,
            resampler: Resampler::new(SAMPLE_RATE, SAMPLE_RATE),
            mono: Vec::new(),
            converted: Vec::new(),
            chunker: Chunker::new(),
            on_chunk,
            sent: 0,
            quiet: true,
        }
    }

    /// For a stream that has just been opened, which may differ from the one before it.
    fn rewire(&mut self, channels: usize, rate: u32) {
        self.channels = channels.max(1);
        self.resampler = Resampler::new(rate, SAMPLE_RATE);
        self.quiet = true;
    }

    fn at(now: Duration) -> u64 {
        now.as_millis() as u64 * u64::from(SAMPLE_RATE) / 1_000
    }

    fn silence(&mut self, mut samples: u64) {
        const ZEROS: [f32; 1_600] = [0.0; 1_600];
        self.sent += samples;
        while samples > 0 {
            let piece = samples.min(ZEROS.len() as u64);
            self.chunker.push(&ZEROS[..piece as usize], &mut self.on_chunk);
            samples -= piece;
        }
    }

    /// Audio that has just arrived, `now` after the start, so it ends about now.
    fn feed<T>(&mut self, input: &[T], now: Duration)
    where
        T: Sample,
        f32: FromSample<T>,
    {
        self.mono.clear();
        // Left and right carry different people as often as not, so both are kept. Channels past
        // those are a surround set's, which calls leave empty.
        let used = self.channels.min(2);
        self.mono.extend(
            input
                .chunks_exact(self.channels)
                .map(|frame| frame[..used].iter().map(|&sample| f32::from_sample(sample)).sum::<f32>() / used as f32),
        );
        self.converted.clear();
        self.resampler.process(&self.mono, &mut self.converted);
        let behind = Self::at(now).saturating_sub(self.sent + self.converted.len() as u64);
        if self.quiet || behind > LATE_MS * u64::from(SAMPLE_RATE) / 1_000 {
            self.silence(behind);
        }
        self.quiet = false;
        self.sent += self.converted.len() as u64;
        self.chunker.push(&self.converted, &mut self.on_chunk);
    }

    /// Called now and then: nothing arrives while nothing plays, and that has to be heard as
    /// silence. Stays `LATE_MS` behind, in case audio is on its way.
    fn tick(&mut self, now: Duration) {
        let settled = Self::at(now.saturating_sub(Duration::from_millis(LATE_MS)));
        if settled > self.sent {
            self.quiet = true;
            self.silence(settled - self.sent);
        }
    }
}

impl Drop for Timeline {
    fn drop(&mut self) {
        for sample in self.mono.iter_mut().chain(&mut self.converted) {
            // SAFETY: the reference is valid; volatile keeps this write from being removed.
            unsafe { std::ptr::write_volatile(sample, 0.0) };
        }
    }
}

struct Listening {
    _stream: cpal::Stream,
    /// The device it listens to, to notice when another becomes the default.
    device: Option<cpal::DeviceId>,
    /// The stream reported that it cannot go on: unplugged, or another device is the default now.
    dead: Arc<AtomicBool>,
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    timeline: Arc<Mutex<Timeline>>,
    started: Instant,
    dead: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    device.build_input_stream(
        config,
        move |input: &[T], _| {
            if let Ok(mut timeline) = timeline.lock() {
                timeline.feed(input, started.elapsed());
            }
        },
        move |error: cpal::Error| match error.kind() {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied => log::debug!("system sound: {error}"),
            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::DeviceChanged => {
                log::info!("system sound: opening again: {error}");
                dead.store(true, Ordering::SeqCst);
            }
            _ => log::warn!("system sound: {error}"),
        },
        None,
    )
}

fn default_id() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device().and_then(|device| device.id().ok())
}

impl Listening {
    /// Whether it still hears what is being played. No default at all is no reason to stop: the
    /// stream itself reports a device that is gone.
    fn current(&self) -> bool {
        !self.dead.load(Ordering::SeqCst) && default_id().is_none_or(|id| self.device.as_ref() == Some(&id))
    }
}

fn listen(timeline: &Arc<Mutex<Timeline>>, started: Instant) -> Result<Listening, SystemSoundError> {
    let device = crate::exactly(cpal::default_host().default_output_device().ok_or(SystemSoundError::NoOutput)?);
    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let (channels, rate) = (usize::from(supported.channels()), supported.sample_rate());
    let config: cpal::StreamConfig = supported.into();
    if let Ok(mut timeline) = timeline.lock() {
        timeline.rewire(channels, rate);
    }
    let dead = Arc::new(AtomicBool::new(false));
    let (to, gone) = (timeline.clone(), dead.clone());
    // What Windows and macOS mix in. Both give 32-bit float unless a driver insists otherwise.
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, to, started, gone),
        SampleFormat::I16 => build::<i16>(&device, config, to, started, gone),
        SampleFormat::I32 => build::<i32>(&device, config, to, started, gone),
        other => return Err(SystemSoundError::Failed(format!("sample format {other:?} is not handled"))),
    }?;
    stream.play()?;
    log::info!("system sound: {rate} Hz, {channels} channels, {format:?}");
    Ok(Listening { _stream: stream, device: device.id().ok(), dead })
}

/// Keeps another source, the microphone, in step with a [`SystemSound`]. A device can take half a
/// second from being opened to its first audio, so when it was opened says nothing: only when its
/// audio arrives does.
pub struct InStep {
    began: Instant,
    sent: u64,
}

impl InStep {
    /// `began`: when the other source's first sample was, see [`SystemSound::began`].
    pub fn with(began: Instant) -> Self {
        Self { began, sent: 0 }
    }

    /// For a chunk that arrived at `arrived`: how many samples of silence go before it.
    pub fn silence_before(&mut self, chunk: usize, arrived: Instant) -> usize {
        let behind = Timeline::at(arrived.saturating_duration_since(self.began)).saturating_sub(self.sent + chunk as u64);
        let late = LATE_MS * u64::from(SAMPLE_RATE) / 1_000;
        let silence = if self.sent == 0 || behind > late { behind } else { 0 };
        self.sent += silence + chunk as u64;
        silence as usize
    }

    /// For a source that may have gone quiet for good, a microphone pulled out: how many samples of
    /// silence bring it to `LOST` before `now`. None while it is merely late.
    pub fn silence_until(&mut self, now: Instant) -> usize {
        let settled = Timeline::at(now.saturating_duration_since(self.began).saturating_sub(LOST));
        let silence = settled.saturating_sub(self.sent);
        self.sent += silence;
        silence as usize
    }
}

/// Listens until dropped. Dropping it closes the stream before it returns.
pub struct SystemSound {
    began: Instant,
    stop: Option<mpsc::Sender<()>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl SystemSound {
    /// `on_chunk` gets 100 ms of 16 kHz mono at a time, from [`SystemSound::began`] on, without
    /// gaps. It runs on the audio thread, so it must only pass the audio on. Opening a device can
    /// take a second: not for the thread that draws.
    ///
    /// Another default device (headphones plugged in) is followed. While there is none, silence
    /// goes out, so a meeting is never cut short by it.
    pub fn start(on_chunk: impl FnMut(Box<[i16]>) + Send + 'static) -> Result<Self, SystemSoundError> {
        let (stop, stopped) = mpsc::channel::<()>();
        let (opened, outcome) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("yozma-system-sound".into())
            .spawn(move || {
                let timeline = Arc::new(Mutex::new(Timeline::new(Box::new(on_chunk))));
                let started = Instant::now();
                // cpal streams stay on the thread that made them.
                let mut listening = match listen(&timeline, started) {
                    Ok(listening) => Some(listening),
                    Err(error) => {
                        let _ = opened.send(Err(error));
                        return;
                    }
                };
                let _ = opened.send(Ok(started));
                let mut tried = Instant::now();
                while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(TICK) {
                    if tried.elapsed() >= RETRY {
                        tried = Instant::now();
                        if !listening.as_ref().is_some_and(Listening::current) {
                            // The old one closes first.
                            drop(listening.take());
                            listening = listen(&timeline, started).inspect_err(|error| log::info!("system sound: {error}")).ok();
                        }
                    }
                    if let Ok(mut timeline) = timeline.lock() {
                        timeline.tick(started.elapsed());
                    }
                }
            })
            .map_err(|error| SystemSoundError::Failed(error.to_string()))?;
        match outcome.recv() {
            Ok(Ok(began)) => Ok(Self { began, stop: Some(stop), worker: Some(worker) }),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(SystemSoundError::Failed("the listening thread ended".into())),
        }
    }
}

impl SystemSound {
    /// When its first sample was. A little before `start` returned: opening the device took a while.
    pub fn began(&self) -> Instant {
        self.began
    }
}

impl Drop for SystemSound {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn timeline(channels: usize) -> (Timeline, Arc<Mutex<Vec<i16>>>) {
        let heard: Arc<Mutex<Vec<i16>>> = Arc::default();
        let to = heard.clone();
        let mut timeline = Timeline::new(Box::new(move |chunk| to.lock().unwrap().extend_from_slice(&chunk)));
        timeline.rewire(channels, RATE);
        (timeline, heard)
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// Plays `value` on every channel from `from` to `to`, in the 10 ms blocks Windows delivers.
    fn play(timeline: &mut Timeline, value: f32, from: u64, to: u64) {
        let block = vec![value; RATE as usize / 100 * timeline.channels];
        for end in (from + 10..=to).step_by(10) {
            timeline.feed(&block, ms(end));
        }
    }

    /// Where the first loud sample is, in milliseconds.
    fn first_loud(samples: &[i16]) -> usize {
        samples.iter().position(|sample| sample.abs() > 5_000).expect("nothing loud") / 16
    }

    #[test]
    fn sound_after_a_quiet_start_keeps_its_own_time() {
        let (mut timeline, heard) = timeline(2);
        for now in (100..=3_000).step_by(100) {
            timeline.tick(ms(now));
        }
        play(&mut timeline, 0.5, 3_050, 4_050);
        let heard = heard.lock().unwrap();
        assert!(first_loud(&heard).abs_diff(3_050) <= 15, "at {} ms", first_loud(&heard));
        assert!((heard.len() / 16).abs_diff(4_050) <= 110, "{} ms long", heard.len() / 16);
    }

    #[test]
    fn a_gap_between_two_sounds_is_as_long_as_it_was() {
        let (mut timeline, heard) = timeline(2);
        play(&mut timeline, 0.5, 0, 1_000);
        for now in (1_100..=6_000).step_by(100) {
            timeline.tick(ms(now));
        }
        play(&mut timeline, 0.5, 6_000, 7_000);
        let heard = heard.lock().unwrap();
        let after = first_loud(&heard[2_000 * 16..]) + 2_000;
        assert!(after.abs_diff(6_000) <= 15, "at {after} ms");
    }

    #[test]
    fn late_blocks_do_not_put_holes_in_speech() {
        let (mut timeline, heard) = timeline(1);
        play(&mut timeline, 0.5, 0, 500);
        // 120 ms that come at once, late, as they do on a busy computer.
        let block = vec![0.5; RATE as usize / 100];
        for _ in 0..12 {
            timeline.feed(&block, ms(620));
        }
        play(&mut timeline, 0.5, 620, 1_000);
        let heard = heard.lock().unwrap();
        assert!(heard[100..].iter().all(|sample| *sample > 10_000));
    }

    #[test]
    fn a_voice_on_one_side_only_is_kept() {
        let (mut timeline, heard) = timeline(2);
        let block: Vec<f32> = [0.0, 0.8].repeat(RATE as usize / 100);
        for end in (10..=1_000).step_by(10) {
            timeline.feed(&block, ms(end));
        }
        let heard = heard.lock().unwrap();
        assert!(heard[8_000].abs_diff((0.4 * f32::from(i16::MAX)) as i16) < 200);
    }

    #[test]
    fn a_microphone_slow_to_start_is_put_where_its_audio_belongs() {
        let began = Instant::now();
        let mut microphone = InStep::with(began);
        // Its first 100 ms were all there 600 ms after the start, so they began at 500 ms.
        assert_eq!(microphone.silence_before(1_600, began + ms(600)), 8_000);
        // Steady from there, and a little late once: nothing to put in.
        assert_eq!(microphone.silence_before(1_600, began + ms(700)), 0);
        assert_eq!(microphone.silence_before(1_600, began + ms(950)), 0);
        // It was gone for a second.
        assert_eq!(microphone.silence_before(1_600, began + ms(1_900)), 16_000);
        // Then it was pulled out: silence takes its place, and if it comes back, that is now.
        assert_eq!(microphone.silence_until(began + ms(3_000)), 0);
        assert_eq!(microphone.silence_until(began + ms(5_900)), 32_000);
        assert_eq!(microphone.silence_before(1_600, began + ms(6_000)), 32_000);
    }

    /// Something in the process, such as the Hub's window, set Windows' helper threads up its own
    /// way. Opening "the default device" fails from then on; this has to work all the same.
    #[cfg(windows)]
    #[test]
    fn it_opens_with_the_helper_threads_set_up_by_someone_else() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        use windows::Win32::System::Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback};
        unsafe extern "system" fn take_over(_: PTP_CALLBACK_INSTANCE, _: *mut core::ffi::c_void) {
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            std::thread::sleep(Duration::from_millis(100));
        }
        // A build machine may have no speakers.
        if default_id().is_none() {
            return;
        }
        for _ in 0..12 {
            unsafe { TrySubmitThreadpoolCallback(Some(take_over), None, None) }.unwrap();
        }
        std::thread::sleep(Duration::from_millis(700));
        for _ in 0..3 {
            SystemSound::start(|_| {}).expect("listening");
        }
    }

    #[test]
    fn a_new_device_goes_on_where_the_last_one_stopped() {
        let (mut timeline, heard) = timeline(2);
        play(&mut timeline, 0.5, 0, 1_000);
        timeline.tick(ms(1_700));
        timeline.rewire(1, 44_100);
        for end in (2_010..=3_000).step_by(10) {
            timeline.feed(&[0.5f32; 441], ms(end));
        }
        let length = heard.lock().unwrap().len() / 16;
        assert!(length.abs_diff(3_000) <= 110, "{length} ms long");
    }
}
