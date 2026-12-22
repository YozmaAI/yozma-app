//! Takes the other side of a call out of the microphone, for Kotib.
//!
//! Without headphones the speakers' sound comes back through the microphone, and "you" seem to say
//! everything "they" said. What went to the speakers is known exactly, so how the room changes it
//! can be learned from the two together (an adaptive filter, in blocks and by frequency), and the
//! result taken away. What is left is the person at the computer, also when both talk at once,
//! which simply muting the microphone would lose.
//!
//! It learns in the first seconds of sound, so a little of the other side stays there.

use std::f32::consts::PI;

/// 16 ms at 16 kHz.
const BLOCK: usize = 256;
const SIZE: usize = BLOCK * 2;
const BINS: usize = BLOCK + 1;
/// Blocks of the past the filter reaches: 192 ms, for the speakers' own delay and a room's echo.
const REACH: usize = 12;
/// The microphone is held back this much, in case the two channels are a little out of step: an
/// echo that seems to come before its sound could not be learned.
pub const ECHO_DELAY: usize = 800;
/// How fast it learns.
const STEP: f32 = 0.5;

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn times(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im, im: self.re * other.im + self.im * other.re }
    }

    fn plus(self, other: Self) -> Self {
        Self { re: self.re + other.re, im: self.im + other.im }
    }

    fn minus(self, other: Self) -> Self {
        Self { re: self.re - other.re, im: self.im - other.im }
    }

    fn turned_back(self) -> Self {
        Self { re: self.re, im: -self.im }
    }

    fn scaled(self, by: f32) -> Self {
        Self { re: self.re * by, im: self.im * by }
    }

    fn power(self) -> f32 {
        self.re * self.re + self.im * self.im
    }
}

type Spectrum = [Complex; BINS];

/// A Fourier transform of `SIZE` real samples.
struct Fourier {
    turns: Vec<Complex>,
}

impl Fourier {
    fn new() -> Self {
        let turns = (0..BLOCK).map(|index| -2.0 * PI * index as f32 / SIZE as f32);
        Self { turns: turns.map(|angle| Complex { re: angle.cos(), im: angle.sin() }).collect() }
    }

    fn run(&self, values: &mut [Complex; SIZE]) {
        let shift = usize::BITS - SIZE.trailing_zeros();
        for index in 0..SIZE {
            let other = index.reverse_bits() >> shift;
            if index < other {
                values.swap(index, other);
            }
        }
        let mut half = 1;
        while half < SIZE {
            for group in values.chunks_mut(half * 2) {
                let (low, high) = group.split_at_mut(half);
                for (index, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let turned = b.times(self.turns[index * (BLOCK / half)]);
                    *b = a.minus(turned);
                    *a = a.plus(turned);
                }
            }
            half *= 2;
        }
    }

    fn forward(&self, samples: impl Iterator<Item = f32>) -> Spectrum {
        let mut values = [Complex::default(); SIZE];
        for (value, sample) in values.iter_mut().zip(samples) {
            value.re = sample;
        }
        self.run(&mut values);
        std::array::from_fn(|bin| values[bin])
    }

    fn back(&self, spectrum: &Spectrum) -> [f32; SIZE] {
        // The inverse is the same transform on the conjugate, for a real result.
        let mut values: [Complex; SIZE] =
            std::array::from_fn(|bin| if bin < BINS { spectrum[bin].turned_back() } else { spectrum[SIZE - bin] });
        self.run(&mut values);
        values.map(|value| value.re / SIZE as f32)
    }
}

pub struct EchoCanceller {
    fourier: Fourier,
    /// What the room does to the sound, per block of delay.
    room: Vec<Spectrum>,
    /// The speakers' last `REACH` blocks, the newest first.
    played: Vec<Spectrum>,
    last_played: [f32; BLOCK],
    /// Average power of what is left, which is mostly the person.
    left: [f32; BINS],
    /// Average power of the microphone before and after, to see whether this helps.
    before: f32,
    after: f32,
    you: Vec<f32>,
    them: Vec<f32>,
}

impl Default for EchoCanceller {
    fn default() -> Self {
        Self {
            fourier: Fourier::new(),
            room: vec![[Complex::default(); BINS]; REACH],
            played: vec![[Complex::default(); BINS]; REACH],
            last_played: [0.0; BLOCK],
            left: [1e-6; BINS],
            before: 0.0,
            after: 0.0,
            you: vec![0.0; ECHO_DELAY],
            them: Vec::new(),
        }
    }
}

impl EchoCanceller {
    /// Audio of the same moment from both channels, 16 kHz, as it comes. Gives back the microphone
    /// without the speakers, `ECHO_DELAY` samples later than it went in, in whole blocks.
    pub fn push(&mut self, you: &[f32], them: &[f32]) -> Vec<f32> {
        self.you.extend_from_slice(you);
        self.them.extend_from_slice(them);
        let blocks = self.you.len().min(self.them.len()) / BLOCK;
        let you: Vec<f32> = self.you.drain(..blocks * BLOCK).collect();
        let them: Vec<f32> = self.them.drain(..blocks * BLOCK).collect();
        let mut out = Vec::with_capacity(you.len());
        for (you, them) in you.as_chunks::<BLOCK>().0.iter().zip(them.as_chunks::<BLOCK>().0) {
            out.extend(self.block(you, them));
        }
        out
    }

    fn block(&mut self, you: &[f32; BLOCK], them: &[f32; BLOCK]) -> [f32; BLOCK] {
        self.played.rotate_right(1);
        self.played[0] = self.fourier.forward(self.last_played.iter().chain(them).copied());
        self.last_played = *them;

        let mut echo = [Complex::default(); BINS];
        let (mut expected, mut played) = ([0.0f32; BINS], [0.0f32; BINS]);
        for (room, sound) in self.room.iter().zip(&self.played) {
            for bin in 0..BINS {
                let part = room[bin].times(sound[bin]);
                echo[bin] = echo[bin].plus(part);
                expected[bin] += part.power();
                played[bin] += sound[bin].power();
            }
        }
        let heard = self.fourier.back(&echo);
        let mut left: [f32; BLOCK] = std::array::from_fn(|index| you[index] - heard[BLOCK + index]);
        let power = |samples: &[f32; BLOCK]| samples.iter().map(|sample| sample * sample).sum::<f32>();
        // Over about a third of a second: a single block says little, least of all in a pause.
        self.before = 0.95 * self.before + 0.05 * power(you);
        self.after = 0.95 * self.after + 0.05 * power(&left);
        if self.after > 2.0 * self.before {
            // It makes things worse: the room changed, or it learned from the person. Start over softly.
            left = *you;
            self.after = self.before;
            self.room.iter_mut().flatten().for_each(|value| *value = value.scaled(0.5));
        }

        let error = self.fourier.forward(std::iter::repeat_n(0.0, BLOCK).chain(left));
        let step: [f32; BINS] = std::array::from_fn(|bin| {
            self.left[bin] = 0.9 * self.left[bin] + 0.1 * error[bin].power();
            // Much more left than the echo explains is the person talking: hardly learn from that.
            STEP * (expected[bin] / (self.left[bin] + 1e-9) + 0.05).min(1.0) / (played[bin] + 1e-2)
        });
        for (room, sound) in self.room.iter_mut().zip(&self.played) {
            let change: Spectrum = std::array::from_fn(|bin| sound[bin].turned_back().times(error[bin]).scaled(step[bin]));
            // Only what a filter this long can do, or its ends would wrap round.
            let change = self.fourier.back(&change);
            let change = self.fourier.forward(change[..BLOCK].iter().copied());
            room.iter_mut().zip(change).for_each(|(value, more)| *value = value.plus(more));
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise that comes and goes, as speech does. The same `seed` gives the same.
    fn voice(seed: u32, seconds: usize) -> Vec<f32> {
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
    fn room(sound: &[f32], delay: usize) -> Vec<f32> {
        let at = |index: usize, late: usize| index.checked_sub(late).map_or(0.0, |index| sound[index]);
        (0..sound.len()).map(|index| 0.5 * at(index, delay) - 0.2 * at(index, delay + 700)).collect()
    }

    fn cancel(you: &[f32], them: &[f32]) -> Vec<f32> {
        let mut canceller = EchoCanceller::default();
        you.chunks(1_600).zip(them.chunks(1_600)).flat_map(|(you, them)| canceller.push(you, them)).collect()
    }

    fn decibels(samples: &[f32]) -> f32 {
        10.0 * (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).log10()
    }

    #[test]
    fn the_transform_there_and_back_gives_the_same() {
        let fourier = Fourier::new();
        let samples = &voice(3, 1)[..SIZE];
        let back = fourier.back(&fourier.forward(samples.iter().copied()));
        assert!(samples.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn the_speakers_are_taken_out_of_the_microphone() {
        let them = voice(1, 12);
        // In step, a little late, and a little early.
        for delay in [0, 480] {
            let heard = room(&them, delay);
            let left = cancel(&heard, &them);
            let gone = decibels(&heard[8 * 16_000..]) - decibels(&left[8 * 16_000..]);
            assert!(gone > 15.0, "only {gone:.1} dB at a delay of {delay}");
        }
    }

    #[test]
    fn a_person_talking_over_the_speakers_is_kept() {
        let (them, person) = (voice(1, 14), voice(2, 14));
        let heard: Vec<f32> = room(&them, 480).iter().zip(&person).map(|(echo, voice)| echo + voice).collect();
        let left = cancel(&heard, &them);
        let from = 8 * 16_000;
        let wrong: Vec<f32> = left[from + ECHO_DELAY..].iter().zip(&person[from..]).map(|(a, b)| a - b).collect();
        let clear = decibels(&person[from..]) - decibels(&wrong);
        assert!(clear > 8.0, "the person is only {clear:.1} dB above what is wrong");
    }

    #[test]
    fn with_nothing_playing_the_microphone_passes_untouched() {
        let person = voice(2, 3);
        let left = cancel(&person, &vec![0.0; person.len()]);
        assert!(left[ECHO_DELAY..].iter().zip(&person).all(|(a, b)| (a - b).abs() < 1e-6));
    }
}
