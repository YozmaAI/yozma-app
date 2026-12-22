//! Turns a meeting recorded with yozma-audio's `meeting_record` (`siz.wav` and `ular.wav`) into one
//! text, in the order things were said, and says what it cost. For measuring only.
//!
//! `cargo run --release -p yozma-local --example meeting_text -- <folder with the models> <meeting> [--ru] [--raw] [--live | --words]`
//!
//! On its own: the careful pass over the finished recording. The other two hear both channels at the
//! pace of speech on one thread, as during a meeting, which shows whether this computer keeps up:
//! `--live` a sentence at a time (what Kotib is to do), `--words` word by word, as a dictation is.
//! `--ru` hears Russian and English, otherwise Uzbek. The speakers' sound is taken out of the
//! microphone first, unless `--raw`.
//!
//! The text goes to `matn.txt`, `matn-live.txt` or `matn-words.txt` in the meeting's folder.

use std::path::Path;
use std::time::{Duration, Instant};
use tinyasr::{DEFAULT_BEAM, Event, Files, Models, Options, SAMPLE_RATE, Session, Transcription, Word};
use yozma_core::echo::EchoCanceller;
use yozma_local::sentences::{Piece, Sentences};

/// 100 ms, as the microphone gives it.
const PIECE: usize = SAMPLE_RATE as usize / 10;
/// Leaves the call itself most of the processor.
const THREADS: usize = 2;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

/// Only what `meeting_record` writes: 16 kHz, mono, 16-bit, a 44-byte header.
fn read_wav(path: &Path) -> Outcome<Vec<f32>> {
    let bytes = std::fs::read(path)?;
    let plain = bytes.len() >= 44 && &bytes[8..16] == b"WAVEfmt " && bytes[22] == 1 && bytes[34] == 16 && &bytes[36..40] == b"data";
    if !plain || bytes[24..28] != SAMPLE_RATE.to_le_bytes() {
        return Err(format!("{} is not a meeting_record file", path.display()).into());
    }
    Ok(bytes[44..].as_chunks::<2>().0.iter().map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32_768.0).collect())
}

/// One stretch of speech by one side.
struct Turn {
    who: &'static str,
    start: f32,
    text: String,
}

fn turn(who: &'static str, words: &[Word]) -> Option<Turn> {
    let start = words.first()?.start;
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    Some(Turn { who, start, text })
}

/// In the order they began, with one side's neighbouring turns put together.
fn in_order(mut turns: Vec<Turn>) -> Vec<Turn> {
    turns.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<Turn> = Vec::new();
    for turn in turns {
        match merged.last_mut() {
            Some(last) if last.who == turn.who => {
                last.text.push(' ');
                last.text.push_str(&turn.text);
            }
            _ => merged.push(turn),
        }
    }
    merged
}

fn careful(models: &Models, languages: &[&str], channels: &[(&'static str, Vec<f32>)]) -> Vec<Turn> {
    let mut turns = Vec::new();
    for (who, audio) in channels {
        let began = Instant::now();
        turns.extend(Transcription::new(models, audio, languages, DEFAULT_BEAM).filter_map(|words| turn(who, &words)));
        let (took, long) = (began.elapsed().as_secs_f64(), audio.len() as f64 / f64::from(SAMPLE_RATE));
        println!("{who}: {long:.0} s ovoz, {took:.1} s da ({:.1} barobar tez)", long / took);
    }
    turns
}

/// Waits until this piece of a meeting would have been said. A piece can be heard only once its
/// 100 ms have passed.
fn pace(began: Instant, index: usize) -> Instant {
    let due = began + Duration::from_millis(100 * (index as u64 + 1));
    std::thread::sleep(due.saturating_duration_since(Instant::now()));
    due
}

fn part(audio: &[f32], index: usize) -> &[f32] {
    let from = (index * PIECE).min(audio.len());
    &audio[from..(from + PIECE).min(audio.len())]
}

fn pieces_of(channels: &[(&'static str, Vec<f32>)]) -> usize {
    channels.iter().map(|(_, audio)| audio.len().div_ceil(PIECE)).max().unwrap_or(0)
}

fn sentences(models: &Models, languages: &[&str], channels: &[(&'static str, Vec<f32>)]) -> Vec<Turn> {
    let began = Instant::now();
    let mut cutters: Vec<Sentences> = channels.iter().map(|_| Sentences::default()).collect();
    let mut turns = Vec::new();
    let (mut busy, mut waits) = (Duration::ZERO, Vec::new());
    let mut hear = |who, piece: Piece, due: Instant| {
        let working = Instant::now();
        let at = piece.start as f32 / SAMPLE_RATE as f32;
        for mut words in Transcription::new(models, &piece.audio, languages, DEFAULT_BEAM) {
            words.iter_mut().for_each(|word| word.start += at);
            turns.extend(turn(who, &words));
        }
        busy += working.elapsed();
        waits.push(due.elapsed());
    };
    let pieces = pieces_of(channels);
    for index in 0..pieces {
        let due = pace(began, index);
        for (cutter, (who, audio)) in cutters.iter_mut().zip(channels) {
            for piece in cutter.push(part(audio, index)) {
                hear(who, piece, due);
            }
        }
    }
    let end = Instant::now();
    for (cutter, (who, _)) in cutters.iter_mut().zip(channels) {
        if let Some(piece) = cutter.finish() {
            hear(who, piece, end);
        }
    }
    waits.sort();
    let long = pieces as f64 / 10.0;
    let wait = |at: usize| waits.get(at).map_or(0, Duration::as_millis);
    println!(
        "gapma-gap: {long:.0} s, ishlash {:.0}% vaqt, gap tugagach matn: odatda {} ms, eng uzog'i {} ms",
        busy.as_secs_f64() / long * 100.0,
        wait(waits.len() / 2),
        wait(waits.len().saturating_sub(1))
    );
    turns
}

fn word_by_word(models: &Models, languages: &[&str], channels: &[(&'static str, Vec<f32>)]) -> Vec<Turn> {
    let began = Instant::now();
    let mut sessions: Vec<Session> = channels
        .iter()
        .map(|_| {
            let options = Options { clock: Some(Box::new(move || began.elapsed().as_secs_f64())), low_cpu: true, ..Options::default() };
            Session::new(models, languages, options)
        })
        .collect();
    let mut turns = Vec::new();
    let mut keep = |who, events: Vec<Event>| {
        turns.extend(events.into_iter().filter_map(|event| match event {
            Event::Commit(words) => turn(who, &words),
            _ => None,
        }));
    };
    let pieces = pieces_of(channels);
    let (mut busy, mut worst) = (Duration::ZERO, Duration::ZERO);
    for index in 0..pieces {
        let due = pace(began, index);
        let working = Instant::now();
        for (session, (who, audio)) in sessions.iter_mut().zip(channels) {
            keep(who, session.push(part(audio, index)));
        }
        busy += working.elapsed();
        worst = worst.max(due.elapsed());
    }
    for (session, (who, _)) in sessions.iter_mut().zip(channels) {
        keep(who, session.finish());
    }
    let long = pieces as f64 / 10.0;
    println!(
        "so'zma-so'z: {long:.0} s, ishlash {:.0}% vaqt, eng katta kechikish {} ms",
        busy.as_secs_f64() / long * 100.0,
        worst.as_millis()
    );
    turns
}

fn main() -> Outcome<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let plain: Vec<&String> = args.iter().filter(|arg| !arg.starts_with("--")).collect();
    let [folder, meeting] = plain[..] else {
        return Err("usage: meeting_text <models> <meeting> [--ru] [--raw] [--live | --words]".into());
    };
    let (folder, meeting) = (Path::new(folder), Path::new(meeting));
    let (file, languages): (_, &[&str]) = if has("--ru") { ("en-ru-uk.tzf", &["ru", "en"]) } else { ("uz.tzf", &["uz-Latn"]) };

    let mut channels = Vec::new();
    for (who, name) in [("Siz", "siz.wav"), ("Ular", "ular.wav")] {
        let path = meeting.join(name);
        if path.is_file() {
            channels.push((who, read_wav(&path)?));
        }
    }
    if let [(_, you), (_, them)] = &mut channels[..]
        && !has("--raw")
    {
        let began = Instant::now();
        let mut canceller = EchoCanceller::default();
        *you = you.chunks(PIECE).zip(them.chunks(PIECE)).flat_map(|(you, them)| canceller.push(you, them)).collect();
        println!("aks-sado olib tashlandi: {} ms da", began.elapsed().as_millis());
    }
    if channels.is_empty() {
        return Err(format!("no siz.wav or ular.wav in {}", meeting.display()).into());
    }

    let (asr, vad) = (std::fs::read(folder.join(file))?, std::fs::read(folder.join("silero_vad.onnx"))?);
    let mut models = Models::load(Files { asr: &asr, vad: &vad })?;
    drop((asr, vad));
    models.set_threads(THREADS);

    let (name, turns) = if has("--live") {
        ("matn-live.txt", sentences(&models, languages, &channels))
    } else if has("--words") {
        ("matn-words.txt", word_by_word(&models, languages, &channels))
    } else {
        ("matn.txt", careful(&models, languages, &channels))
    };
    let turns = in_order(turns);
    let text: String = turns
        .iter()
        .map(|turn| {
            let second = turn.start as u32;
            format!("[{:02}:{:02}] {}: {}\n", second / 60, second % 60, turn.who, turn.text)
        })
        .collect();
    let out = meeting.join(name);
    std::fs::write(&out, &text)?;
    println!("{} ta so'z, {}", text.split_whitespace().count() - turns.len() * 2, out.display());
    Ok(())
}
