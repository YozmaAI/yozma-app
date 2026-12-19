//! Sends a WAV file through the real Live provider at speaking pace and prints the timings.
//! The key comes from the local `.env` and is not printed.
//!
//!     live_probe <file.wav> [--burst] [--verbatim]

use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use yozma_core::ports::{SttEvent, SttProvider, SttRequest};
use yozma_core::settings::{Settings, SttMode};
use yozma_stt::{EnvFile, GeminiLive, LiveConfig, LocalKeyTokens, TokenPool, find_env_file, network_runtime};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: live_probe <file.wav> [--burst] [--verbatim]");
    let flags: Vec<String> = args.collect();
    let burst = flags.iter().any(|flag| flag == "--burst");
    let mode = if flags.iter().any(|flag| flag == "--verbatim") { SttMode::Verbatim } else { SttMode::Smart };

    let env_path = find_env_file().expect("no .env found");
    let env = EnvFile::load(&env_path).expect("reading .env");
    let key = env.get("GEMINI_API_KEY").expect("GEMINI_API_KEY is not set");

    let runtime = network_runtime();
    let tokens = TokenPool::new(Arc::new(LocalKeyTokens::new(key)), runtime.handle().clone());

    let started = Instant::now();
    tokens.refill();
    std::thread::sleep(Duration::from_millis(1_500));
    println!("token prepared ahead of time, waited {} ms", started.elapsed().as_millis());

    let live = GeminiLive::new(LiveConfig::default(), tokens, runtime.handle().clone());
    let chunks = yozma_audio::decode_wav(&std::fs::read(&path).expect("reading the clip")).expect("decoding the clip");
    println!("clip: {} ms", chunks.len() * 100);

    let (sender, events) = mpsc::channel();
    let request = SttRequest { language_hints: Settings::default().language_hints, vocabulary: vec![], mode, ..Default::default() };
    let opened = Instant::now();
    // Stamped on arrival: this thread is busy pushing audio and reads the events afterwards.
    let mut session = live.open(request, Arc::new(move |event| sender.send((Instant::now(), event)).unwrap()));

    for chunk in &chunks {
        session.push(chunk);
        if !burst {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    session.finish();
    let ended = Instant::now();

    loop {
        match events.recv_timeout(Duration::from_secs(20)) {
            Ok((at, SttEvent::Ready)) => println!("ready {} ms after opening", at.duration_since(opened).as_millis()),
            Ok((at, SttEvent::Final(text))) => {
                println!("final {} ms after end of audio", at.duration_since(ended).as_millis());
                println!("text: {text}");
                break;
            }
            Ok((_, SttEvent::Progress(_) | SttEvent::Kept { .. } | SttEvent::Live(_))) => {}
            Ok((_, SttEvent::Failed(failure))) => {
                println!("failed: {} ({})", failure.code.as_str(), failure.detail);
                break;
            }
            Err(_) => {
                println!("no answer within 20 s");
                break;
            }
        }
    }
}
