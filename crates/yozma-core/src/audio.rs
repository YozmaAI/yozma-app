//! Audio held for one dictation. It lives only in memory and is overwritten with zeros
//! when dropped, so the moment a dictation ends the recording is gone.

/// Sample rate everything downstream of the microphone uses.
pub const SAMPLE_RATE: u32 = 16_000;
/// 100 ms at `SAMPLE_RATE`: the size audio travels in.
pub const CHUNK_SAMPLES: usize = 1_600;

/// Overwrites samples with zeros in a way the compiler may not remove as a dead store.
pub fn wipe_samples(samples: &mut [i16]) {
    for sample in samples {
        // SAFETY: the reference is valid for writes.
        unsafe { std::ptr::write_volatile(sample, 0) };
    }
}

/// Chunks are kept apart rather than in one growing `Vec`, because reallocating would leave
/// old copies of the audio behind in freed memory where nothing could zero them.
#[derive(Default)]
pub struct AudioBuffer {
    chunks: Vec<Box<[i16]>>,
    samples: usize,
    peak: i16,
}

impl AudioBuffer {
    pub fn push(&mut self, chunk: Box<[i16]>) {
        self.samples += chunk.len();
        let peak = chunk.iter().map(|sample| sample.saturating_abs()).max().unwrap_or(0);
        self.peak = self.peak.max(peak);
        self.chunks.push(chunk);
    }

    /// Counts audio somebody else now looks after, and keeps nothing of it.
    pub fn count_only(&mut self, mut chunk: Box<[i16]>) {
        self.samples += chunk.len();
        let peak = chunk.iter().map(|sample| sample.saturating_abs()).max().unwrap_or(0);
        self.peak = self.peak.max(peak);
        wipe_samples(&mut chunk);
    }

    /// Wipes what is held. How long it was, and how loud, stay known.
    pub fn let_go(&mut self) {
        for chunk in &mut self.chunks {
            wipe_samples(chunk);
        }
        self.chunks.clear();
    }

    pub fn chunks(&self) -> impl Iterator<Item = &[i16]> {
        self.chunks.iter().map(|chunk| &**chunk)
    }

    pub fn duration_ms(&self) -> u64 {
        self.samples as u64 * 1_000 / u64::from(SAMPLE_RATE)
    }

    pub fn is_empty(&self) -> bool {
        self.samples == 0
    }

    pub fn peak(&self) -> i16 {
        self.peak
    }

    pub fn wipe(&mut self) {
        for chunk in &mut self.chunks {
            wipe_samples(chunk);
        }
        self.chunks.clear();
        self.samples = 0;
        self.peak = 0;
    }
}

impl Drop for AudioBuffer {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Maps a 100 ms chunk to the 0..1 height the bar draws, on a roughly perceptual scale.
pub fn level_of(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let energy: f64 = samples.iter().map(|&sample| f64::from(sample) * f64::from(sample)).sum();
    let rms = (energy / samples.len() as f64).sqrt() / f64::from(i16::MAX);
    const FLOOR_DB: f64 = -55.0;
    const CEILING_DB: f64 = -12.0;
    let db = 20.0 * rms.max(1e-6).log10();
    (((db - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_follows_the_samples() {
        let mut buffer = AudioBuffer::default();
        assert!(buffer.is_empty());
        buffer.push(vec![0; CHUNK_SAMPLES].into_boxed_slice());
        buffer.push(vec![0; CHUNK_SAMPLES].into_boxed_slice());
        assert_eq!(buffer.duration_ms(), 200);
    }

    #[test]
    fn wipe_empties_the_buffer() {
        let mut buffer = AudioBuffer::default();
        buffer.push(vec![500; CHUNK_SAMPLES].into_boxed_slice());
        assert_eq!(buffer.peak(), 500);
        buffer.wipe();
        assert!(buffer.is_empty());
        assert_eq!(buffer.peak(), 0);
        assert_eq!(buffer.chunks().count(), 0);
    }

    #[test]
    fn peak_survives_the_most_negative_sample() {
        let mut buffer = AudioBuffer::default();
        buffer.push(vec![i16::MIN; 4].into_boxed_slice());
        assert_eq!(buffer.peak(), i16::MAX);
    }

    #[test]
    fn levels_are_bounded_and_grow_with_volume() {
        assert_eq!(level_of(&[]), 0.0);
        assert_eq!(level_of(&[0; 100]), 0.0);
        let quiet = level_of(&[300; 100]);
        let loud = level_of(&[9_000; 100]);
        assert!(quiet > 0.0 && quiet < loud && loud <= 1.0, "{quiet} {loud}");
    }
}
