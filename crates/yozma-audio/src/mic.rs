//! The real microphone.
//!
//! One long-lived "yozma-mic" thread owns a prepared stream (cpal streams must stay on the thread
//! that made them). Opening a device cold took a median 951 ms, and up to 5 s, on a Realtek array,
//! so the stream is built ahead of time and kept PAUSED between dictations: a dictation only
//! plays it, which takes a few milliseconds. Paused, it captures nothing, so the Windows and macOS
//! microphone indicators still show the microphone on only while a dictation is recording. Where a
//! backend cannot pause, or the device is a Bluetooth headset (whose prepared input could hold it
//! in call mode), the stream is closed after each dictation instead, as it always was.
//!
//! Samples go through a shared slot that holds the current dictation's converter. With no
//! dictation the slot is empty and whatever a callback still brings is dropped on the spot.
//!
//! A device that delivers nothing but exact zeros (seen on some 44.1 kHz inputs for whole
//! dictations) is not a quiet room but a dead input: after a short while of that, the other
//! inputs are tried and the first that gives any sound takes over the dictation.

use crate::{Chunker, Resampler};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, I24, Sample, SampleFormat, SizedSample, U24};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use yozma_core::ErrorCode;
use yozma_core::audio::{SAMPLE_RATE, wipe_samples};
use yozma_core::ports::{AudioCapture, AudioEvent, AudioEvents, AudioSource};

/// Which Windows privacy switch is off, if any. Windows shows no permission dialog for desktop
/// apps, so the user can only fix this if we name the exact switch.
#[cfg(windows)]
pub fn privacy_block() -> Option<ErrorCode> {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, w};

    fn is_denied(root: HKEY, path: &str) -> bool {
        let mut buffer = [0u16; 16];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        let status = unsafe {
            RegGetValueW(root, &HSTRING::from(path), w!("Value"), RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size))
        };
        if status.is_err() {
            return false;
        }
        let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..length]).eq_ignore_ascii_case("deny")
    }

    const MICROPHONE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    if is_denied(HKEY_LOCAL_MACHINE, MICROPHONE) || is_denied(HKEY_CURRENT_USER, MICROPHONE) {
        return Some(ErrorCode::MicDeniedGlobal);
    }
    if is_denied(HKEY_CURRENT_USER, &format!(r"{MICROPHONE}\NonPackaged")) {
        return Some(ErrorCode::MicDeniedDesktop);
    }
    None
}

/// macOS opens the microphone either way and gives zeros without the permission, so it has to be
/// looked at: nothing that happens later tells it from a broken microphone.
#[cfg(target_os = "macos")]
pub fn privacy_block() -> Option<ErrorCode> {
    (mic_permission() != MicPermission::Given).then_some(ErrorCode::MicDeniedGlobal)
}

/// What the system says about Yozma and the microphone, for a window that explains it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicPermission {
    /// The question was never shown, or is on the screen now.
    NotAsked,
    /// Refused, or not allowed on this computer at all.
    Blocked,
    Given,
}

/// Only a Mac asks. Windows has a switch, which `privacy_block` reads.
pub fn mic_permission() -> MicPermission {
    #[cfg(target_os = "macos")]
    return crate::mac_permission::permission();
    #[cfg(not(target_os = "macos"))]
    MicPermission::Given
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn privacy_block() -> Option<ErrorCode> {
    None
}

/// macOS asks the person once, and only when told to. Done as the first dictation starts, or the
/// microphone test in the setup: then it is clear what it is for. Waits for the answer.
fn ask_if_never_asked() {
    #[cfg(target_os = "macos")]
    if mic_permission() == MicPermission::NotAsked {
        crate::mac_permission::ask();
    }
}

fn code_for_open_error(kind: ErrorKind) -> ErrorCode {
    if let Some(code) = privacy_block() {
        return code;
    }
    match kind {
        ErrorKind::PermissionDenied => ErrorCode::MicDeniedDesktop,
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => ErrorCode::MicNotFound,
        _ => ErrorCode::MicBusy,
    }
}

/// A channel only takes over from the one in use once it is clearly louder, so the choice does
/// not flicker between two equally good microphones.
const SWITCH_RATIO: f64 = 2.0;
/// How much of a channel's past loudness carries into the next callback.
const ENERGY_DECAY: f64 = 0.9;

/// Picks one channel of a multichannel input and sends out finished chunks.
///
/// Averaging the channels is not safe: built-in laptop microphones are often arrays whose
/// channels are phase-inverted against each other (they cancel to near silence when summed) or
/// carry empty reference channels. Bluetooth headsets are mono, which is why they kept working.
/// The loudest channel is the one the user is speaking into.
struct Converter {
    channels: usize,
    mono: Vec<f32>,
    converted: Vec<f32>,
    resampler: Resampler,
    chunker: Chunker,
    events: AudioEvents,
    /// Recent loudness of each channel, for choosing which one to use.
    energy: Vec<f64>,
    block_energy: Vec<f64>,
    /// Loudest sample seen on each channel, written to the log when the microphone closes.
    peaks: Vec<f32>,
    chosen: usize,
    /// Frames delivered so far, counted at the device's own rate. Time on the wall says nothing
    /// about a device that has only just started to deliver.
    frames: u64,
    /// Whether any sample on any channel was other than an exact zero.
    heard: bool,
    started: Instant,
    /// From the start of the dictation to the first callback with data, for the log.
    first_audio: Option<Duration>,
}

impl Converter {
    fn new(channels: usize, input_rate: u32, events: AudioEvents) -> Self {
        let channels = channels.max(1);
        Self {
            channels,
            mono: Vec::new(),
            converted: Vec::new(),
            resampler: Resampler::new(input_rate, SAMPLE_RATE),
            chunker: Chunker::new(),
            events,
            energy: vec![0.0; channels],
            block_energy: vec![0.0; channels],
            peaks: vec![0.0; channels],
            chosen: 0,
            frames: 0,
            heard: false,
            started: Instant::now(),
            first_audio: None,
        }
    }

    fn feed<T>(&mut self, input: &[T])
    where
        T: Sample,
        f32: FromSample<T>,
    {
        if input.is_empty() {
            return;
        }
        self.first_audio.get_or_insert_with(|| self.started.elapsed());
        self.frames += (input.len() / self.channels) as u64;
        if !self.heard {
            // Unsigned formats are centred on their midpoint, which converts to exactly zero.
            self.heard = input.iter().any(|sample| f32::from_sample(*sample) != 0.0);
        }
        self.mono.clear();
        if self.channels == 1 {
            self.mono.extend(input.iter().map(|sample| f32::from_sample(*sample)));
            for &sample in &self.mono {
                self.peaks[0] = self.peaks[0].max(sample.abs());
            }
        } else {
            self.block_energy.fill(0.0);
            for frame in input.chunks_exact(self.channels) {
                for (channel, sample) in frame.iter().enumerate() {
                    let value = f32::from_sample(*sample);
                    self.block_energy[channel] += f64::from(value) * f64::from(value);
                    self.peaks[channel] = self.peaks[channel].max(value.abs());
                }
            }
            for (energy, block) in self.energy.iter_mut().zip(&self.block_energy) {
                *energy = *energy * ENERGY_DECAY + block;
            }
            let (loudest, &loudest_energy) = self.energy.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap_or((0, &0.0));
            if loudest != self.chosen && loudest_energy > self.energy[self.chosen] * SWITCH_RATIO {
                log::debug!("mic: channel {} of {} is now the loudest", loudest + 1, self.channels);
                self.chosen = loudest;
            }
            let chosen = self.chosen;
            self.mono.extend(input.chunks_exact(self.channels).map(|frame| f32::from_sample(frame[chosen])));
        }
        self.converted.clear();
        self.resampler.process(&self.mono, &mut self.converted);
        let events = &self.events;
        self.chunker.push(&self.converted, |chunk| events(AudioEvent::Chunk(chunk)));
    }
}

impl Drop for Converter {
    fn drop(&mut self) {
        // Levels only, never the audio: enough to tell a dead channel from a quiet room.
        let peaks: Vec<String> = self.peaks.iter().map(|peak| format!("{peak:.4}")).collect();
        log::info!(
            "mic channel peaks: [{}], used channel {}, first audio after {:?} ms{}",
            peaks.join(", "),
            self.chosen + 1,
            self.first_audio.map(|elapsed| elapsed.as_millis()),
            if self.heard || self.frames == 0 { "" } else { ", only exact zeros" }
        );
        for sample in &mut self.mono {
            // SAFETY: the reference is valid; volatile keeps this write from being removed.
            unsafe { std::ptr::write_volatile(sample, 0.0) };
        }
        for sample in &mut self.converted {
            // SAFETY: as above.
            unsafe { std::ptr::write_volatile(sample, 0.0) };
        }
    }
}

/// Where the stream's callback puts samples: the converter of the dictation under way, if any.
type Slot = Arc<Mutex<Option<Converter>>>;

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    slot: Slot,
    dead: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let errors = slot.clone();
    device.build_input_stream(
        config,
        move |input: &[T], _| {
            // With no dictation the slot is empty and the samples go no further than this.
            if let Ok(mut slot) = slot.lock()
                && let Some(converter) = slot.as_mut()
            {
                converter.feed(input);
            }
        },
        move |error: cpal::Error| match error.kind() {
            // Passing glitches: the stream carries on by itself.
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => log::debug!("mic: {error}"),
            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => {
                log::warn!("mic stream ended: {error}");
                // Built again for the next dictation; this one keeps what it already has.
                dead.store(true, Ordering::SeqCst);
                if let Ok(slot) = errors.lock()
                    && let Some(converter) = slot.as_ref()
                {
                    (converter.events)(AudioEvent::Failed(ErrorCode::MicNotFound));
                }
            }
            _ => log::warn!("mic: {error}"),
        },
        None,
    )
}

/// The name of the chosen microphone. Empty means whatever the system has as its default.
pub type MicChoice = Arc<Mutex<String>>;

/// Names, because that is what stays the same across restarts and unplugging.
pub fn input_device_names() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else { return Vec::new() };
    let mut names: Vec<String> = devices.filter_map(|device| device_name(&device)).collect();
    // On Linux every pair of speakers is among them, as what can be listened to.
    if cfg!(target_os = "linux") {
        names.retain(|name| !is_loopback(name));
    }
    names.dedup();
    names
}

fn device_name(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|description| description.name().to_string())
}

fn default_device_name() -> Option<String> {
    cpal::default_host().default_input_device().as_ref().and_then(device_name)
}

/// A device that has gone away must not cost a dictation: the default one stands in.
fn pick_device(wanted: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if !wanted.is_empty()
        && let Ok(mut devices) = host.input_devices()
        && let Some(device) = devices.find(|device| device_name(device).as_deref() == Some(wanted))
    {
        return Some(device);
    }
    host.default_input_device()
}

/// A Bluetooth headset can switch to its low-quality call mode for as long as its microphone is
/// set up, which would spoil whatever the person is listening to. Those are opened per dictation.
fn keeps_warm(name: &str) -> bool {
    let name = name.to_lowercase();
    !["hands-free", "handsfree", "bluetooth", "airpods"].iter().any(|word| name.contains(word))
}

/// Inputs that carry what the computer plays rather than what is said. Never a stand-in mic.
fn is_loopback(name: &str) -> bool {
    let name = name.to_lowercase();
    ["stereo mix", "what u hear", "wave out", "loopback", "monitor of", "blackhole", "soundflower"].iter().any(|word| name.contains(word))
}

/// Every format cpal can hand over as PCM. DSD is a bitstream, not samples.
fn is_pcm(format: SampleFormat) -> bool {
    matches!(
        format,
        SampleFormat::I8
            | SampleFormat::I16
            | SampleFormat::I24
            | SampleFormat::I32
            | SampleFormat::I64
            | SampleFormat::U8
            | SampleFormat::U16
            | SampleFormat::U24
            | SampleFormat::U32
            | SampleFormat::U64
            | SampleFormat::F32
            | SampleFormat::F64
    )
}

/// One of a device's supported ranges, as plain numbers so the choice can be tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Offer {
    format: SampleFormat,
    channels: u16,
    min_rate: u32,
    max_rate: u32,
}

/// The rate to ask for within an offer: 48 kHz where it can, 16 kHz next (what we end up with),
/// otherwise the nearest the device allows to 48 kHz.
fn rate_within(offer: &Offer) -> u32 {
    [48_000, SAMPLE_RATE]
        .into_iter()
        .find(|rate| (offer.min_rate..=offer.max_rate).contains(rate))
        .unwrap_or_else(|| 48_000.clamp(offer.min_rate, offer.max_rate.max(offer.min_rate)))
}

/// For a device whose default configuration cannot be read or is not PCM. Prefers formats that
/// are cheapest to convert, a common rate, and as few channels as there are.
fn best_offer(offers: &[Offer]) -> Option<(Offer, u32)> {
    let format_rank = |format: SampleFormat| match format {
        SampleFormat::F32 => 0,
        SampleFormat::I16 => 1,
        SampleFormat::I32 | SampleFormat::I24 => 2,
        _ => 3,
    };
    offers
        .iter()
        .filter(|offer| is_pcm(offer.format) && offer.channels >= 1 && offer.max_rate >= offer.min_rate)
        .map(|offer| (*offer, rate_within(offer)))
        .min_by_key(|(offer, rate)| {
            let common = u32::from(![48_000, SAMPLE_RATE].contains(rate));
            (format_rank(offer.format), common, rate.abs_diff(48_000), offer.channels)
        })
}

/// Left to itself PulseAudio hands the sound over in pieces of up to two seconds: the bar would stand
/// still, the words would come late and the end of a sentence would be waited for.
#[cfg(target_os = "linux")]
fn in_small_pieces(device: &cpal::Device, mut config: cpal::StreamConfig) -> cpal::StreamConfig {
    if device.id().is_ok_and(|id| id.host() == cpal::HostId::PulseAudio) {
        config.buffer_size = cpal::BufferSize::Fixed(config.sample_rate / 50);
    }
    config
}

#[cfg(not(target_os = "linux"))]
fn in_small_pieces(_device: &cpal::Device, config: cpal::StreamConfig) -> cpal::StreamConfig {
    config
}

fn input_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, ErrorCode> {
    let first_error = match device.default_input_config() {
        Ok(config) if is_pcm(config.sample_format()) => return Ok(config),
        Ok(config) => {
            log::warn!("mic default format {:?} is not PCM", config.sample_format());
            ErrorCode::MicBusy
        }
        Err(error) => {
            log::warn!("mic config: {error}");
            code_for_open_error(error.kind())
        }
    };
    let ranges: Vec<cpal::SupportedStreamConfigRange> = match device.supported_input_configs() {
        Ok(ranges) => ranges.collect(),
        Err(error) => {
            log::warn!("mic configs: {error}");
            return Err(first_error);
        }
    };
    let offers: Vec<Offer> = ranges
        .iter()
        .map(|range| Offer {
            format: range.sample_format(),
            channels: range.channels(),
            min_rate: range.min_sample_rate(),
            max_rate: range.max_sample_rate(),
        })
        .collect();
    let (chosen, rate) = best_offer(&offers).ok_or(first_error)?;
    let range = ranges.into_iter().find(|range| {
        range.sample_format() == chosen.format
            && range.channels() == chosen.channels
            && range.min_sample_rate() == chosen.min_rate
            && range.max_sample_rate() == chosen.max_rate
    });
    range.and_then(|range| range.try_with_sample_rate(rate)).ok_or(first_error)
}

/// A stream built and paused, ready to be played the moment a dictation starts.
struct Prepared {
    stream: cpal::Stream,
    slot: Slot,
    /// The stream reported that it cannot go on.
    dead: Arc<AtomicBool>,
    /// What it was built for: a device's name, or empty for the default.
    target: String,
    /// The device that actually opened, which is the default when the named one was missing.
    device: String,
    channels: usize,
    rate: u32,
}

impl Prepared {
    fn build(target: &str) -> Result<Self, ErrorCode> {
        if let Some(code) = privacy_block() {
            return Err(code);
        }
        let device = pick_device(target).ok_or(ErrorCode::MicNotFound)?;
        Self::open(target, &device).or_else(|code| {
            log::info!("mic: {}, trying the device itself", code.as_str());
            Self::open(target, &crate::exactly(device))
        })
    }

    fn open(target: &str, device: &cpal::Device) -> Result<Self, ErrorCode> {
        let name = device_name(device).unwrap_or_default();
        let supported = input_config(device)?;
        let format = supported.sample_format();
        let (channels, rate) = (usize::from(supported.channels()), supported.sample_rate());
        let slot: Slot = Arc::default();
        let dead = Arc::new(AtomicBool::new(false));
        let config = in_small_pieces(device, supported.into());
        let (to, gone) = (slot.clone(), dead.clone());
        let stream = match format {
            SampleFormat::I8 => build_stream::<i8>(device, config, to, gone),
            SampleFormat::I16 => build_stream::<i16>(device, config, to, gone),
            SampleFormat::I24 => build_stream::<I24>(device, config, to, gone),
            SampleFormat::I32 => build_stream::<i32>(device, config, to, gone),
            SampleFormat::I64 => build_stream::<i64>(device, config, to, gone),
            SampleFormat::U8 => build_stream::<u8>(device, config, to, gone),
            SampleFormat::U16 => build_stream::<u16>(device, config, to, gone),
            SampleFormat::U24 => build_stream::<U24>(device, config, to, gone),
            SampleFormat::U32 => build_stream::<u32>(device, config, to, gone),
            SampleFormat::U64 => build_stream::<u64>(device, config, to, gone),
            SampleFormat::F32 => build_stream::<f32>(device, config, to, gone),
            SampleFormat::F64 => build_stream::<f64>(device, config, to, gone),
            other => {
                log::warn!("mic sample format {other:?} is not handled");
                return Err(ErrorCode::MicBusy);
            }
        }
        .map_err(|error| {
            log::warn!("mic open: {error}");
            code_for_open_error(error.kind())
        })?;
        log::info!("mic: {name:?}, {rate} Hz, {channels} channels, {format:?}");
        Ok(Self { stream, slot, dead, target: target.to_string(), device: name, channels, rate })
    }

    /// Still the right stream for `target`. The default device is compared by name, which costs a
    /// millisecond or so; a named device is trusted until its stream reports that it is gone.
    fn fits(&self, target: &str) -> bool {
        if self.dead.load(Ordering::SeqCst) || self.target != target {
            return false;
        }
        if target.is_empty() { default_device_name().as_deref() == Some(self.device.as_str()) } else { self.device == target }
    }

    fn install(&self, events: AudioEvents) {
        let converter = Converter::new(self.channels, self.rate, events);
        if let Ok(mut slot) = self.slot.lock() {
            *slot = Some(converter);
        }
    }

    /// Takes the converter out, so nothing more reaches the dictation. It drops here, off the
    /// audio thread, which is where its level summary goes to the log.
    fn detach(&self) {
        let converter = self.slot.lock().ok().and_then(|mut slot| slot.take());
        drop(converter);
    }

    /// Frames delivered to the current dictation, and whether any of them was not silent.
    fn heard(&self) -> (u64, bool) {
        self.slot.lock().ok().and_then(|slot| slot.as_ref().map(|converter| (converter.frames, converter.heard))).unwrap_or((0, false))
    }

    /// Pauses, or says it could not: a stream that cannot pause must not be kept.
    fn pause(&self) -> bool {
        match self.stream.pause() {
            Ok(()) => true,
            Err(error) => {
                log::info!("mic: cannot pause ({error}), closing it instead");
                false
            }
        }
    }
}

/// This much audio of nothing but exact zeros, and the device is taken for dead.
const ZEROS_BEFORE_PROBING_MS: u64 = 700;
/// How long another input has to give any sound at all once it plays.
const PROBE_MS: u64 = 400;
/// Building a stream can take a second, and the person is waiting to be heard.
const MAX_PROBES: usize = 4;
/// What a probe keeps while it is being judged, about 3 s. Older pieces are wiped.
const PROBE_KEEP_CHUNKS: usize = 30;
/// How often the worker looks at a recording dictation.
const WATCH_EVERY: Duration = Duration::from_millis(25);

/// Holds a probe's audio until it is chosen, so what was said while it was being judged is kept.
#[derive(Default)]
struct Gate {
    open: AtomicBool,
    held: Mutex<VecDeque<Box<[i16]>>>,
}

impl Gate {
    fn events(gate: &Arc<Self>, session: AudioEvents) -> AudioEvents {
        let gate = gate.clone();
        Arc::new(move |event| {
            let Ok(mut held) = gate.held.lock() else { return };
            if gate.open.load(Ordering::SeqCst) {
                drop(held);
                session(event);
            } else if let AudioEvent::Chunk(chunk) = event {
                held.push_back(chunk);
                if held.len() > PROBE_KEEP_CHUNKS
                    && let Some(mut oldest) = held.pop_front()
                {
                    wipe_samples(&mut oldest);
                }
            }
        })
    }

    /// Sends on what was held, in order, and everything after it straight away.
    fn open(&self, session: &AudioEvents) {
        let Ok(mut held) = self.held.lock() else { return };
        for chunk in held.drain(..) {
            session(AudioEvent::Chunk(chunk));
        }
        self.open.store(true, Ordering::SeqCst);
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        if let Ok(held) = self.held.get_mut() {
            for chunk in held.iter_mut() {
                wipe_samples(chunk);
            }
        }
    }
}

struct ProbeStream {
    prepared: Prepared,
    gate: Arc<Gate>,
    playing_since: Instant,
}

/// Other inputs being tried while the dictation's own one gives only zeros.
struct Probe {
    untried: VecDeque<String>,
    running: Vec<ProbeStream>,
}

enum Verdict {
    Waiting,
    Use(usize),
    NoneHeard,
}

impl Probe {
    /// Best first: the device that saved an earlier dictation, then the default, then the rest.
    fn new(current: &str, rescued_by: Option<&str>) -> Self {
        let mut names: Vec<String> = Vec::new();
        names.extend(rescued_by.map(str::to_string));
        names.extend(default_device_name());
        names.extend(input_device_names());
        let mut untried = VecDeque::new();
        for name in names {
            if name != current && !name.is_empty() && !is_loopback(&name) && !untried.contains(&name) && untried.len() < MAX_PROBES {
                untried.push_back(name);
            }
        }
        log::info!("mic: {current:?} gives only zeros, trying {} other inputs", untried.len());
        Self { untried, running: Vec::new() }
    }

    /// Opens the next input, one per look so a stop is never kept waiting for all of them.
    fn open_next(&mut self, session: &AudioEvents) {
        let Some(name) = self.untried.pop_front() else { return };
        let prepared = match Prepared::build(&name) {
            Ok(prepared) if prepared.device == name => prepared,
            Ok(_) => return,
            Err(code) => {
                log::info!("mic: {name:?} cannot be tried: {}", code.as_str());
                return;
            }
        };
        let gate = Arc::new(Gate::default());
        prepared.install(Gate::events(&gate, session.clone()));
        if let Err(error) = prepared.stream.play() {
            log::info!("mic: {name:?} cannot be tried: {error}");
            return;
        }
        self.running.push(ProbeStream { prepared, gate, playing_since: Instant::now() });
    }

    /// In order of preference: a better input still being judged is waited for.
    fn verdict(&self) -> Verdict {
        for (index, probe) in self.running.iter().enumerate() {
            if probe.prepared.heard().1 {
                return Verdict::Use(index);
            }
            if probe.playing_since.elapsed() < Duration::from_millis(PROBE_MS) {
                return Verdict::Waiting;
            }
        }
        if self.untried.is_empty() { Verdict::NoneHeard } else { Verdict::Waiting }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        for probe in &self.running {
            let _ = probe.prepared.stream.pause();
            probe.prepared.detach();
        }
    }
}

struct Session {
    id: u64,
    events: AudioEvents,
    /// Sound was heard, or every other input was tried: nothing more to watch for.
    settled: bool,
}

enum Command {
    Prepare { wanted: String },
    Start { session: u64, wanted: String, events: AudioEvents, asked: Instant },
    Stop { session: u64 },
}

/// Owns every stream, on the one thread they may live on.
#[derive(Default)]
struct Worker {
    prepared: Option<Prepared>,
    session: Option<Session>,
    probe: Option<Probe>,
    /// An input that gave sound when the chosen one gave only zeros. Kept for this run only, and
    /// used in place of the default; a microphone chosen by name is still tried first.
    rescued_by: Option<String>,
}

impl Worker {
    fn run(mut self, commands: mpsc::Receiver<Command>) {
        loop {
            let command = if self.session.is_some() {
                match commands.recv_timeout(WATCH_EVERY) {
                    Ok(command) => Some(command),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                // Nothing recording: sleep until told otherwise.
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => break,
                }
            };
            match command {
                Some(Command::Prepare { wanted }) => self.prepare(&wanted),
                Some(Command::Start { session, wanted, events, asked }) => self.start(session, &wanted, events, asked),
                // A stop for a dictation that was already replaced changes nothing.
                Some(Command::Stop { session }) if self.session.as_ref().is_some_and(|current| current.id == session) => self.stop(),
                Some(Command::Stop { .. }) | None => {}
            }
            self.watch();
        }
        if self.session.is_some() {
            self.stop();
        }
    }

    /// The device a dictation should open: the chosen one, or the one that saved an earlier
    /// dictation from a dead default.
    fn target(&self, wanted: &str) -> String {
        if wanted.is_empty() { self.rescued_by.clone().unwrap_or_default() } else { wanted.to_string() }
    }

    fn prepare(&mut self, wanted: &str) {
        if self.session.is_some() {
            return;
        }
        let target = self.target(wanted);
        if self.prepared.as_ref().is_some_and(|prepared| prepared.fits(&target)) {
            return;
        }
        self.prepared = None;
        let began = Instant::now();
        match Prepared::build(&target) {
            Ok(prepared) if keeps_warm(&prepared.device) => {
                log::info!("mic: prepared in {} ms", began.elapsed().as_millis());
                self.prepared = Some(prepared);
            }
            Ok(prepared) => log::info!("mic: {:?} is opened per dictation", prepared.device),
            // Said when a dictation starts, where someone can act on it.
            Err(code) => log::info!("mic: not prepared: {}", code.as_str()),
        }
    }

    fn start(&mut self, session: u64, wanted: &str, events: AudioEvents, asked: Instant) {
        if self.session.is_some() {
            self.stop();
        }
        ask_if_never_asked();
        if let Some(code) = privacy_block() {
            log::warn!("mic: not opened: {}", code.as_str());
            // A stream built before the switch was turned off must not be used to get round it.
            self.prepared = None;
            events(AudioEvent::Failed(code));
            return;
        }
        let target = self.target(wanted);
        let mut warm = self.prepared.as_ref().is_some_and(|prepared| prepared.fits(&target));
        loop {
            if !warm {
                self.prepared = None;
                match Prepared::build(&target) {
                    Ok(prepared) => self.prepared = Some(prepared),
                    Err(code) => {
                        events(AudioEvent::Failed(code));
                        return;
                    }
                }
            }
            let Some(prepared) = &self.prepared else { return };
            prepared.install(events.clone());
            match prepared.stream.play() {
                Ok(()) => break,
                Err(error) => {
                    log::warn!("mic play: {error}");
                    prepared.detach();
                    if warm {
                        // A stream kept since the last dictation may have gone stale: one fresh try.
                        warm = false;
                        continue;
                    }
                    let code = code_for_open_error(error.kind());
                    self.prepared = None;
                    events(AudioEvent::Failed(code));
                    return;
                }
            }
        }
        events(AudioEvent::Opened);
        let how = if warm { "started warm" } else { "opened cold" };
        log::info!("mic: {how} in {} ms", asked.elapsed().as_millis());
        self.session = Some(Session { id: session, events, settled: false });
    }

    fn stop(&mut self) {
        self.session = None;
        self.probe = None;
        let Some(prepared) = &self.prepared else { return };
        // Paused first, so everything said up to the stop still reaches the dictation.
        let paused = prepared.pause();
        prepared.detach();
        if !paused || !keeps_warm(&prepared.device) {
            self.prepared = None;
        } else if prepared.dead.load(Ordering::SeqCst) {
            // Ready again before the next dictation needs it.
            let target = prepared.target.clone();
            self.prepared = None;
            self.prepare_target(&target);
        }
    }

    fn prepare_target(&mut self, target: &str) {
        if let Ok(prepared) = Prepared::build(target).inspect_err(|code| log::info!("mic: not prepared again: {}", code.as_str())) {
            self.prepared = Some(prepared);
        }
    }

    /// While recording: has the device given anything but zeros, and if not, can another one?
    fn watch(&mut self) {
        let Some(session) = &mut self.session else { return };
        if session.settled {
            return;
        }
        let Some(prepared) = &self.prepared else { return };
        let (frames, heard) = prepared.heard();
        if heard {
            session.settled = true;
            self.probe = None;
            return;
        }
        if self.probe.is_none() {
            if frames * 1_000 < u64::from(prepared.rate) * ZEROS_BEFORE_PROBING_MS {
                return;
            }
            self.probe = Some(Probe::new(&prepared.device, self.rescued_by.as_deref()));
        }
        let events = session.events.clone();
        let Some(probe) = &mut self.probe else { return };
        match probe.verdict() {
            Verdict::Waiting => probe.open_next(&events),
            Verdict::NoneHeard => {
                log::info!("mic: no other input gave any sound; staying with {:?}", prepared.device);
                self.probe = None;
                session.settled = true;
            }
            Verdict::Use(index) => {
                let chosen = probe.running.remove(index);
                // The others close here, and what they held is wiped.
                self.probe = None;
                if let Some(old) = self.prepared.take() {
                    let _ = old.stream.pause();
                    old.detach();
                }
                chosen.gate.open(&events);
                log::info!("mic: switched to {:?}, which gives sound", chosen.prepared.device);
                self.rescued_by = Some(chosen.prepared.device.clone());
                self.prepared = Some(chosen.prepared);
                session.settled = true;
            }
        }
    }
}

/// The microphone as the engine sees it. Cheap to make: the worker thread starts with the
/// first `prepare` or `start`, and ends once this and every capture from it are gone.
#[derive(Default)]
pub struct MicSource {
    choice: MicChoice,
    worker: OnceLock<mpsc::Sender<Command>>,
    sessions: AtomicU64,
}

impl MicSource {
    pub fn new(choice: MicChoice) -> Self {
        Self { choice, ..Self::default() }
    }

    /// Builds the stream ahead of time, paused, so even the first dictation starts warm. Returns
    /// at once: the work happens on the microphone's own thread.
    pub fn prepare(&self) {
        let wanted = self.choice.lock().unwrap().clone();
        let _ = self.worker().send(Command::Prepare { wanted });
    }

    fn worker(&self) -> &mpsc::Sender<Command> {
        self.worker.get_or_init(|| {
            let (commands, received) = mpsc::channel();
            std::thread::Builder::new()
                .name("yozma-mic".into())
                .spawn(move || Worker::default().run(received))
                .expect("spawning the microphone thread");
            commands
        })
    }
}

struct MicCapture {
    session: u64,
    commands: mpsc::Sender<Command>,
}

impl AudioCapture for MicCapture {}

impl Drop for MicCapture {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop { session: self.session });
    }
}

impl AudioSource for MicSource {
    fn start(&mut self, events: AudioEvents) -> Box<dyn AudioCapture> {
        let session = self.sessions.fetch_add(1, Ordering::SeqCst) + 1;
        let wanted = self.choice.lock().unwrap().clone();
        let commands = self.worker().clone();
        let _ = commands.send(Command::Start { session, wanted, events, asked: Instant::now() });
        Box::new(MicCapture { session, commands })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn run(channels: usize, frames: impl Fn(usize) -> Vec<f32>) -> (i16, usize) {
        let peak = Arc::new(Mutex::new(0i16));
        let seen = peak.clone();
        let events: AudioEvents = Arc::new(move |event| {
            if let AudioEvent::Chunk(chunk) = event {
                let loudest = chunk.iter().map(|sample| sample.saturating_abs()).max().unwrap_or(0);
                let mut peak = seen.lock().unwrap();
                *peak = (*peak).max(loudest);
            }
        });
        let mut converter = Converter::new(channels, 48_000, events);
        // One second, in callbacks of 480 frames as WASAPI and CoreAudio commonly deliver.
        for block in 0..100 {
            let input: Vec<f32> = (block * 480..(block + 1) * 480).flat_map(&frames).collect();
            converter.feed(&input);
        }
        let chosen = converter.chosen;
        drop(converter);
        let peak = *peak.lock().unwrap();
        (peak, chosen)
    }

    fn voice(index: usize) -> f32 {
        (2.0 * PI * 300.0 * index as f32 / 48_000.0).sin() * 0.3
    }

    #[test]
    fn a_phase_inverted_array_is_not_cancelled_to_silence() {
        let (peak, _) = run(2, |index| vec![voice(index), -voice(index)]);
        assert!(peak > 8_000, "peak {peak}");
    }

    #[test]
    fn empty_channels_of_an_array_do_not_drown_the_voice() {
        let (peak, chosen) = run(4, |index| vec![0.0, voice(index), 0.0, 0.0]);
        assert!(peak > 8_000, "peak {peak}");
        assert_eq!(chosen, 1);
    }

    #[test]
    fn mono_passes_as_it_is() {
        let (peak, chosen) = run(1, |index| vec![voice(index)]);
        assert!(peak > 9_000, "peak {peak}");
        assert_eq!(chosen, 0);
    }

    #[test]
    fn similar_channels_keep_the_first_choice() {
        let (_, chosen) = run(2, |index| vec![voice(index), voice(index) * 1.1]);
        assert_eq!(chosen, 0);
    }

    fn silent_events() -> AudioEvents {
        Arc::new(|_| {})
    }

    #[test]
    fn exact_zeros_are_told_apart_from_a_quiet_room() {
        let mut converter = Converter::new(2, 48_000, silent_events());
        converter.feed(&[0.0f32; 960]);
        assert_eq!((converter.frames, converter.heard), (480, false));
        assert!(converter.first_audio.is_some());
        // The faintest noise of a real microphone is not a dead input.
        converter.feed(&[0.0f32, 0.000_03].repeat(480));
        assert_eq!((converter.frames, converter.heard), (960, true));
    }

    #[test]
    fn unsigned_silence_is_silence_too() {
        let mut converter = Converter::new(1, 48_000, silent_events());
        converter.feed(&[128u8; 480]);
        converter.feed(&[32_768u16; 480]);
        assert!(!converter.heard);
        converter.feed(&[130u8; 10]);
        assert!(converter.heard);
    }

    /// Every PCM format cpal hands over reaches the same 16 kHz chunks, where only four used to.
    #[test]
    fn every_pcm_format_is_heard() {
        fn peak_of<T: Sample>(make: impl Fn(f32) -> T) -> i16
        where
            f32: FromSample<T>,
        {
            let peak = Arc::new(Mutex::new(0i16));
            let seen = peak.clone();
            let events: AudioEvents = Arc::new(move |event| {
                if let AudioEvent::Chunk(chunk) = event {
                    let loudest = chunk.iter().map(|sample| sample.saturating_abs()).max().unwrap_or(0);
                    let mut peak = seen.lock().unwrap();
                    *peak = (*peak).max(loudest);
                }
            });
            let mut converter = Converter::new(1, 48_000, events);
            let input: Vec<T> = (0..48_000).map(|index| make(voice(index))).collect();
            converter.feed(&input);
            drop(converter);
            *peak.lock().unwrap()
        }
        let peaks = [
            peak_of(|value| value.to_sample::<i8>()),
            peak_of(|value| value.to_sample::<i16>()),
            peak_of(|value| value.to_sample::<I24>()),
            peak_of(|value| value.to_sample::<i32>()),
            peak_of(|value| value.to_sample::<i64>()),
            peak_of(|value| value.to_sample::<u8>()),
            peak_of(|value| value.to_sample::<u16>()),
            peak_of(|value| value.to_sample::<U24>()),
            peak_of(|value| value.to_sample::<u32>()),
            peak_of(|value| value.to_sample::<u64>()),
            peak_of(|value| value),
            peak_of(f64::from),
        ];
        for (index, peak) in peaks.into_iter().enumerate() {
            assert!(peak > 8_000, "format {index}: peak {peak}");
        }
    }

    fn offer(format: SampleFormat, channels: u16, min_rate: u32, max_rate: u32) -> Offer {
        Offer { format, channels, min_rate, max_rate }
    }

    #[test]
    fn without_a_default_a_sensible_configuration_is_chosen() {
        let offers = [
            offer(SampleFormat::I32, 2, 44_100, 192_000),
            offer(SampleFormat::F32, 4, 8_000, 96_000),
            offer(SampleFormat::F32, 1, 8_000, 96_000),
            offer(SampleFormat::DsdU8, 1, 48_000, 48_000),
        ];
        assert_eq!(best_offer(&offers), Some((offers[2], 48_000)), "float, 48 kHz, one channel");
        let offers = [offer(SampleFormat::U8, 2, 8_000, 22_050), offer(SampleFormat::I16, 1, 44_100, 44_100)];
        assert_eq!(best_offer(&offers), Some((offers[1], 44_100)), "the rate the device has");
        let only = offer(SampleFormat::U8, 1, 8_000, 22_050);
        assert_eq!(best_offer(&[only]), Some((only, 16_000)));
        assert_eq!(best_offer(&[offer(SampleFormat::DsdU32, 1, 48_000, 48_000)]), None, "no PCM, nothing to choose");
        assert_eq!(best_offer(&[]), None);
    }

    #[test]
    fn rates_come_from_inside_the_range() {
        assert_eq!(rate_within(&offer(SampleFormat::F32, 1, 8_000, 192_000)), 48_000);
        assert_eq!(rate_within(&offer(SampleFormat::F32, 1, 8_000, 32_000)), 16_000);
        assert_eq!(rate_within(&offer(SampleFormat::F32, 1, 88_200, 192_000)), 88_200);
        assert_eq!(rate_within(&offer(SampleFormat::F32, 1, 11_025, 11_025)), 11_025);
    }

    #[test]
    fn bluetooth_headsets_are_not_kept_open_between_dictations() {
        assert!(!keeps_warm("Headset (WH-1000XM4 Hands-Free AG Audio)"));
        assert!(!keeps_warm("AirPods Pro"));
        assert!(keeps_warm("Microphone Array (Realtek(R) Audio)"));
        assert!(keeps_warm("MacBook Pro Microphone"));
    }

    #[test]
    fn what_the_computer_plays_is_never_a_stand_in_microphone() {
        assert!(is_loopback("Stereo Mix (Realtek(R) Audio)"));
        assert!(is_loopback("BlackHole 2ch"));
        assert!(!is_loopback("Microphone (USB Audio Device)"));
    }

    #[test]
    fn a_probe_holds_its_audio_until_chosen_and_then_sends_it_in_order() {
        let heard: Arc<Mutex<Vec<i16>>> = Arc::default();
        let seen = heard.clone();
        let session: AudioEvents = Arc::new(move |event| {
            if let AudioEvent::Chunk(chunk) = event {
                seen.lock().unwrap().push(chunk[0]);
            }
        });
        let gate = Arc::new(Gate::default());
        let through = Gate::events(&gate, session.clone());
        through(AudioEvent::Chunk(vec![1; 4].into_boxed_slice()));
        through(AudioEvent::Failed(ErrorCode::MicNotFound));
        through(AudioEvent::Chunk(vec![2; 4].into_boxed_slice()));
        assert!(heard.lock().unwrap().is_empty(), "nothing reaches the dictation while it is judged");
        gate.open(&session);
        through(AudioEvent::Chunk(vec![3; 4].into_boxed_slice()));
        assert_eq!(*heard.lock().unwrap(), [1, 2, 3]);
    }

    #[test]
    fn a_probe_keeps_only_the_last_few_seconds() {
        let gate = Arc::new(Gate::default());
        let through = Gate::events(&gate, silent_events());
        for index in 0..PROBE_KEEP_CHUNKS + 5 {
            through(AudioEvent::Chunk(vec![index as i16; 4].into_boxed_slice()));
        }
        let held = gate.held.lock().unwrap();
        assert_eq!(held.len(), PROBE_KEEP_CHUNKS);
        assert_eq!(held.front().map(|chunk| chunk[0]), Some(5));
    }
}
