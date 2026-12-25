//! Hears a meeting while it goes on: the two channels in, stretches of speech of each side out.
//!
//! The speakers' sound is taken out of the microphone first, then each side is cut where it
//! pauses, and each piece goes to the recogniser. No model here, so all of it can be tested.

use crate::echo::{Cleaned, EchoCanceller, HELD_BACK};
use yozma_core::sentences::Sentences;

/// Softer than this, about -56 dB, the speakers are silent.
const SILENT: f32 = 0.001_5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The person at this computer.
    You,
    /// Whoever comes out of its speakers.
    Them,
}

/// Something one side said, not yet turned into text.
#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub side: Side,
    /// In samples from the start of the meeting.
    pub start: usize,
    pub audio: Vec<f32>,
    /// The person, while the speakers were playing: some of `audio` may be what they played. Only
    /// what can be heard here as well was said by the person.
    pub sure: Option<Vec<f32>>,
}

#[derive(Default)]
pub struct Ear {
    echo: EchoCanceller,
    you: Sentences,
    them: Sentences,
    waiting_you: Vec<f32>,
    waiting_them: Vec<f32>,
    /// The microphone cleaned gently, and what was played meanwhile, from `kept_from` on: as far
    /// back as a piece of the person's may still begin.
    gentle: Vec<f32>,
    played: Vec<f32>,
    kept_from: usize,
}

fn samples(audio: &[i16]) -> impl Iterator<Item = f32> {
    audio.iter().map(|&sample| f32::from(sample) / 32_768.0)
}

fn loudness(audio: &[f32]) -> f32 {
    (audio.iter().map(|sample| sample * sample).sum::<f32>() / audio.len().max(1) as f32).sqrt()
}

impl Ear {
    pub fn you(&mut self, audio: &[i16]) {
        self.waiting_you.extend(samples(audio));
    }

    pub fn them(&mut self, audio: &[i16]) {
        self.waiting_them.extend(samples(audio));
    }

    /// Whatever both channels have by now. The pieces that ended, in the order they began.
    pub fn pieces(&mut self) -> Vec<Speech> {
        let both = self.waiting_you.len().min(self.waiting_them.len());
        let you: Vec<f32> = self.waiting_you.drain(..both).collect();
        let them: Vec<f32> = self.waiting_them.drain(..both).collect();
        let cleaned = self.echo.push(&you, &them);
        let mut pieces = self.yours(cleaned, &them, false);
        pieces.extend(self.them.push(&them).into_iter().map(theirs));
        pieces.sort_by_key(|speech| speech.start);
        pieces
    }

    /// The end of the meeting: what was still being said, too.
    pub fn finish(&mut self) -> Vec<Speech> {
        let longest = self.waiting_you.len().max(self.waiting_them.len());
        self.waiting_you.resize(longest, 0.0);
        self.waiting_them.resize(longest, 0.0);
        let mut pieces = self.pieces();
        // The microphone's last moments are still inside the echo canceller.
        let rest = [0.0; 2 * HELD_BACK];
        let cleaned = self.echo.push(&rest, &rest);
        pieces.extend(self.yours(cleaned, &rest, true));
        pieces.extend(self.them.finish().map(theirs));
        pieces.sort_by_key(|speech| speech.start);
        pieces
    }

    /// How late the echo comes, in ms, and how much of it is taken out, in dB. For the log.
    pub fn echo(&self) -> (i32, f64) {
        self.echo.report()
    }

    /// Cut where the person is surely heard, with the gentle version of the same moment to read.
    fn yours(&mut self, cleaned: Cleaned, them: &[f32], last: bool) -> Vec<Speech> {
        self.gentle.extend(cleaned.gentle);
        self.played.extend_from_slice(them);
        let mut cut = self.you.push(&cleaned.sure);
        if last {
            cut.extend(self.you.finish());
        }
        let pieces = cut
            .into_iter()
            .map(|piece| {
                let from = piece.start - self.kept_from;
                let part = |whole: &[f32]| whole[from.min(whole.len())..(from + piece.audio.len()).min(whole.len())].to_vec();
                let playing = part(&self.played).chunks(HELD_BACK).any(|step| loudness(step) > SILENT);
                Speech {
                    side: Side::You,
                    // The echo canceller holds the microphone back: this began that much earlier.
                    start: piece.start.saturating_sub(HELD_BACK),
                    audio: part(&self.gentle),
                    sure: playing.then_some(piece.audio),
                }
            })
            .collect();
        let done = self.you.held_from() - self.kept_from;
        self.gentle.drain(..done.min(self.gentle.len()));
        self.played.drain(..done.min(self.played.len()));
        self.kept_from += done;
        pieces
    }
}

fn theirs(piece: yozma_core::sentences::Piece) -> Speech {
    Speech { side: Side::Them, start: piece.start, audio: piece.audio, sure: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::tests::{room, voice};

    fn whole(audio: &[f32]) -> Vec<i16> {
        audio.iter().map(|sample| (sample * 32_767.0) as i16).collect()
    }

    /// `voice`, but only from second `from` to `to` of `long`.
    fn speech(seed: u32, from: usize, to: usize, long: usize) -> Vec<f32> {
        let mut said = voice(seed, long);
        said.iter_mut()
            .enumerate()
            .filter(|(index, _)| !(from * 16_000..to * 16_000).contains(index))
            .for_each(|(_, sample)| *sample = 0.0);
        said
    }

    fn hear(you: &[f32], them: &[f32]) -> Vec<Speech> {
        let (you, them) = (whole(you), whole(them));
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
        pieces
    }

    fn seconds(samples: usize) -> f32 {
        samples as f32 / 16_000.0
    }

    #[test]
    fn each_side_is_heard_at_its_own_time() {
        let heard = hear(&speech(1, 6, 8, 12), &speech(2, 2, 4, 12));
        assert_eq!(heard[0].side, Side::Them);
        assert!((1.5..3.5).contains(&seconds(heard[0].start)));
        let yours: Vec<&Speech> = heard.iter().filter(|speech| speech.side == Side::You).collect();
        assert!(yours.iter().all(|speech| (5.5..8.1).contains(&seconds(speech.start))) && !yours.is_empty());
        // Nothing was playing then, so there is nothing to doubt.
        assert!(yours.iter().all(|speech| speech.sure.is_none()));
    }

    #[test]
    fn what_is_said_up_to_the_very_end_is_kept() {
        let said = speech(1, 3, 6, 6);
        let heard = hear(&said, &vec![0.0; said.len()]);
        let last = heard.last().unwrap();
        assert!(seconds(last.start + last.audio.len()) >= 5.9, "{} s", seconds(last.start + last.audio.len()));
    }

    #[test]
    fn without_headphones_the_others_are_not_heard_twice() {
        let them = voice(2, 30);
        let heard = hear(&room(&them, 400), &them);
        let late = |side: Side| heard.iter().filter(|speech| speech.side == side && seconds(speech.start) > 8.0).count();
        assert!(late(Side::Them) >= 1);
        assert_eq!(late(Side::You), 0);
    }

    #[test]
    fn someone_talking_over_the_speakers_is_heard_and_marked() {
        let (them, person) = (voice(2, 30), speech(1, 18, 22, 30));
        let mixed: Vec<f32> = room(&them, 400).iter().zip(&person).map(|(echo, voice)| echo + 3.0 * voice).collect();
        let heard = hear(&mixed, &them);
        let yours: Vec<&Speech> = heard.iter().filter(|speech| speech.side == Side::You && seconds(speech.start) > 8.0).collect();
        assert!(!yours.is_empty());
        for speech in yours {
            assert!((17.0..22.5).contains(&seconds(speech.start)), "at {} s", seconds(speech.start));
            assert_eq!(speech.sure.as_ref().map(Vec::len), Some(speech.audio.len()));
        }
    }
}
