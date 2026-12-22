//! Takes the other side of a call out of the microphone, for Kotib.
//!
//! Without headphones the speakers' sound comes back through the microphone, and "you" seem to say
//! what "they" said. This is WebRTC's echo canceller, the one browsers and call apps use, in its
//! Rust port (sonora-aec3): it finds by itself how late the echo comes, learns the room, and tells
//! the person from what is left of the speakers.
//!
//! It gives two versions of the microphone. `sure` has everything that may be echo taken out, words
//! of the person's too when both talk at once: good for telling whether the person spoke.
//! `gentle` has only the learned echo taken out: good for reading what the person said.

use sonora_aec3::block::Block;
use sonora_aec3::block_processor::BlockProcessor;
use sonora_aec3::common::BLOCK_SIZE;
use sonora_aec3::config::EchoCanceller3Config;
use yozma_core::audio::SAMPLE_RATE;

/// The microphone is held back this much (100 ms), in case the two channels are a little out of
/// step: an echo that seems to come before its sound could not be found.
pub const HELD_BACK: usize = 1_600;
/// How far apart echo and sound may be: about 1 s, where a call app needs half that. Wireless
/// speakers are slow, and here the two are captured apart.
const DELAY_FILTERS: usize = 10;
/// The canceller works in 16-bit units.
const UNIT: f32 = 32_768.0;
/// The microphone is overloaded, and what it gives is no longer a mix of voice and echo.
const OVERLOADED: f32 = 0.98;

/// The microphone, cleaned both ways. Always the same length.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cleaned {
    pub sure: Vec<f32>,
    pub gentle: Vec<f32>,
}

pub struct EchoCanceller {
    canceller: BlockProcessor,
    played: Block,
    heard: Block,
    learned: Block,
    you: Vec<f32>,
    them: Vec<f32>,
}

impl Default for EchoCanceller {
    fn default() -> Self {
        let mut config = EchoCanceller3Config::default();
        config.delay.num_filters = DELAY_FILTERS;
        config.filter.export_linear_aec_output = true;
        let block = || Block::new(1, 1);
        Self {
            canceller: BlockProcessor::new(&config, SAMPLE_RATE as usize, 1, 1),
            played: block(),
            heard: block(),
            learned: block(),
            you: vec![0.0; HELD_BACK],
            them: Vec::new(),
        }
    }
}

fn put(block: &mut Block, samples: &[f32]) {
    block.view_mut(0, 0).iter_mut().zip(samples).for_each(|(to, sample)| *to = sample * UNIT);
}

impl EchoCanceller {
    /// Audio of the same moment from both channels, 16 kHz, as it comes. The microphone comes back
    /// `HELD_BACK` samples later than it went in, in whole blocks.
    pub fn push(&mut self, you: &[f32], them: &[f32]) -> Cleaned {
        self.you.extend_from_slice(you);
        self.them.extend_from_slice(them);
        let ready = self.you.len().min(self.them.len()) / BLOCK_SIZE * BLOCK_SIZE;
        let you: Vec<f32> = self.you.drain(..ready).collect();
        let them: Vec<f32> = self.them.drain(..ready).collect();
        let mut cleaned = Cleaned { sure: Vec::with_capacity(ready), gentle: Vec::with_capacity(ready) };
        for (you, them) in you.as_chunks::<BLOCK_SIZE>().0.iter().zip(them.as_chunks::<BLOCK_SIZE>().0) {
            put(&mut self.played, them);
            put(&mut self.heard, you);
            let overloaded = you.iter().any(|sample| sample.abs() > OVERLOADED);
            self.canceller.buffer_render(&self.played);
            self.canceller.process_capture(false, overloaded, Some(&mut self.learned), &mut self.heard);
            cleaned.sure.extend(self.heard.view(0, 0).iter().map(|sample| sample / UNIT));
            cleaned.gentle.extend(self.learned.view(0, 0).iter().map(|sample| sample / UNIT));
        }
        cleaned
    }

    /// How late the echo comes, in ms, and how much of it is taken out, in dB. For the log.
    pub fn report(&self) -> (i32, f64) {
        let metrics = self.canceller.get_metrics();
        (metrics.delay_ms - (HELD_BACK / 16) as i32, metrics.echo_return_loss_enhancement)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Noise that comes and goes, as speech does. The same `seed` gives the same.
    pub(crate) fn voice(seed: u32, seconds: usize) -> Vec<f32> {
        let (mut state, mut last) = (seed, 0.0f32);
        (0..seconds * 16_000)
            .map(|index| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                last = 0.7 * last + 0.3 * (state as f32 / u32::MAX as f32 - 0.5);
                last * (index as f32 / 3_000.0 + seed as f32).sin().max(0.0)
            })
            .collect()
    }

    /// Speakers to microphone: later, softer, and off one wall.
    pub(crate) fn room(sound: &[f32], delay: usize) -> Vec<f32> {
        let at = |index: usize, late: usize| index.checked_sub(late).map_or(0.0, |index| sound[index]);
        (0..sound.len()).map(|index| 0.5 * at(index, delay) - 0.2 * at(index, delay + 700)).collect()
    }

    fn cancel(you: &[f32], them: &[f32]) -> Cleaned {
        let mut canceller = EchoCanceller::default();
        let mut all = Cleaned::default();
        for (you, them) in you.chunks(1_600).zip(them.chunks(1_600)) {
            let cleaned = canceller.push(you, them);
            all.sure.extend(cleaned.sure);
            all.gentle.extend(cleaned.gentle);
        }
        all
    }

    fn decibels(samples: &[f32]) -> f32 {
        10.0 * (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32 + 1e-12).log10()
    }

    #[test]
    fn the_speakers_are_taken_out_however_late_they_come() {
        let them = voice(1, 14);
        // In step, a little late, and as late as wireless speakers.
        for delay in [0, 480, 8_000] {
            let heard = room(&them, delay);
            let left = cancel(&heard, &them);
            let from = 9 * 16_000;
            let gone = decibels(&heard[from..]) - decibels(&left.sure[from..]);
            assert!(gone > 20.0, "only {gone:.1} dB at a delay of {delay}");
        }
    }

    #[test]
    fn with_nothing_playing_the_person_passes_whole() {
        let person = voice(2, 6);
        let left = cancel(&person, &vec![0.0; person.len()]);
        for version in [&left.sure, &left.gentle] {
            let lost = decibels(&person[..person.len() - HELD_BACK]) - decibels(&version[HELD_BACK..]);
            assert!(lost.abs() < 1.0, "{lost:.1} dB lost");
        }
    }
}
