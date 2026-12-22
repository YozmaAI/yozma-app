//! Hears a meeting while it goes on: the two channels in, what each side said out.
//!
//! The speakers' sound is taken out of the microphone first, then each side is cut where it
//! pauses, and each piece goes to the recogniser once. No model here, so all of it can be tested.

use crate::echo::{ECHO_DELAY, EchoCanceller};
use crate::sentences::{Piece, Sentences};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The person at this computer.
    You,
    /// Whoever comes out of its speakers.
    Them,
}

#[derive(Default)]
pub struct Ear {
    echo: EchoCanceller,
    you: Sentences,
    them: Sentences,
    waiting_you: Vec<f32>,
    waiting_them: Vec<f32>,
}

fn samples(audio: &[i16]) -> impl Iterator<Item = f32> {
    audio.iter().map(|&sample| f32::from(sample) / 32_768.0)
}

impl Ear {
    pub fn you(&mut self, audio: &[i16]) {
        self.waiting_you.extend(samples(audio));
    }

    pub fn them(&mut self, audio: &[i16]) {
        self.waiting_them.extend(samples(audio));
    }

    /// Whatever both channels have by now. The pieces that ended, in the order they began.
    pub fn pieces(&mut self) -> Vec<(Side, Piece)> {
        let both = self.waiting_you.len().min(self.waiting_them.len());
        let you: Vec<f32> = self.waiting_you.drain(..both).collect();
        let them: Vec<f32> = self.waiting_them.drain(..both).collect();
        let clean = self.echo.push(&you, &them);
        in_order(self.you.push(&clean), self.them.push(&them))
    }

    /// The end of the meeting: what was still being said, too.
    pub fn finish(&mut self) -> Vec<(Side, Piece)> {
        let longest = self.waiting_you.len().max(self.waiting_them.len());
        self.waiting_you.resize(longest, 0.0);
        self.waiting_them.resize(longest, 0.0);
        let mut pieces = self.pieces();
        // The microphone's last moments are still inside the echo canceller.
        let rest = self.echo.push(&[0.0; 2 * ECHO_DELAY], &[0.0; 2 * ECHO_DELAY]);
        let mut you = self.you.push(&rest);
        you.extend(self.you.finish());
        pieces.extend(in_order(you, self.them.finish().into_iter().collect()));
        pieces
    }
}

fn in_order(you: Vec<Piece>, them: Vec<Piece>) -> Vec<(Side, Piece)> {
    // The echo canceller holds the microphone back; its pieces began that much earlier.
    let you = you.into_iter().map(|piece| (Side::You, Piece { start: piece.start.saturating_sub(ECHO_DELAY), ..piece }));
    let mut pieces: Vec<(Side, Piece)> = you.chain(them.into_iter().map(|piece| (Side::Them, piece))).collect();
    pieces.sort_by_key(|(_, piece)| piece.start);
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise in bursts, as speech is, from second `from` to `to` of `long`.
    fn speech(seed: u32, from: usize, to: usize, long: usize) -> Vec<i16> {
        let mut state = seed;
        (0..long * 16_000)
            .map(|index| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let on = (from * 16_000..to * 16_000).contains(&index) && index % 9_600 < 7_000;
                if on { ((state >> 16) as i32 - 32_768) as i16 / 6 } else { 0 }
            })
            .collect()
    }

    fn hear(you: &[i16], them: &[i16]) -> Vec<(Side, f32, f32)> {
        let mut ear = Ear::default();
        let mut pieces = Vec::new();
        // The microphone's audio arrives in other pieces, and later.
        for (index, chunk) in them.chunks(1_600).enumerate() {
            ear.them(chunk);
            if index % 3 == 2 {
                ear.you(&you[(index - 2) * 1_600..((index + 1) * 1_600).min(you.len())]);
            }
            pieces.extend(ear.pieces());
        }
        ear.you(&you[them.len().div_ceil(1_600) / 3 * 4_800..]);
        pieces.extend(ear.finish());
        let seconds = |samples: usize| samples as f32 / 16_000.0;
        pieces.into_iter().map(|(side, piece)| (side, seconds(piece.start), seconds(piece.audio.len()))).collect()
    }

    #[test]
    fn each_side_is_heard_at_its_own_time() {
        let heard = hear(&speech(1, 6, 8, 12), &speech(2, 2, 4, 12));
        assert_eq!(heard.iter().map(|(side, ..)| *side).collect::<Vec<_>>(), [Side::Them, Side::You]);
        assert!((heard[0].1 - 1.7).abs() < 0.15 && (heard[1].1 - 5.7).abs() < 0.15, "{heard:?}");
    }

    #[test]
    fn what_is_said_up_to_the_very_end_is_kept() {
        let heard = hear(&speech(1, 3, 5, 5), &speech(2, 0, 0, 5));
        assert_eq!(heard.len(), 1);
        assert!(heard[0].1 + heard[0].2 >= 4.9, "{heard:?}");
    }

    #[test]
    fn without_headphones_the_others_are_not_heard_twice() {
        let them = speech(2, 1, 28, 30);
        let you: Vec<i16> = (0..them.len()).map(|index| if index < 400 { 0 } else { them[index - 400] / 3 }).collect();
        let heard = hear(&you, &them);
        let late = |side: Side| heard.iter().filter(|(who, start, _)| *who == side && *start > 8.0).count();
        assert!(late(Side::Them) >= 1);
        assert_eq!(late(Side::You), 0, "{heard:?}");
    }
}
