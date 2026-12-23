//! What the voice model listens to: 80 mel bands every 10 ms, computed as Kaldi does, since that is
//! what the model was trained on. The mean of each band is taken out.

use std::f32::consts::PI;

pub const BANDS: usize = 80;
/// 25 ms, every 10 ms, at 16 kHz.
const WINDOW: usize = 400;
pub const HOP: usize = 160;
const FFT: usize = 512;
const PREEMPHASIS: f32 = 0.97;
const LOWEST_HZ: f32 = 20.0;

fn mel(hz: f32) -> f32 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

pub struct Fbank {
    window: Vec<f32>,
    /// For each band, its first bin and the weights from there on.
    bands: Vec<(usize, Vec<f32>)>,
    twiddles: Vec<(f32, f32)>,
}

impl Default for Fbank {
    fn default() -> Self {
        let window = (0..WINDOW).map(|n| 0.54 - 0.46 * (2.0 * PI * n as f32 / (WINDOW - 1) as f32).cos()).collect();
        let (low, high) = (mel(LOWEST_HZ), mel(8_000.0));
        let step = (high - low) / (BANDS + 1) as f32;
        let bands = (0..BANDS)
            .map(|band| {
                let (left, center, right) = (low + band as f32 * step, low + (band + 1) as f32 * step, low + (band + 2) as f32 * step);
                let weight = |bin: usize| {
                    let at = mel(bin as f32 * 16_000.0 / FFT as f32);
                    if at <= left || at >= right {
                        0.0
                    } else if at <= center {
                        (at - left) / (center - left)
                    } else {
                        (right - at) / (right - center)
                    }
                };
                let weights: Vec<f32> = (0..FFT / 2).map(weight).collect();
                let first = weights.iter().position(|w| *w > 0.0).unwrap_or(0);
                let last = weights.iter().rposition(|w| *w > 0.0).unwrap_or(0);
                (first, weights[first..=last].to_vec())
            })
            .collect();
        let twiddles = (0..FFT / 2).map(|k| (2.0 * PI * k as f32 / FFT as f32).sin_cos()).map(|(sin, cos)| (cos, -sin)).collect();
        Self { window, bands, twiddles }
    }
}

impl Fbank {
    pub fn frames(samples: usize) -> usize {
        if samples < WINDOW { 0 } else { (samples - WINDOW) / HOP + 1 }
    }

    /// The bands of these frames, with the mean over them taken out.
    pub fn compute(&self, audio: &[f32], frames: impl Iterator<Item = usize>) -> Vec<f32> {
        let mut out = Vec::new();
        let (mut re, mut im) = ([0.0f32; FFT], [0.0f32; FFT]);
        for frame in frames.take_while(|frame| *frame < Self::frames(audio.len())) {
            let piece = &audio[frame * HOP..frame * HOP + WINDOW];
            // As 16-bit numbers, the way the model heard them.
            let mean = piece.iter().sum::<f32>() / WINDOW as f32;
            re.fill(0.0);
            im.fill(0.0);
            for (index, sample) in piece.iter().enumerate() {
                let before = piece[index.saturating_sub(1)] - mean;
                re[index] = 32_768.0 * ((sample - mean) - PREEMPHASIS * before) * self.window[index];
            }
            self.fft(&mut re, &mut im);
            for (first, weights) in &self.bands {
                let energy: f32 = weights.iter().enumerate().map(|(k, w)| w * (re[first + k].powi(2) + im[first + k].powi(2))).sum();
                out.push(energy.max(f32::EPSILON).ln());
            }
        }
        let count = out.len() / BANDS;
        for band in 0..BANDS {
            let mean = (0..count).map(|frame| out[frame * BANDS + band]).sum::<f32>() / count.max(1) as f32;
            (0..count).for_each(|frame| out[frame * BANDS + band] -= mean);
        }
        out
    }

    fn fft(&self, re: &mut [f32; FFT], im: &mut [f32; FFT]) {
        let mut j = 0;
        for i in 1..FFT {
            let mut bit = FFT >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= FFT {
            let step = FFT / size;
            for start in (0..FFT).step_by(size) {
                for k in 0..size / 2 {
                    let (wr, wi) = self.twiddles[k * step];
                    let (a, b) = (start + k, start + k + size / 2);
                    let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                    (re[b], im[b]) = (re[a] - xr, im[a] - xi);
                    (re[a], im[a]) = (re[a] + xr, im[a] + xi);
                }
            }
            size *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, seconds: f32) -> Vec<f32> {
        (0..(16_000.0 * seconds) as usize).map(|n| 0.3 * (2.0 * PI * hz * n as f32 / 16_000.0).sin()).collect()
    }

    #[test]
    fn a_tone_is_loudest_in_its_own_band() {
        let fbank = Fbank::default();
        // Half a second of one tone, then of another: against the mean, each stands out in its half.
        let mut audio = tone(400.0, 0.5);
        audio.extend(tone(3_000.0, 0.5));
        let out = fbank.compute(&audio, 0..98);
        let loudest = |frame: usize| (0..BANDS).max_by(|a, b| out[frame * BANDS + a].total_cmp(&out[frame * BANDS + b])).unwrap();
        let band_of = |hz: f32| ((mel(hz) - mel(LOWEST_HZ)) / ((mel(8_000.0) - mel(LOWEST_HZ)) / 81.0) - 1.0).round() as i32;
        assert!((loudest(10) as i32 - band_of(400.0)).abs() <= 1, "{}", loudest(10));
        assert!((loudest(80) as i32 - band_of(3_000.0)).abs() <= 1, "{}", loudest(80));
    }

    #[test]
    fn frames_are_counted_as_kaldi_does_and_can_be_left_out() {
        assert_eq!((Fbank::frames(399), Fbank::frames(400), Fbank::frames(16_000)), (0, 1, 98));
        let fbank = Fbank::default();
        assert_eq!(fbank.compute(&tone(400.0, 1.0), (0..200).step_by(2)).len(), 49 * BANDS);
        assert!(fbank.compute(&[0.0; 100], 0..5).is_empty());
    }
}
