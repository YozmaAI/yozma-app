//! Walks the whole client against a running backend in fake sign-in mode: nobody has to sign in,
//! no window is involved and nothing is typed anywhere. The clip goes where the backend sends
//! it, so with a real key use test clips only.
//!
//!     cloud_probe <backend url> <clip.wav> [--person name] [--provider google|telegram] [--skip-file] [--skip-live]

use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use yozma_cloud::{
    Cloud, CloudConfig, CloudFile, CloudSocket, CloudTokens, MemoryCredentials, Provider, UnsentEvent, UsageOutbox, flush_usage,
};
use yozma_core::ports::{SttEvent, SttProvider, SttRequest};
use yozma_core::settings::{Settings, SttMode};
use yozma_stt::{ClarionConfig, ClarionRealtime, GeminiFile, GeminiLive, LiveConfig, TokenPool, network_runtime};

const SETTLE: Duration = Duration::from_secs(45);

#[derive(Default)]
struct Outbox(std::sync::Mutex<Vec<UnsentEvent>>);

impl UsageOutbox for Outbox {
    fn unsent(&self, limit: u32) -> Vec<UnsentEvent> {
        self.0.lock().unwrap().iter().take(limit as usize).cloned().collect()
    }

    fn mark_sent(&self, ids: &[String]) {
        self.0.lock().unwrap().retain(|row| !ids.contains(&row.id));
    }
}

fn request() -> SttRequest {
    SttRequest {
        language_hints: Settings::default().language_hints,
        vocabulary: vec!["Payme".into()],
        mode: SttMode::Verbatim,
        ..Default::default()
    }
}

/// Sends a clip through a provider at speaking pace and reports what came back.
fn dictate(provider: &dyn SttProvider, chunks: &[Box<[i16]>], paced: bool) -> Result<(String, u128), String> {
    let (sender, events) = mpsc::channel();
    let mut session = provider.open(request(), Arc::new(move |event| sender.send((Instant::now(), event)).unwrap()));
    for chunk in chunks {
        session.push(chunk);
        if paced {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    session.finish();
    let ended = Instant::now();
    loop {
        match events.recv_timeout(SETTLE) {
            Ok((_, SttEvent::Ready)) => {}
            Ok((at, SttEvent::Final(text))) => return Ok((text, at.duration_since(ended).as_millis())),
            Ok((_, SttEvent::Progress(_) | SttEvent::Kept { .. } | SttEvent::Live(_))) => {}
            Ok((_, SttEvent::Failed(failure))) => {
                return Err(format!("{} ({}, fallback {})", failure.code.as_str(), failure.detail, failure.try_fallback));
            }
            Err(_) => return Err("no answer in time".into()),
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let base_url = args.next().expect("usage: cloud_probe <url> <clip.wav>");
    let clip = args.next().expect("usage: cloud_probe <url> <clip.wav>");
    let (mut person, mut provider, mut skip_file, mut skip_live) = ("probe".to_string(), Provider::Google, false, false);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--person" => person = args.next().expect("--person needs a value"),
            "--provider" => provider = Provider::parse(&args.next().expect("--provider needs a value")).expect("unknown provider"),
            "--skip-file" => skip_file = true,
            "--skip-live" => skip_live = true,
            other => panic!("unknown flag {other}"),
        }
    }

    let runtime = network_runtime();
    let config = CloudConfig { base_url, app_version: env!("CARGO_PKG_VERSION").into() };
    let cloud = Cloud::new(config, Arc::new(MemoryCredentials::default())).expect("the backend address");

    // Signing in.
    let started = Instant::now();
    runtime.block_on(cloud.sign_in_fake(provider, &person)).expect("signing in");
    println!("signed in, {} ms", started.elapsed().as_millis());

    let account = runtime.block_on(cloud.account()).expect("reading the profile");
    println!(
        "account: plan {}, {} of {:?} words used, free tier {}, allowed {}",
        account.plan, account.quota.used_words, account.quota.limit_words, account.access.free_tier, account.access.allowed
    );

    let chunks = yozma_audio::decode_wav(&std::fs::read(&clip).expect("reading the clip")).expect("decoding the clip");
    let quiet: Vec<Box<[i16]>> = (0..30).map(|_| vec![0i16; 1_600].into_boxed_slice()).collect();

    // Clarion through the backend. The first try wakes a sleeping GPU and may hand over; the wait
    // gives it time to come up, and the next one is what an awake GPU does.
    let clarion = ClarionRealtime::new(ClarionConfig::default(), Arc::new(CloudSocket(cloud.clone())), runtime.handle().clone());
    match dictate(&clarion, &chunks, true) {
        Ok((text, ms)) => println!("clarion, first: {ms} ms after end of audio: {text}"),
        Err(failure) => {
            println!("clarion, first: handed over: {failure}");
            std::thread::sleep(Duration::from_secs(12));
        }
    }
    for round in 1..=2 {
        match dictate(&clarion, &chunks, true) {
            Ok((text, ms)) => println!("clarion, awake {round}: {ms} ms after end of audio: {text}"),
            Err(failure) => println!("clarion, awake {round} failed: {failure}"),
        }
    }
    let started = Instant::now();
    match dictate(&clarion, &quiet, false) {
        Ok((text, _)) => println!("clarion, quiet: unexpected text after {} ms: {text}", started.elapsed().as_millis()),
        Err(failure) => println!("clarion, quiet: known after {} ms: {failure}", started.elapsed().as_millis()),
    }

    // Live, with a token the backend minted.
    let tokens = TokenPool::new(Arc::new(CloudTokens(cloud.clone())), runtime.handle().clone());
    let live = GeminiLive::new(LiveConfig::default(), tokens.clone(), runtime.handle().clone()).with_backend_tokens();
    if !skip_live {
        tokens.refill();
        std::thread::sleep(Duration::from_millis(1_500));
        match dictate(&live, &chunks, true) {
            Ok((text, ms)) => println!("live: {ms} ms after end of audio: {text}"),
            Err(failure) => println!("live failed: {failure}"),
        }

        // Holding the key and saying nothing: Live answers with silence, which must be known at once.
        let started = Instant::now();
        match dictate(&live, &quiet, false) {
            Ok((text, _)) => println!("quiet: unexpected text after {} ms: {text}", started.elapsed().as_millis()),
            Err(failure) => println!("quiet: known after {} ms: {failure}", started.elapsed().as_millis()),
        }
    }

    // The fallback, through the backend.
    if !skip_file {
        let file = GeminiFile::new(Arc::new(CloudFile(cloud.clone())), runtime.handle().clone());
        match dictate(&file, &chunks, false) {
            Ok((text, ms)) => println!("fallback: {ms} ms: {text}"),
            Err(failure) => println!("fallback failed: {failure}"),
        }
    }

    // Usage is counted once however many times it is sent.
    let id = uuid::Uuid::new_v4().to_string();
    let event = UnsentEvent { id, seconds: 3, words: 7 };
    let outbox = Outbox(std::sync::Mutex::new(vec![event.clone()]));
    println!("usage first send: accepted {}", runtime.block_on(flush_usage(&cloud, &outbox)).expect("reporting usage"));
    outbox.0.lock().unwrap().push(event);
    println!("usage second send: accepted {}", runtime.block_on(flush_usage(&cloud, &outbox)).expect("reporting usage"));
    let account = runtime.block_on(cloud.account()).expect("reading the profile");
    println!("account: {} words used now", account.quota.used_words);

    // Signing out ends it at once.
    runtime.block_on(cloud.sign_out());
    tokens.discard();
    println!("signed in after signing out: {}", cloud.is_signed_in());
    match dictate(&clarion, &chunks[..1], false) {
        Ok((text, _)) => println!("UNEXPECTED: dictated after signing out: {text}"),
        Err(failure) => println!("dictating after signing out: {failure}"),
    }
}
