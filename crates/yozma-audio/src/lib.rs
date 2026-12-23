//! Where audio comes from. Both sources hand the engine 16 kHz mono chunks and write nothing
//! to disk; the WAV source exists so a whole dictation can be exercised without speaking.

pub mod echo;
#[cfg(target_os = "macos")]
mod mac_permission;
pub mod meeting;
mod mic;
mod system;
mod wav;

pub use mic::{MicChoice, MicPermission, MicSource, input_device_names, mic_permission, privacy_block};
pub use system::{InStep, SystemSound, SystemSoundError};
pub use wav::{WavError, WavSource, decode_wav};
pub use yozma_core::resample::Resampler;

use yozma_core::audio::{CHUNK_SAMPLES, wipe_samples};

/// The very device that is the default now, rather than "the default, whichever it is".
///
/// Windows opens the latter through its shared helper threads, and fails with "cannot change thread
/// mode" whenever one of them was set up differently by something else in the process, as happens
/// once the Hub's window has been open. A device asked for by its id is opened directly. It does
/// not follow a change of the default, so whoever uses it has to look.
pub(crate) fn exactly(device: cpal::Device) -> cpal::Device {
    use cpal::traits::{DeviceTrait, HostTrait};
    device.id().ok().and_then(|id| cpal::default_host().device_by_id(&id)).unwrap_or(device)
}

/// Collects resampled audio into the 100 ms pieces the rest of the app works with.
pub(crate) struct Chunker {
    pending: Vec<i16>,
}

impl Chunker {
    pub(crate) fn new() -> Self {
        Self { pending: Vec::with_capacity(CHUNK_SAMPLES) }
    }

    pub(crate) fn push(&mut self, samples: &[f32], mut emit: impl FnMut(Box<[i16]>)) {
        for &sample in samples {
            self.pending.push((sample * f32::from(i16::MAX)).clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16);
            if self.pending.len() == CHUNK_SAMPLES {
                emit(self.pending.as_slice().into());
                wipe_samples(&mut self.pending);
                self.pending.clear();
            }
        }
    }
}

impl Drop for Chunker {
    fn drop(&mut self) {
        wipe_samples(&mut self.pending);
    }
}
