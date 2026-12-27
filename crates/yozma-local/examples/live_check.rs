//! How writing in place looks with the real model: plays WAV files (16 kHz mono, 16-bit) at the pace of
//! speech and writes into a made-up field by the rules of `yozma_core::live`. Prints, per file, how soon
//! the first words stood there, how many characters were taken back on the way, and how much the final
//! text still changed. `SHOW=1` prints the field after each write.
//!
//! `cargo run --release -p yozma-local --example live_check -- <folder with the models> <a.wav> <b.wav>…`

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use yozma_core::live::{Edit, LiveWriting};
use yozma_core::pipeline::{Context, for_insertion, process, written_so_far};
use yozma_core::ports::{SttEvent, SttEvents, SttProvider, SttRequest, SttSession, Touches};
use yozma_core::settings::Settings;
use yozma_local::{Gate, LocalFirst, ModelSource, TinyAsr, Voice};
use yozma_text::TextStyle;

const PIECE: usize = 1_600;

/// A backend that must not be needed.
struct Backend;

impl SttProvider for Backend {
    fn name(&self) -> &str {
        "backend"
    }

    fn model(&self) -> &str {
        "none"
    }

    fn open(&self, _: SttRequest, _: SttEvents) -> Box<dyn SttSession> {
        panic!("this stays on the device")
    }
}

fn samples(path: &str) -> Vec<i16> {
    let bytes = std::fs::read(path).expect("the file");
    let start = bytes.windows(4).position(|four| four == b"data").expect("a WAV file") + 8;
    bytes[start..].as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let models = PathBuf::from(args.next().expect("the folder with the models"));
    let settings = Settings::default();
    let context = Context { settings: &settings, dictionary: &[], snippets: &[], style: TextStyle::Formal, plain: false };
    let show = std::env::var_os("SHOW").is_some();
    let model = Arc::new(TinyAsr::new(ModelSource::Folder(models)));
    let model = LocalFirst::new(model, Voice::Uzbek, Arc::new(Backend), Gate::new(|| true));
    for path in args {
        let (events, heard) = channel();
        let mut session = model.open(
            SttRequest::default(),
            Arc::new(move |event| {
                let _ = events.send(event);
            }),
        );
        while !matches!(heard.recv_timeout(Duration::from_secs(60)).expect("the model"), SttEvent::Ready) {}
        let audio = samples(&path);
        let started = Instant::now();
        let mut live = LiveWriting::new(started + Duration::from_millis(1_100));
        live.decide(true, Touches::default());
        let (mut field, mut first, mut taken_back, mut writes) = (String::new(), None, 0, 0);
        let apply = |field: &mut String, edit: &Edit| {
            for _ in 0..edit.remove {
                field.pop();
            }
            field.push_str(&edit.add);
        };
        for (index, piece) in audio.chunks(PIECE).enumerate() {
            session.push(piece);
            let due = started + Duration::from_millis(100 * (index as u64 + 1));
            while Instant::now() < due {
                if let Ok(SttEvent::Live(text)) = heard.recv_timeout(Duration::from_millis(5)) {
                    live.hear(&written_so_far(&text, context), Instant::now());
                }
                if let Some(edit) = live.next(Instant::now()) {
                    apply(&mut field, &edit);
                    live.wrote(&edit);
                    writes += 1;
                    taken_back += edit.remove;
                    first.get_or_insert_with(|| started.elapsed());
                    if show {
                        println!("  {:>5} ms -{:<3} {field}", started.elapsed().as_millis(), edit.remove);
                    }
                }
            }
        }
        session.finish();
        let last = loop {
            match heard.recv_timeout(Duration::from_secs(30)).expect("the end") {
                SttEvent::Final(text) => break for_insertion(&process(&text, context).final_text),
                SttEvent::Failed(failure) => panic!("{failure:?}"),
                _ => {}
            }
        };
        let end = live.finish(&last);
        apply(&mut field, &end);
        assert_eq!(field, last);
        println!(
            "{path}: {:.1} s, first words after {} ms, {writes} writes, {taken_back} characters taken back, at the end {} more and {} added",
            audio.len() as f32 / 16_000.0,
            first.map_or(0, |at| at.as_millis()),
            end.remove,
            end.add.chars().count()
        );
        println!("  {last}");
    }
}
