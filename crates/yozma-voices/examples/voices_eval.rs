//! How often the wrong person is named: recordings with their labels, through the real models.
//!
//!     voices_eval <folder of the models> <step seconds> <a.wav with a.rttm beside it>...
//!
//! Prints the diarization error rate (what was missed, made up, or given to the wrong person, of all
//! that was said, a quarter second around each change left out) for several settings.

use std::path::Path;
use std::time::Instant;
use yozma_voices::{Listener, Models, Settings, Source, Stretch};

const TICKS: f32 = 100.0;

fn read_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    let at = bytes.windows(4).position(|four| four == b"data").unwrap() + 8;
    assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 16_000);
    bytes[at..].as_chunks().0.iter().map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.0).collect()
}

fn read_rttm(path: &Path) -> Vec<Stretch> {
    let mut names: Vec<String> = Vec::new();
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .map(|line| {
            let part: Vec<&str> = line.split_whitespace().collect();
            let person = names.iter().position(|name| name == part[7]).unwrap_or_else(|| {
                names.push(part[7].into());
                names.len() - 1
            });
            let start: f32 = part[3].parse().unwrap();
            Stretch { start, end: start + part[4].parse::<f32>().unwrap(), person }
        })
        .collect()
}

fn ticks(stretches: &[Stretch], long: usize) -> Vec<u32> {
    let mut out = vec![0u32; long];
    for stretch in stretches {
        let (from, to) = ((stretch.start * TICKS) as usize, ((stretch.end * TICKS) as usize).min(long));
        out[from.min(to)..to].iter_mut().for_each(|who| *who |= 1 << stretch.person.min(31));
    }
    out
}

/// Missed, made up, given to the wrong person, and all that was said, in ticks.
fn errors(truth: &[Stretch], said: &[Stretch], long: usize) -> [usize; 4] {
    let (real, ours) = (ticks(truth, long), ticks(said, long));
    let mut counted = vec![true; long];
    for edge in truth.iter().flat_map(|stretch| [stretch.start, stretch.end]) {
        let from = ((edge - 0.25).max(0.0) * TICKS) as usize;
        (from..(((edge + 0.25) * TICKS) as usize).min(long)).for_each(|tick| counted[tick] = false);
    }
    let mut together = [[0usize; 32]; 32];
    for tick in (0..long).filter(|tick| counted[*tick]) {
        for a in (0..32).filter(|a| real[tick] >> a & 1 == 1) {
            (0..32).filter(|b| ours[tick] >> b & 1 == 1).for_each(|b| together[a][b] += 1);
        }
    }
    // Who is who: the pair most often heard together first.
    let mut whose = [None; 32];
    for _ in 0..32 {
        let free = |a: usize, b: usize| !whose.contains(&Some(a)) && whose[b].is_none();
        let best = (0..32 * 32).map(|pair| (pair / 32, pair % 32)).filter(|&(a, b)| free(a, b)).max_by_key(|&(a, b)| together[a][b]);
        match best {
            Some((a, b)) if together[a][b] > 0 => whose[b] = Some(a),
            _ => break,
        }
    }
    let mut sum = [0; 4];
    for tick in (0..long).filter(|tick| counted[*tick]) {
        let (n, m) = (real[tick].count_ones() as usize, ours[tick].count_ones() as usize);
        let right = (0..32).filter(|b| ours[tick] >> b & 1 == 1 && whose[*b].is_some_and(|a: usize| real[tick] >> a & 1 == 1)).count();
        sum[0] += n.saturating_sub(m);
        sum[1] += m.saturating_sub(n);
        sum[2] += n.min(m) - right;
        sum[3] += n;
    }
    sum
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let step_seconds: f32 = args[1].parse().unwrap();
    let mut total = std::collections::BTreeMap::new();
    for path in args[2..].iter().map(Path::new) {
        let (audio, truth) = (read_wav(path), read_rttm(&path.with_extension("rttm")));
        let long = audio.len() * TICKS as usize / 16_000;
        let mut listener = Listener::new(
            Models::load(&Source::Folder(args[0].clone().into())).unwrap(),
            Settings { step_seconds, most_seconds: std::env::var("MOST").map_or(4.0, |most| most.parse().unwrap()), ..Default::default() },
        );
        let began = Instant::now();
        audio.chunks(1_600).for_each(|chunk| listener.push(chunk).unwrap());
        listener.end().unwrap();
        let took = began.elapsed().as_secs_f32();
        let real = truth.iter().map(|stretch| stretch.person).max().unwrap() + 1;
        let seconds = audio.len() as f32 / 16_000.0;
        print!(
            "{:<14} {:>5.0} s, {real} people, {:.1}% of the time spent  |",
            path.file_stem().unwrap().to_string_lossy(),
            seconds,
            100.0 * took / seconds
        );
        for farthest in [0.65, 0.7, 0.75, 0.8, 0.85, 0.9] {
            for least_seconds in [8.0, 12.0, 18.0] {
                let said = listener.people_with(Settings { step_seconds, farthest, least_seconds, ..Default::default() });
                let sum = errors(&truth, &said, long);
                let people = said.iter().map(|stretch| stretch.person + 1).max().unwrap_or(0);
                let rate = |sum: [usize; 4]| 100.0 * (sum[0] + sum[1] + sum[2]) as f32 / sum[3].max(1) as f32;
                print!(" {farthest}/{least_seconds}: {:.1} ({people})", rate(sum));
                let all = total.entry(format!("{farthest}/{least_seconds}")).or_insert(([0; 4], 0, 0));
                (0..4).for_each(|index| all.0[index] += sum[index]);
                all.1 += usize::from(people == real);
                all.2 += 1;
            }
        }
        println!();
    }
    for (name, (sum, right, files)) in total {
        let part = |index: usize| 100.0 * sum[index] as f32 / sum[3].max(1) as f32;
        println!(
            "{name:<10} error {:.1}%  (missed {:.1}, made up {:.1}, wrong person {:.1}); as many people as there were: {right} of {files}",
            part(0) + part(1) + part(2),
            part(0),
            part(1),
            part(2)
        );
    }
}
