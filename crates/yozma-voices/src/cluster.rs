//! Which of the voices heard are one person's. Voices are merged closest first, by the centre of
//! what was merged before, until the closest two are too far apart; groups with too little speech
//! are not people and go to whoever they sound most like.
//!
//! Adapted from Anarlog's `pyannote-local` (MIT, see NOTICE.md), which does as pyannote.audio 3 does.

struct Merge {
    left: usize,
    right: usize,
    distance: f32,
}

pub fn normalized(vector: &[f32]) -> Vec<f32> {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm == 0.0 || !norm.is_finite() { vector.to_vec() } else { vector.iter().map(|v| v / norm).collect() }
}

fn distance(left: &[f32], right: &[f32]) -> f32 {
    left.iter().zip(right).map(|(l, r)| (l - r) * (l - r)).sum::<f32>().sqrt()
}

/// Every merge there is, closest first. `voices` are of length one.
fn linkage(voices: &[Vec<f32>]) -> Vec<Merge> {
    let n = voices.len();
    let mut sums = voices.to_vec();
    let mut sizes = vec![1usize; n];
    let mut alive = vec![true; n];
    let mut far = vec![f32::INFINITY; n * n];
    for i in 0..n {
        for j in i + 1..n {
            let d = distance(&voices[i], &voices[j]);
            (far[i * n + j], far[j * n + i]) = (d, d);
        }
    }
    let nearest = |far: &[f32], alive: &[bool], row: usize| {
        (0..n)
            .filter(|&col| col != row && alive[col])
            .map(|col| (col, far[row * n + col]))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((row, f32::INFINITY))
    };
    let mut closest: Vec<(usize, f32)> = (0..n).map(|row| nearest(&far, &alive, row)).collect();
    let mut merges = Vec::with_capacity(n.saturating_sub(1));
    for _ in 1..n {
        let Some(row) = (0..n).filter(|&row| alive[row]).min_by(|&a, &b| closest[a].1.total_cmp(&closest[b].1)) else { break };
        let (other, d) = closest[row];
        let (keep, gone) = (row.min(other), row.max(other));
        merges.push(Merge { left: keep, right: gone, distance: d });
        let dropped = std::mem::take(&mut sums[gone]);
        sums[keep].iter_mut().zip(&dropped).for_each(|(sum, value)| *sum += value);
        sizes[keep] += sizes[gone];
        alive[gone] = false;
        let center = |of: usize| sums[of].iter().map(|v| v / sizes[of] as f32).collect::<Vec<f32>>();
        let here = center(keep);
        for col in (0..n).filter(|&col| col != keep && alive[col]) {
            let d = distance(&here, &center(col));
            (far[keep * n + col], far[col * n + keep]) = (d, d);
        }
        for col in (0..n).filter(|&col| alive[col]) {
            if col == keep || closest[col].0 == keep || closest[col].0 == gone {
                closest[col] = nearest(&far, &alive, col);
            } else if far[col * n + keep] < closest[col].1 {
                closest[col] = (keep, far[col * n + keep]);
            }
        }
    }
    merges
}

/// The group of each voice after the first `count` merges, numbered from 0 as they first appear.
fn cut(voices: usize, merges: &[Merge], count: usize) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..voices).collect();
    let root = |parent: &[usize], mut at: usize| {
        while parent[at] != at {
            at = parent[at];
        }
        at
    };
    for merge in &merges[..count] {
        let (left, right) = (root(&parent, merge.left), root(&parent, merge.right));
        parent[right] = left;
    }
    let mut seen: Vec<usize> = Vec::new();
    (0..voices)
        .map(|voice| {
            let root = root(&parent, voice);
            seen.iter().position(|other| *other == root).unwrap_or_else(|| {
                seen.push(root);
                seen.len() - 1
            })
        })
        .collect()
}

pub fn centers(voices: &[Vec<f32>], groups: &[usize]) -> Vec<Vec<f32>> {
    let count = groups.iter().max().map_or(0, |most| most + 1);
    let mut sums = vec![vec![0.0; voices.first().map_or(0, Vec::len)]; count];
    for (voice, &group) in voices.iter().zip(groups) {
        sums[group].iter_mut().zip(voice).for_each(|(sum, value)| *sum += value);
    }
    let size = |group: usize| groups.iter().filter(|other| **other == group).count().max(1) as f32;
    sums.into_iter().enumerate().map(|(group, sum)| sum.iter().map(|value| value / size(group)).collect()).collect()
}

pub fn nearest(voice: &[f32], centers: &[Vec<f32>]) -> usize {
    (0..centers.len()).min_by(|&a, &b| distance(voice, &centers[a]).total_cmp(&distance(voice, &centers[b]))).unwrap_or(0)
}

/// The group of each voice. `voices` are of length one; nobody has fewer than `least` of them.
pub fn groups(voices: &[Vec<f32>], farthest: f32, least: usize) -> Vec<usize> {
    let merges = linkage(voices);
    let count = merges.iter().position(|merge| merge.distance > farthest).unwrap_or(merges.len());
    let groups = cut(voices.len(), &merges, count);
    let size = |group: usize| groups.iter().filter(|other| **other == group).count();
    let people: Vec<usize> = (0..=groups.iter().copied().max().unwrap_or(0)).filter(|&group| size(group) >= least).collect();
    if people.is_empty() {
        return vec![0; voices.len()];
    }
    let all = centers(voices, &groups);
    let theirs: Vec<Vec<f32>> = people.iter().map(|&group| all[group].clone()).collect();
    voices
        .iter()
        .zip(&groups)
        .map(|(voice, group)| people.iter().position(|other| other == group).unwrap_or_else(|| nearest(voice, &theirs)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(angle: f32) -> Vec<f32> {
        vec![angle.cos(), angle.sin()]
    }

    #[test]
    fn close_voices_are_one_person_and_far_ones_are_not() {
        let voices: Vec<Vec<f32>> = [0.0, 1.5, 0.1, 1.6, 0.05, 1.55].map(at).into();
        assert_eq!(groups(&voices, 0.7, 2), [0, 1, 0, 1, 0, 1]);
        assert_eq!(groups(&voices, 2.0, 2), [0; 6]);
    }

    #[test]
    fn a_voice_heard_too_little_is_nobody_new() {
        let voices: Vec<Vec<f32>> = [0.0, 0.1, 0.05, 1.5, 1.6, 1.55, 2.6].map(at).into();
        assert_eq!(groups(&voices, 0.7, 2), [0, 0, 0, 1, 1, 1, 1]);
        assert_eq!(groups(&voices[..1], 0.7, 2), [0], "someone was heard, however little");
        assert!(groups(&[], 0.7, 2).is_empty());
    }
}
