//! Runs WAV files (16 kHz mono, 16-bit or float) through the same provider the app uses and prints,
//! per file: its path, its length, how long the text took after the last audio, and the text.
//!
//! `cargo run --release -p yozma-local --example local_check -- <folder with the models> <list.txt>`
//! `HINT=ru-RU` hears the files as the Russian setting does (default: the Uzbek one).
//! Audio is pushed in 100 ms pieces, as fast as the model takes it, or with `PACE=1` at the pace
//! of speech, which is what the wait after the key means in a real dictation.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use yozma_core::errors::ErrorCode;
use yozma_core::ports::SttFailure;
use yozma_core::ports::{SttEvent, SttProvider, SttRequest};
use yozma_local::{Gate, LocalFirst, ModelSource, TinyAsr, Voice};

fn read_wav(path: &str) -> Vec<i16> {
    let bytes = std::fs::read(path).unwrap();
    let mut format = 1;
    let mut index = 12;
    while index + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[index + 4..index + 8].try_into().unwrap()) as usize;
        let body = &bytes[index + 8..(index + 8 + size).min(bytes.len())];
        match &bytes[index..index + 4] {
            b"fmt " => format = u16::from_le_bytes([body[0], body[1]]),
            b"data" if format == 3 => {
                return body
                    .chunks_exact(4)
                    .map(|c| (f32::from_le_bytes(c.try_into().unwrap()).clamp(-1.0, 1.0) * 32_767.0) as i16)
                    .collect();
            }
            b"data" => {
                return body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            }
            _ => {}
        }
        index += 8 + size + (size & 1);
    }
    panic!("no audio in {path}");
}

/// A backend that must not be needed.
struct Backend;
struct Nothing;
impl yozma_core::ports::SttSession for Nothing {
    fn push(&mut self, _: &[i16]) {}
    fn finish(&mut self) {}
}
impl SttProvider for Backend {
    fn name(&self) -> &str {
        "backend"
    }
    fn model(&self) -> &str {
        "none"
    }
    fn open(&self, _: SttRequest, events: yozma_core::ports::SttEvents) -> Box<dyn yozma_core::ports::SttSession> {
        events(SttEvent::Failed(SttFailure {
            code: ErrorCode::SttFailed,
            try_fallback: false,
            detail: "this check must stay on the device".into(),
        }));
        Box::new(Nothing)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let gate = Gate::new(|| true);
    let hint = std::env::var("HINT").unwrap_or_else(|_| "uz-UZ".into());
    let hints = vec![hint, "en-US".to_string()];
    let voice = Voice::of(&SttRequest { language_hints: hints.clone(), ..SttRequest::default() }).expect("a setting the device hears");
    let local = Arc::new(TinyAsr::new(ModelSource::Folder(args[1].clone().into())));
    let provider = LocalFirst::new(local, voice, Arc::new(Backend), gate);
    let loading = Instant::now();
    provider.prepare();
    let (mut audio_s, mut waits) = (0.0, Vec::new());
    for path in std::fs::read_to_string(&args[2]).unwrap().lines().filter(|line| !line.is_empty()) {
        let samples = read_wav(path);
        let (sender, receiver) = channel();
        let request = SttRequest { language_hints: hints.clone(), ..SttRequest::default() };
        let mut session = provider.open(request, Arc::new(move |event| sender.send(event).unwrap()));
        // PACE=1: one piece every 100 ms, as a microphone gives them.
        let paced = std::env::var_os("PACE").is_some();
        let start = Instant::now();
        for (index, piece) in samples.chunks(1_600).enumerate() {
            if paced {
                let due = start + Duration::from_millis(100 * index as u64);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
            }
            session.push(piece);
        }
        if paced {
            std::thread::sleep(Duration::from_millis(100));
        }
        let released = Instant::now();
        session.finish();
        let text = loop {
            match receiver.recv_timeout(Duration::from_secs(120)).unwrap() {
                SttEvent::Final(text) => break text,
                SttEvent::Failed(failure) => panic!("{failure:?}"),
                _ => {}
            }
        };
        let wait = released.elapsed().as_secs_f64();
        let seconds = samples.len() as f64 / 16_000.0;
        audio_s += seconds;
        waits.push(wait);
        println!("{path}\t{seconds:.2}\t{wait:.3}\t{text}");
    }
    waits.sort_by(f64::total_cmp);
    eprintln!(
        "files {} audio {audio_s:.0} s, wait after the last audio: median {:.2} s, worst {:.2} s; whole run {:.0} s",
        waits.len(),
        waits[waits.len() / 2],
        waits[waits.len() - 1],
        loading.elapsed().as_secs_f64()
    );
}
