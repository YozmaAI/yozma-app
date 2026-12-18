//! Feeds a WAV file through the app at speaking pace, as if someone were saying it into a
//! microphone. For testing without speaking aloud; never selected in normal use.

use crate::{Chunker, Resampler};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use yozma_core::ErrorCode;
use yozma_core::audio::{CHUNK_SAMPLES, SAMPLE_RATE};
use yozma_core::ports::{AudioCapture, AudioEvent, AudioEvents, AudioSource};

#[derive(Debug, PartialEq, Eq)]
pub enum WavError {
    NotWav,
    Unsupported(String),
}

impl std::fmt::Display for WavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotWav => write!(f, "not a RIFF/WAVE file"),
            Self::Unsupported(what) => write!(f, "unsupported WAV: {what}"),
        }
    }
}

impl std::error::Error for WavError {}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Decodes a WAV file to 16 kHz mono in the 100 ms chunks the microphone would produce.
pub fn decode_wav(bytes: &[u8]) -> Result<Vec<Box<[i16]>>, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotWav);
    }

    let mut format = None;
    let mut data = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32_at(bytes, at + 4) as usize;
        let body = at + 8;
        let end = (body + size).min(bytes.len());
        match &bytes[at..at + 4] {
            b"fmt " if end - body >= 16 => {
                let mut tag = u16_at(bytes, body);
                // WAVE_FORMAT_EXTENSIBLE keeps the real format at the start of its sub-format GUID.
                if tag == 0xFFFE && end - body >= 26 {
                    tag = u16_at(bytes, body + 24);
                }
                format = Some((tag, u16_at(bytes, body + 2), u32_at(bytes, body + 4), u16_at(bytes, body + 14)));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        // Chunks are padded to an even length.
        at = body + size + (size & 1);
    }

    let (tag, channels, rate, bits) = format.ok_or(WavError::NotWav)?;
    let data = data.ok_or(WavError::NotWav)?;
    if channels == 0 || rate == 0 {
        return Err(WavError::Unsupported("zero channels or rate".into()));
    }
    let samples: Vec<f32> = match (tag, bits) {
        (1, 16) => data.as_chunks::<2>().0.iter().map(|bytes| f32::from(i16::from_le_bytes(*bytes)) / 32768.0).collect(),
        (3, 32) => data.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect(),
        _ => return Err(WavError::Unsupported(format!("format {tag} with {bits} bits"))),
    };
    let mono: Vec<f32> = samples.chunks_exact(usize::from(channels)).map(|frame| frame.iter().sum::<f32>() / f32::from(channels)).collect();

    let mut resampler = Resampler::new(rate, SAMPLE_RATE);
    let mut converted = Vec::with_capacity(mono.len());
    resampler.process(&mono, &mut converted);
    // The filter holds back a few samples; push them through so the file's end is not cut.
    resampler.process(&vec![0.0; rate as usize / 100], &mut converted);

    let mut chunks = Vec::with_capacity(converted.len() / CHUNK_SAMPLES + 1);
    let mut chunker = Chunker::new();
    chunker.push(&converted, |chunk| chunks.push(chunk));
    let remainder = converted.len() % CHUNK_SAMPLES;
    if remainder > 0 {
        // Complete the last piece with silence rather than dropping the end of the clip.
        chunker.push(&vec![0.0; CHUNK_SAMPLES - remainder], |chunk| chunks.push(chunk));
    }
    Ok(chunks)
}

/// Plays its clips in turn, one per dictation, starting over after the last.
pub struct WavSource {
    paths: Vec<PathBuf>,
    next: usize,
}

impl WavSource {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        assert!(!paths.is_empty(), "a WAV source needs at least one clip");
        Self { paths, next: 0 }
    }
}

struct WavCapture {
    running: Arc<AtomicBool>,
}

impl AudioCapture for WavCapture {}

impl Drop for WavCapture {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

impl AudioSource for WavSource {
    fn start(&mut self, events: AudioEvents) -> Box<dyn AudioCapture> {
        let running = Arc::new(AtomicBool::new(true));
        let still_running = running.clone();
        let path = self.paths[self.next % self.paths.len()].clone();
        self.next += 1;
        std::thread::Builder::new()
            .name("yozma-wav".into())
            .spawn(move || {
                let chunks = match std::fs::read(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| decode_wav(&bytes).map_err(|error| error.to_string()))
                {
                    Ok(chunks) => chunks,
                    Err(error) => {
                        log::error!("cannot use test audio {}: {error}", path.display());
                        events(AudioEvent::Failed(ErrorCode::MicNotFound));
                        return;
                    }
                };
                events(AudioEvent::Opened);
                let started = Instant::now();
                let chunk_time = Duration::from_millis((CHUNK_SAMPLES as u64 * 1_000) / u64::from(SAMPLE_RATE));
                for (index, chunk) in chunks.into_iter().enumerate() {
                    if !still_running.load(Ordering::SeqCst) {
                        return;
                    }
                    // Paced from the start time so small sleep errors do not add up.
                    let due = started + chunk_time * (index as u32 + 1);
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                    events(AudioEvent::Chunk(chunk));
                }
            })
            .expect("spawning the WAV thread");
        Box::new(WavCapture { running })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits) / 8).to_le_bytes());
        out.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    fn total_samples(chunks: &[Box<[i16]>]) -> usize {
        chunks.iter().map(|chunk| chunk.len()).sum()
    }

    #[test]
    fn a_16_khz_clip_keeps_its_length_and_values() {
        let samples: Vec<u8> = (0..16_000i16).flat_map(|_| 1_000i16.to_le_bytes()).collect();
        let chunks = decode_wav(&wav(1, 1, 16_000, 16, &samples)).unwrap();
        assert!(chunks.iter().all(|chunk| chunk.len() == CHUNK_SAMPLES));
        assert!((total_samples(&chunks) as i64 - 16_160).abs() <= CHUNK_SAMPLES as i64);
        assert!((i32::from(chunks[0][10]) - 1_000).abs() <= 1);
    }

    #[test]
    fn stereo_is_mixed_down_and_rates_are_converted() {
        let frames: Vec<u8> = (0..48_000).flat_map(|_| [2_000i16.to_le_bytes(), 0i16.to_le_bytes()].concat()).collect();
        let chunks = decode_wav(&wav(1, 2, 48_000, 16, &frames)).unwrap();
        assert!((total_samples(&chunks) as i64 - 16_160).abs() <= CHUNK_SAMPLES as i64);
        assert!((i32::from(chunks[3][800]) - 1_000).abs() <= 5, "got {}", chunks[3][800]);
    }

    #[test]
    fn extra_chunks_before_the_audio_are_skipped() {
        let mut bytes = wav(1, 1, 16_000, 16, &[0, 0]);
        let data_at = bytes.windows(4).position(|window| window == b"data").unwrap();
        let mut list = b"LIST".to_vec();
        list.extend_from_slice(&3u32.to_le_bytes());
        list.extend_from_slice(b"abc\0");
        bytes.splice(data_at..data_at, list);
        assert!(decode_wav(&bytes).is_ok());
    }

    #[test]
    fn other_files_are_refused() {
        assert_eq!(decode_wav(b"not audio at all"), Err(WavError::NotWav));
        assert!(matches!(decode_wav(&wav(1, 1, 16_000, 8, &[0])), Err(WavError::Unsupported(_))));
    }
}
