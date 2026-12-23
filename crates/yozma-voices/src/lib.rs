//! Tells the people on one channel of a meeting apart, on this computer, while it goes on.
//!
//! One model marks who speaks when within ten seconds, up to three people at once (pyannote
//! segmentation 3.0). Another turns the sound of each into a list of numbers that is alike for one
//! voice (CAM++). At the end those are put into groups, a group for each person. Only the
//! numbers are kept meanwhile: each stretch of sound is forgotten as soon as it was looked at.
//!
//! Adapted from Anarlog's `pyannote-local` (MIT, see NOTICE.md), which works on a whole recording.

mod cluster;
mod fbank;

use cluster::normalized;
use fbank::Fbank;
use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const RATE: usize = 16_000;
/// The first model always looks at ten seconds.
const WINDOW: usize = 10 * RATE;
/// How its answer is laid out: a row for every 270 samples, the first one centred at 721.
const FRAME: usize = 270;
const FIRST_FRAME: usize = 721;
const AT_ONCE: usize = 3;
/// Its seven answers: nobody, one of the three, or two of them.
const WHO: [u8; 7] = [0b000, 0b001, 0b010, 0b100, 0b011, 0b101, 0b110];
/// Softer than this, about -56 dB, nobody is speaking and no model is asked.
const SILENT: f32 = 0.001_5;
/// Grouping looks at every pair, so an endless meeting is grouped by this many voices, evenly spread.
const MOST_GROUPED: usize = 1_500;
/// A call goes on meanwhile, and its words are being written down.
const THREADS: usize = 2;

pub const SEGMENTATION_FILE: &str = "segmentation.onnx";
pub const VOICE_FILE: &str = "voice.onnx";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Between one look and the next. The looks overlap, and vote.
    pub step_seconds: f32,
    /// Voices farther apart than this are two people's.
    pub farthest: f32,
    /// Someone who speaks for less than this, all in all, is not told apart.
    pub least_seconds: f32,
    /// As much of a voice as the model is given at a time: more costs time and tells little.
    pub most_seconds: f32,
}

/// Chosen with `examples/voices_eval.rs` on three hand-labelled meetings of the AMI corpus, whole and
/// in pieces of three minutes: under 2% of what was said went to the wrong person.
impl Default for Settings {
    fn default() -> Self {
        Self { step_seconds: 5.0, farthest: 0.8, least_seconds: 12.0, most_seconds: 4.0 }
    }
}

/// Alone for this long, a voice is clear enough to group by; for less than that, it goes to whoever
/// it is most like; for less than the shortest, it says nothing.
const CLEAR_SECONDS: f32 = 1.0;
const SHORTEST_SECONDS: f32 = 0.3;

/// Someone speaking, in seconds from the start. People are numbered as they are first heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub start: f32,
    pub end: f32,
    pub person: usize,
}

#[cfg(embedded_voices)]
static EMBEDDED_SEGMENTATION: &[u8] = include_bytes!(concat!(env!("YOZMA_VOICES_DIR"), "/segmentation.onnx"));
#[cfg(embedded_voices)]
static EMBEDDED_VOICE: &[u8] = include_bytes!(concat!(env!("YOZMA_VOICES_DIR"), "/voice.onnx"));

/// Where the two models come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Built into the binary (`YOZMA_VOICES_DIR` at build time).
    Embedded,
    /// A folder with both files.
    Folder(PathBuf),
}

impl Source {
    /// Built in when this build has them, else the first folder that holds both: the one named by
    /// `YOZMA_VOICES_DIR` at run time, then `voices` beside the program, on a Mac also in its
    /// Resources. None when they are nowhere: nobody is told apart then.
    pub fn find() -> Option<Self> {
        if cfg!(embedded_voices) {
            return Some(Self::Embedded);
        }
        let mut folders: Vec<PathBuf> = std::env::var_os("YOZMA_VOICES_DIR").map(PathBuf::from).into_iter().collect();
        if let Some(beside) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
            folders.extend([beside.join("voices"), beside.join("../Resources/voices")]);
        }
        folders.into_iter().find(|folder| folder.join(SEGMENTATION_FILE).is_file() && folder.join(VOICE_FILE).is_file()).map(Self::Folder)
    }

    fn model(&self, file: &str) -> Result<Model, String> {
        match self {
            // Read where it lies in the program, without a second copy in memory.
            #[cfg(embedded_voices)]
            Self::Embedded => Model::load_static_slice(if file == VOICE_FILE { EMBEDDED_VOICE } else { EMBEDDED_SEGMENTATION }),
            #[cfg(not(embedded_voices))]
            Self::Embedded => return Err("this build has no voice models built in".into()),
            Self::Folder(folder) => Model::load_file(folder.join(file)),
        }
        .map_err(|error| format!("{file}: {error}"))
    }
}

pub struct Models {
    segmentation: Model,
    voice: Model,
    threads: Arc<ThreadPool>,
}

impl Models {
    pub fn load(source: &Source) -> Result<Self, String> {
        Ok(Self {
            segmentation: source.model(SEGMENTATION_FILE)?,
            voice: source.model(VOICE_FILE)?,
            threads: Arc::new(ThreadPool::with_num_threads(THREADS)),
        })
    }

    fn options(&self) -> Option<RunOptions> {
        Some(RunOptions::default().with_thread_pool(Some(self.threads.clone())))
    }

    /// Who speaks in each frame, a bit for each of the three.
    fn who(&self, window: &[f32]) -> Result<Vec<u8>, String> {
        let input = NdTensor::from_data([1, 1, WINDOW], window.to_vec());
        let output = self.segmentation.run_one((&input).into(), self.options()).map_err(|error| error.to_string())?;
        let scores: NdTensor<f32, 3> = output.try_into().map_err(|_| "an unknown segmentation model")?;
        if scores.size(2) != WHO.len() {
            return Err("an unknown segmentation model".into());
        }
        let best = |frame: usize| (0..WHO.len()).max_by(|&a, &b| scores[[0, frame, a]].total_cmp(&scores[[0, frame, b]])).unwrap_or(0);
        Ok((0..scores.size(1)).map(|frame| WHO[best(frame)]).collect())
    }

    /// The voice in these bands, or nothing when the model has no answer.
    fn voice(&self, bands: Vec<f32>) -> Result<Option<Vec<f32>>, String> {
        let input = NdTensor::from_data([1, bands.len() / fbank::BANDS, fbank::BANDS], bands);
        let output = self.voice.run_one((&input).into(), self.options()).map_err(|error| error.to_string())?;
        let numbers: NdTensor<f32, 2> = output.try_into().map_err(|_| "an unknown voice model")?;
        let numbers: Vec<f32> = numbers.iter().copied().collect();
        Ok(numbers.iter().all(|value| value.is_finite()).then(|| normalized(&numbers)))
    }
}

struct Voice {
    window: usize,
    /// Its bit in that window.
    who: u8,
    numbers: Vec<f32>,
    clear: bool,
}

/// Listens to one channel. The sound goes in as it comes; who spoke is asked at the end.
pub struct Listener {
    models: Models,
    settings: Settings,
    fbank: Fbank,
    /// What was not looked at for the last time yet, and where in the meeting it begins.
    waiting: Vec<f32>,
    from: usize,
    windows: Vec<Vec<u8>>,
    voices: Vec<Voice>,
}

fn frames_in(samples: usize) -> usize {
    samples.saturating_sub(FIRST_FRAME) / FRAME
}

fn frames_of(seconds: f32) -> usize {
    ((seconds * RATE as f32) / FRAME as f32).round().max(1.0) as usize
}

fn seconds_at(frame: usize) -> f32 {
    (FIRST_FRAME + frame * FRAME) as f32 / RATE as f32
}

impl Listener {
    pub fn new(models: Models, settings: Settings) -> Self {
        Self { models, settings, fbank: Fbank::default(), waiting: Vec::new(), from: 0, windows: Vec::new(), voices: Vec::new() }
    }

    fn step(&self) -> usize {
        // Never past what one look saw.
        frames_of(self.settings.step_seconds).min(frames_in(WINDOW)) * FRAME
    }

    /// So much went by that nobody listened to.
    pub fn skip(&mut self, samples: usize) -> Result<(), String> {
        self.push(&vec![0.0; samples])
    }

    pub fn push(&mut self, audio: &[f32]) -> Result<(), String> {
        self.waiting.extend_from_slice(audio);
        let step = self.step();
        while self.waiting.len() >= WINDOW {
            self.look(WINDOW)?;
            self.waiting[..step].fill(0.0);
            self.waiting.drain(..step);
            self.from += step;
        }
        Ok(())
    }

    /// Looks at the ten seconds that wait, of which only `heard` samples were really heard.
    fn look(&mut self, heard: usize) -> Result<(), String> {
        let window = &self.waiting[..WINDOW];
        let loud = window.chunks(RATE / 10).any(|part| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt() > SILENT);
        let mut who = if loud { self.models.who(window)? } else { Vec::new() };
        who.truncate(frames_in(heard));
        let index = self.windows.len();
        for bit in (0..AT_ONCE).map(|person| 1u8 << person) {
            let alone = who.iter().filter(|now| **now == bit).count();
            if who.iter().filter(|now| **now & bit != 0).count() < frames_of(SHORTEST_SECONDS) {
                continue;
            }
            let clear = alone >= frames_of(CLEAR_SECONDS);
            let frame_at = |sample: usize| sample.saturating_sub(FIRST_FRAME) / FRAME;
            // The middle of each 25 ms decides whose they are.
            let keep = |step: usize| {
                who.get(frame_at(step * fbank::HOP + 200)).is_some_and(|now| if clear { *now == bit } else { now & bit != 0 })
            };
            let steps: Vec<usize> = (0..Fbank::frames(WINDOW)).filter(|step| keep(*step)).collect();
            // From the middle of it: people begin and end over each other.
            let most = (self.settings.most_seconds * RATE as f32 / fbank::HOP as f32) as usize;
            let skip = steps.len().saturating_sub(most) / 2;
            let bands = self.fbank.compute(window, steps.into_iter().skip(skip).take(most));
            if !bands.is_empty()
                && let Some(numbers) = self.models.voice(bands)?
            {
                self.voices.push(Voice { window: index, who: bit, numbers, clear });
            }
        }
        self.windows.push(who);
        Ok(())
    }

    /// Looks at the rest. After it nothing more is pushed.
    pub fn end(&mut self) -> Result<(), String> {
        let rest = self.waiting.len();
        // Whatever is new since the last look: all of it, when there was none.
        if self.windows.is_empty() || rest + self.step() > WINDOW {
            self.waiting.resize(WINDOW, 0.0);
            self.look(rest)?;
        }
        self.waiting.fill(0.0);
        self.waiting.clear();
        Ok(())
    }

    /// Who spoke when, in order.
    pub fn people(&self) -> Vec<Stretch> {
        self.people_with(self.settings)
    }

    /// The same with other settings, but for the step, which cannot change any more.
    pub fn people_with(&self, settings: Settings) -> Vec<Stretch> {
        let mut clear: Vec<&[f32]> = self.voices.iter().filter(|voice| voice.clear).map(|voice| &voice.numbers[..]).collect();
        if clear.is_empty() {
            clear = self.voices.iter().map(|voice| &voice.numbers[..]).collect();
        }
        if clear.is_empty() {
            return Vec::new();
        }
        let every = clear.len().div_ceil(MOST_GROUPED);
        let grouped: Vec<Vec<f32>> = clear.iter().step_by(every).map(|numbers| numbers.to_vec()).collect();
        let step_seconds = self.step() as f32 / RATE as f32 * every as f32;
        let groups = cluster::groups(&grouped, settings.farthest, (settings.least_seconds / step_seconds).ceil().max(1.0) as usize);
        let centers = cluster::centers(&grouped, &groups);

        // Each look votes for each moment it saw; whoever at least half of them heard, spoke.
        let step = self.step() / FRAME;
        let long = self.windows.iter().enumerate().map(|(index, who)| index * step + who.len()).max().unwrap_or(0);
        let mut looks = vec![0u8; long];
        for (index, who) in self.windows.iter().enumerate() {
            looks[index * step..index * step + who.len()].iter_mut().for_each(|count| *count += 1);
        }
        let mut votes = vec![vec![0u8; long]; centers.len()];
        for voice in &self.voices {
            let person = cluster::nearest(&voice.numbers, &centers);
            for (frame, _) in self.windows[voice.window].iter().enumerate().filter(|(_, now)| **now & voice.who != 0) {
                votes[person][voice.window * step + frame] += 1;
            }
        }
        let mut stretches = Vec::new();
        for (person, votes) in votes.iter().enumerate() {
            let speaks = |frame: usize| frame < long && looks[frame] > 0 && votes[frame] * 2 >= looks[frame];
            let mut began = None;
            for frame in 0..=long {
                match (began, speaks(frame)) {
                    (None, true) => began = Some(frame),
                    (Some(first), false) => {
                        stretches.push(Stretch { start: seconds_at(first), end: seconds_at(frame), person });
                        began = None;
                    }
                    _ => {}
                }
            }
        }
        stretches.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut order: Vec<usize> = Vec::new();
        for stretch in &mut stretches {
            stretch.person = order.iter().position(|other| *other == stretch.person).unwrap_or_else(|| {
                order.push(stretch.person);
                order.len() - 1
            });
        }
        stretches
    }
}

/// Farther than this from anyone speaking, words are nobody's.
const NEAR_SECONDS: f32 = 5.0;

/// Whose these words are: whoever speaks during them the longest, or else near them.
pub fn person_at(stretches: &[Stretch], start: f32, end: f32) -> Option<usize> {
    let people = stretches.iter().map(|stretch| stretch.person).max()? + 1;
    let mut during = vec![0.0f32; people];
    for stretch in stretches {
        during[stretch.person] += (stretch.end.min(end) - stretch.start.max(start)).max(0.0);
    }
    let most = (0..people).max_by(|&a, &b| during[a].total_cmp(&during[b])).filter(|&person| during[person] > 0.0);
    let away = |stretch: &Stretch| (stretch.start - end).max(start - stretch.end);
    let near = || stretches.iter().filter(|stretch| away(stretch) <= NEAR_SECONDS).min_by(|a, b| away(a).total_cmp(&away(b)));
    most.or_else(|| near().map(|stretch| stretch.person))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_go_to_whoever_speaks_during_them_or_nearest() {
        let stretch = |start, end, person| Stretch { start, end, person };
        let stretches = [stretch(0.0, 2.0, 0), stretch(1.5, 5.0, 1), stretch(9.0, 10.0, 0)];
        assert_eq!(person_at(&stretches, 0.2, 0.6), Some(0));
        assert_eq!(person_at(&stretches, 1.4, 3.0), Some(1));
        assert_eq!(person_at(&stretches, 5.5, 6.0), Some(1));
        assert_eq!(person_at(&stretches, 8.0, 8.5), Some(0));
        assert_eq!(person_at(&stretches, 20.0, 21.0), None);
        assert_eq!(person_at(&[], 0.0, 1.0), None);
    }

    /// In builds with the models inside, which must hear just what the files do.
    #[cfg(embedded_voices)]
    #[test]
    fn the_models_built_in_are_those_in_the_folder() {
        assert_eq!(Source::find(), Some(Source::Embedded));
        let sound: Vec<f32> = (0..WINDOW).map(|n| ((n * n) as f32 * 1e-6).sin() * 0.3).collect();
        let bands = Fbank::default().compute(&sound, 0..200);
        let [inside, outside] = [Source::Embedded, Source::Folder(env!("YOZMA_VOICES_DIR").into())].map(|source| {
            let models = Models::load(&source).unwrap();
            (models.who(&sound).unwrap(), models.voice(bands.clone()).unwrap())
        });
        assert_eq!(inside, outside);
        assert!(inside.1.is_some());
    }
}
