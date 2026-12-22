//! Cuts one side of a meeting into stretches of speech, for Kotib.
//!
//! A dictation is heard word by word while it is spoken, which runs the model all the time, in
//! silence too. A meeting has two channels, each quiet most of the time, and nobody needs its words
//! the instant they are said. So the audio is cut where the speaker pauses, and each piece is
//! heard once, by the careful pass. Silence costs nothing.
//!
//! Loudness alone decides here, roughly: the recogniser's own voice detector looks at each piece
//! again and leaves out what is not speech.

use std::collections::VecDeque;

/// 100 ms at 16 kHz: how audio travels in the app.
const STEP: usize = 1_600;
/// A pause this long ends a piece.
const PAUSE_STEPS: usize = 8;
/// Kept from before the first loud step: a word's soft beginning.
const LEAD_STEPS: usize = 3;
/// The recogniser hears at most 20 s at a time, so there is no use in longer pieces.
const MOST_STEPS: usize = 200;
/// Where a piece that got too long may be cut: its quietest place in the last 5 s.
const CUT_WITHIN_STEPS: usize = 50;
/// Fewer loud steps than this are a click or a knock.
const LEAST_LOUD_STEPS: usize = 2;
/// About -56 dB. Anything softer is silence however quiet the room.
const SOFTEST: f32 = 0.001_5;
/// Speech stands this far above the room's own noise.
const ABOVE_NOISE: f32 = 2.5;
/// The room's noise is the quietest step of the last 5 s: people breathe more often than that. Until
/// that much has been heard, everything above `SOFTEST` counts as speech, so nothing is missed.
const NOISE_STEPS: usize = 50;

/// What a piece turned out to say. Times are seconds from the start of its audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub start: f32,
    pub text: String,
    /// When each word began and ended.
    pub words: Vec<(f32, f32)>,
}

/// A stretch of speech, and where in the meeting it began.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// In samples at 16 kHz.
    pub start: usize,
    pub audio: Vec<f32>,
}

#[derive(Default)]
pub struct Sentences {
    /// Audio not yet given out, whole steps, and how loud each is.
    held: Vec<f32>,
    levels: Vec<f32>,
    /// Samples given out or left behind so far: where `held` starts.
    start: usize,
    /// What is left of a push that was not a whole number of steps.
    rest: Vec<f32>,
    /// The last `NOISE_STEPS` levels, given out or not.
    recent: VecDeque<f32>,
    loud: usize,
    quiet_for: usize,
}

impl Sentences {
    /// Takes audio of any length; gives back each piece whose end it brought.
    pub fn push(&mut self, audio: &[f32]) -> Vec<Piece> {
        self.rest.extend_from_slice(audio);
        let whole = self.rest.len() / STEP * STEP;
        let steps: Vec<f32> = self.rest.drain(..whole).collect();
        steps.as_chunks::<STEP>().0.iter().filter_map(|step| self.step(step)).collect()
    }

    /// The end of the meeting: whatever was still being said.
    pub fn finish(&mut self) -> Option<Piece> {
        let rest = std::mem::take(&mut self.rest);
        self.held.extend_from_slice(&rest);
        let all = self.held.len();
        self.give(all, self.levels.len())
    }

    /// Everything before this sample is given out or left behind.
    pub fn held_from(&self) -> usize {
        self.start
    }

    fn step(&mut self, step: &[f32]) -> Option<Piece> {
        let level = (step.iter().map(|sample| sample * sample).sum::<f32>() / STEP as f32).sqrt();
        if self.recent.len() == NOISE_STEPS {
            self.recent.pop_front();
        }
        self.recent.push_back(level);
        let noise = if self.recent.len() < NOISE_STEPS { 0.0 } else { self.recent.iter().copied().fold(f32::MAX, f32::min) };
        let loud = level > SOFTEST.max(noise * ABOVE_NOISE);
        self.held.extend_from_slice(step);
        self.levels.push(level);
        if loud {
            self.loud += 1;
            self.quiet_for = 0;
        } else {
            self.quiet_for += 1;
        }

        if self.loud == 0 {
            let extra = self.levels.len().saturating_sub(LEAD_STEPS);
            self.leave(extra);
            return None;
        }
        if self.quiet_for >= PAUSE_STEPS {
            return self.give(self.held.len(), self.levels.len());
        }
        if self.levels.len() >= MOST_STEPS {
            let from = self.levels.len() - CUT_WITHIN_STEPS;
            let quietest = (from..self.levels.len()).min_by(|&a, &b| self.levels[a].total_cmp(&self.levels[b])).unwrap_or(from);
            // The speaker goes on, so what follows the cut is the start of the next piece.
            let piece = self.give((quietest + 1) * STEP, quietest + 1);
            self.loud = self.levels.len().min(LEAST_LOUD_STEPS);
            return piece;
        }
        None
    }

    fn leave(&mut self, steps: usize) {
        self.held.drain(..steps * STEP);
        self.levels.drain(..steps);
        self.start += steps * STEP;
    }

    fn give(&mut self, samples: usize, steps: usize) -> Option<Piece> {
        let piece = Piece { start: self.start, audio: self.held.drain(..samples).collect() };
        self.levels.drain(..steps);
        self.start += samples;
        self.quiet_for = 0;
        (std::mem::take(&mut self.loud) >= LEAST_LOUD_STEPS).then_some(piece)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seconds` of a steady tone this loud.
    fn sound(level: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize).map(|index| (index as f32 * 0.2).sin() * level).collect()
    }

    /// Someone talking without a real pause: 0.2 s softer in every 0.6 s.
    fn talk(seconds: f32) -> Vec<f32> {
        let mut said = sound(0.2, seconds);
        said.iter_mut().enumerate().filter(|(index, _)| index % 9_600 >= 6_400).for_each(|(_, sample)| *sample *= 0.1);
        said
    }

    fn cut(parts: &[Vec<f32>]) -> Vec<Piece> {
        let mut sentences = Sentences::default();
        // Not whole steps, as a device may deliver.
        let mut pieces: Vec<Piece> = parts.concat().chunks(700).flat_map(|audio| sentences.push(audio)).collect();
        pieces.extend(sentences.finish());
        pieces
    }

    fn seconds(samples: usize) -> f32 {
        samples as f32 / 16_000.0
    }

    #[test]
    fn a_pause_ends_a_piece_and_each_knows_when_it_began() {
        let pieces = cut(&[sound(0.0, 5.0), sound(0.2, 2.0), sound(0.0, 3.0), sound(0.2, 1.0), sound(0.0, 2.0)]);
        assert_eq!(pieces.len(), 2);
        assert!((seconds(pieces[0].start) - 4.7).abs() < 0.11, "{}", seconds(pieces[0].start));
        assert!((seconds(pieces[1].start) - 9.7).abs() < 0.11, "{}", seconds(pieces[1].start));
        assert!((seconds(pieces[0].audio.len()) - 3.1).abs() < 0.21);
    }

    #[test]
    fn silence_and_a_knock_give_nothing() {
        assert_eq!(cut(&[sound(0.0, 30.0), sound(0.5, 0.1), sound(0.0, 5.0)]), []);
    }

    #[test]
    fn a_short_pause_inside_a_sentence_does_not_cut_it() {
        assert_eq!(cut(&[sound(0.2, 2.0), sound(0.0, 0.5), sound(0.2, 2.0), sound(0.0, 1.0)]).len(), 1);
    }

    #[test]
    fn speech_is_told_from_a_noisy_room() {
        let pieces = cut(&[sound(0.01, 10.0), talk(2.0), sound(0.01, 5.0), talk(2.0), sound(0.01, 2.0)]);
        let long: Vec<&Piece> = pieces.iter().filter(|piece| piece.audio.iter().any(|sample| *sample > 0.1)).collect();
        assert_eq!(long.len(), 2);
        assert!(long.iter().all(|piece| seconds(piece.audio.len()) < 4.0));
    }

    #[test]
    fn someone_who_does_not_stop_is_cut_and_nothing_is_lost() {
        let said = talk(47.0);
        let pieces = cut(std::slice::from_ref(&said));
        assert!(pieces.len() >= 3);
        assert!(pieces.iter().all(|piece| piece.audio.len() <= MOST_STEPS * STEP));
        let whole: Vec<f32> = pieces.iter().flat_map(|piece| piece.audio.clone()).collect();
        assert_eq!(whole, said);
        assert!(pieces.windows(2).all(|pair| pair[0].start + pair[0].audio.len() == pair[1].start));
    }
}
