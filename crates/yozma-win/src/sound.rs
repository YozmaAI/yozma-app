//! The start and stop sounds, made here: no file to ship, nothing to license, and they stay the
//! same on every machine. Quiet on purpose, since a microphone is open nearby.

use std::sync::OnceLock;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
use windows::core::PCWSTR;

const SAMPLE_RATE: u32 = 22_050;
const LEVEL: f32 = 0.12;
const LOW_HZ: f32 = 659.25;
const HIGH_HZ: f32 = 880.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Rising: it has started to listen.
    Start,
    /// Falling: it has stopped.
    Stop,
}

fn samples(from_hz: f32, to_hz: f32, millis: u32) -> Vec<i16> {
    let count = (SAMPLE_RATE * millis / 1000) as usize;
    let mut phase = 0.0_f32;
    (0..count)
        .map(|index| {
            let progress = index as f32 / count as f32;
            phase += std::f32::consts::TAU * (from_hz + (to_hz - from_hz) * progress) / SAMPLE_RATE as f32;
            // Raised cosine: starting or ending at full level would be heard as a click.
            let envelope = 0.5 - 0.5 * (std::f32::consts::TAU * progress).cos();
            (phase.sin() * envelope * LEVEL * f32::from(i16::MAX)) as i16
        })
        .collect()
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

fn bytes_of(sound: Sound) -> &'static [u8] {
    static START: OnceLock<Vec<u8>> = OnceLock::new();
    static STOP: OnceLock<Vec<u8>> = OnceLock::new();
    match sound {
        Sound::Start => START.get_or_init(|| wav(&samples(LOW_HZ, HIGH_HZ, 110))),
        Sound::Stop => STOP.get_or_init(|| wav(&samples(HIGH_HZ, LOW_HZ, 90))),
    }
}

/// Returns at once. Opening the sound device can be slow, and nobody may wait for that.
pub fn play(sound: Sound) {
    // A sound that cannot play is no reason to disturb a dictation, so failures go unnoticed.
    let _ = std::thread::Builder::new().name("yozma-cue".into()).spawn(move || {
        let bytes = bytes_of(sound);
        // SAFETY: `bytes` is a complete WAV image in a static, alive for the whole synchronous call.
        unsafe {
            let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT | SND_SYNC);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(bytes: &[u8]) -> Vec<i16> {
        bytes[44..].as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
    }

    fn crossings(samples: &[i16]) -> usize {
        samples.windows(2).filter(|pair| (pair[0] < 0) != (pair[1] < 0)).count()
    }

    #[test]
    fn the_wav_header_describes_the_samples() {
        let bytes = bytes_of(Sound::Start);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len() - 8);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), SAMPLE_RATE);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize, bytes.len() - 44);
    }

    #[test]
    fn it_is_quiet_and_short_so_it_barely_reaches_the_open_microphone() {
        for (sound, longest_ms) in [(Sound::Start, 120), (Sound::Stop, 100)] {
            let samples = pcm(bytes_of(sound));
            let limit = (LEVEL * f32::from(i16::MAX)) as i32 + 1;
            assert!(samples.iter().all(|sample| i32::from(*sample).abs() <= limit), "{sound:?} is too loud");
            assert!(samples.len() as u32 * 1000 / SAMPLE_RATE <= longest_ms, "{sound:?} is too long");
        }
    }

    #[test]
    fn it_fades_in_and_out_so_it_does_not_click() {
        for sound in [Sound::Start, Sound::Stop] {
            let samples = pcm(bytes_of(sound));
            let edge = (LEVEL * f32::from(i16::MAX) * 0.05) as i32;
            assert!(i32::from(samples[0]).abs() <= edge, "{sound:?} starts abruptly");
            assert!(i32::from(*samples.last().unwrap()).abs() <= edge, "{sound:?} ends abruptly");
        }
    }

    #[test]
    fn start_rises_and_stop_falls() {
        let start = pcm(bytes_of(Sound::Start));
        let stop = pcm(bytes_of(Sound::Stop));
        let (early, late) = start.split_at(start.len() / 2);
        assert!(crossings(late) > crossings(early));
        let (early, late) = stop.split_at(stop.len() / 2);
        assert!(crossings(early) > crossings(late));
    }
}
