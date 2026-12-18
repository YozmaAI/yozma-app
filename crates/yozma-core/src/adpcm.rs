//! IMA ADPCM, so a dictation's audio can stay on disk at a quarter of its size: 16 kHz speech
//! takes 8 KB a second instead of 32. Plain code with no library, the same on Windows and on a Mac.
//!
//! Layout: the sample count (u32, little-endian), then two samples per byte, low nibble first.
//! Each block of `BLOCK` samples starts afresh from a small header, so one damaged byte cannot
//! spoil the rest of a long recording.

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157,
    173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707,
    1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899,
    15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const INDEX_CHANGE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
/// Samples per block. Each block begins with its first sample (i16) and step index (u8, padded).
const BLOCK: usize = 2048;

#[derive(Clone, Copy, Default)]
struct State {
    predicted: i32,
    index: i32,
}

impl State {
    fn encode(&mut self, sample: i16) -> u8 {
        let step = STEPS[self.index as usize];
        let mut diff = i32::from(sample) - self.predicted;
        let mut code = 0u8;
        if diff < 0 {
            code = 8;
            diff = -diff;
        }
        let mut delta = step >> 3;
        if diff >= step {
            code |= 4;
            diff -= step;
            delta += step;
        }
        if diff >= step >> 1 {
            code |= 2;
            diff -= step >> 1;
            delta += step >> 1;
        }
        if diff >= step >> 2 {
            code |= 1;
            delta += step >> 2;
        }
        self.advance(code, delta);
        code
    }

    fn decode(&mut self, code: u8) -> i16 {
        let step = STEPS[self.index as usize];
        let mut delta = step >> 3;
        if code & 4 != 0 {
            delta += step;
        }
        if code & 2 != 0 {
            delta += step >> 1;
        }
        if code & 1 != 0 {
            delta += step >> 2;
        }
        self.advance(code, delta);
        self.predicted as i16
    }

    fn advance(&mut self, code: u8, delta: i32) {
        self.predicted = if code & 8 != 0 { self.predicted - delta } else { self.predicted + delta }.clamp(-32768, 32767);
        self.index = (self.index + INDEX_CHANGE[usize::from(code & 15)]).clamp(0, 88);
    }
}

/// Takes the microphone's chunks as they come and keeps only the compressed bytes.
#[derive(Default)]
pub struct Encoder {
    state: State,
    bytes: Vec<u8>,
    samples: u32,
    in_block: usize,
    pending: Option<u8>,
}

impl Encoder {
    pub fn push(&mut self, samples: &[i16]) {
        for &sample in samples {
            if self.in_block == 0 {
                self.flush_nibble();
                self.state.predicted = i32::from(sample);
                self.bytes.extend_from_slice(&sample.to_le_bytes());
                self.bytes.extend_from_slice(&[self.state.index as u8, 0]);
            } else {
                let code = self.state.encode(sample);
                match self.pending.take() {
                    Some(low) => self.bytes.push(low | (code << 4)),
                    None => self.pending = Some(code),
                }
            }
            self.samples += 1;
            self.in_block = (self.in_block + 1) % BLOCK;
        }
    }

    fn flush_nibble(&mut self) {
        if let Some(low) = self.pending.take() {
            self.bytes.push(low);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.samples == 0
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.flush_nibble();
        let mut out = Vec::with_capacity(4 + self.bytes.len());
        out.extend_from_slice(&self.samples.to_le_bytes());
        out.extend_from_slice(&self.bytes);
        out
    }
}

/// `None` when the bytes are not what `Encoder::finish` wrote.
pub fn decode(bytes: &[u8]) -> Option<Vec<i16>> {
    let total = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(total);
    let mut rest = &bytes[4..];
    while out.len() < total {
        let header = rest.get(..4)?;
        let mut state = State { predicted: i32::from(i16::from_le_bytes([header[0], header[1]])), index: i32::from(header[2]).min(88) };
        out.push(state.predicted as i16);
        rest = &rest[4..];
        let in_block = (total - out.len()).min(BLOCK - 1);
        let byte_count = in_block.div_ceil(2);
        let data = rest.get(..byte_count)?;
        for index in 0..in_block {
            let byte = data[index / 2];
            out.push(state.decode(if index % 2 == 0 { byte & 15 } else { byte >> 4 }));
        }
        rest = &rest[byte_count..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(samples: usize) -> Vec<i16> {
        (0..samples).map(|i| ((i as f32 * 0.07).sin() * 9000.0 + (i as f32 * 0.31).sin() * 3000.0) as i16).collect()
    }

    #[test]
    fn a_quarter_of_the_size_and_close_to_the_original() {
        let original = tone(16_000 * 3 + 777);
        let mut encoder = Encoder::default();
        for chunk in original.chunks(1600) {
            encoder.push(chunk);
        }
        let bytes = encoder.finish();
        assert!(bytes.len() < original.len() * 2 / 3, "{} bytes for {} samples", bytes.len(), original.len());
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.len(), original.len());
        let noise: f64 = original.iter().zip(&decoded).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>() / original.len() as f64;
        let signal: f64 = original.iter().map(|a| f64::from(*a).powi(2)).sum::<f64>() / original.len() as f64;
        let snr = 10.0 * (signal / noise).log10();
        assert!(snr > 20.0, "signal to noise {snr:.1} dB");
    }

    #[test]
    fn chunk_sizes_do_not_change_the_result() {
        let original = tone(5000);
        let mut whole = Encoder::default();
        whole.push(&original);
        let mut pieces = Encoder::default();
        for chunk in original.chunks(333) {
            pieces.push(chunk);
        }
        assert_eq!(whole.finish(), pieces.finish());
    }

    #[test]
    fn broken_bytes_are_refused_not_misread() {
        assert!(decode(&[]).is_none());
        let mut encoder = Encoder::default();
        encoder.push(&tone(4000));
        let bytes = encoder.finish();
        assert!(decode(&bytes[..bytes.len() - 10]).is_none());
        assert_eq!(decode(&Encoder::default().finish()), Some(Vec::new()));
    }
}
