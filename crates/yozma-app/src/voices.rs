//! Kotib: tells the others in a meeting apart by voice, on a thread of its own beside the one that
//! writes down what they say. Who is who is known only at the end, when everyone has been heard.
//! Without the two models (see `yozma_voices::Source::find`) the others stay one side.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use yozma_voices::{Listener, Models, Settings, Source, Stretch, person_at};

const RATE: usize = 16_000;
/// A computer too slow to keep up leaves out what is older than this, so that the end of a meeting
/// is not waited for and memory does not fill up.
const MOST_WAITING: usize = 60 * RATE;

pub(crate) struct Voices {
    sound: Sender<Vec<f32>>,
    waiting: Arc<AtomicUsize>,
    thread: JoinHandle<Vec<Stretch>>,
}

impl Voices {
    pub(crate) fn start() -> Option<Self> {
        let source = Source::find()?;
        let (sound, heard) = channel::<Vec<f32>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let left = waiting.clone();
        let listen = move || {
            let models = match Models::load(&source) {
                Ok(models) => models,
                Err(error) => {
                    log::error!("voices: {error}");
                    return Vec::new();
                }
            };
            let mut listener = Listener::new(models, Settings::default());
            let mut skipped = 0;
            for mut chunk in heard {
                let behind = left.fetch_sub(chunk.len(), Ordering::Relaxed) > MOST_WAITING;
                skipped += if behind { chunk.len() } else { 0 };
                let went = if behind { listener.skip(chunk.len()) } else { listener.push(&chunk) };
                chunk.fill(0.0);
                if let Err(error) = went {
                    log::error!("voices: {error}");
                    return Vec::new();
                }
            }
            if let Err(error) = listener.end() {
                log::error!("voices: {error}");
            }
            let people = listener.people();
            let count = people.iter().map(|stretch| stretch.person + 1).max().unwrap_or(0);
            log::info!("voices: {count} told apart, {} s left out", skipped / RATE);
            people
        };
        let thread = std::thread::Builder::new().name("yozma-voices".into()).spawn(listen);
        thread.inspect_err(|error| log::error!("voices: no thread: {error}")).ok().map(|thread| Self { sound, waiting, thread })
    }

    pub(crate) fn hear(&self, chunk: &[i16]) {
        self.waiting.fetch_add(chunk.len(), Ordering::Relaxed);
        let _ = self.sound.send(chunk.iter().map(|&sample| f32::from(sample) / 32_768.0).collect());
    }

    /// Whose each of these is, numbered from 1: when it began, in ms, and its first and last second.
    /// Waits until everything has been listened to.
    pub(crate) fn whose(self, said: &[(u64, f32, f32)]) -> Vec<(u64, u32)> {
        drop(self.sound);
        let people = self.thread.join().unwrap_or_default();
        said.iter().filter_map(|&(start_ms, start, end)| Some((start_ms, person_at(&people, start, end)? as u32 + 1))).collect()
    }
}
