// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Frame generation hands over its frames in bursts: with 4x, three come about a millisecond apart
//! and the next one after sixteen. The graphics card shows them evenly, so the gaps in between say
//! nothing, and only the time of a whole burst counts. Each of its frames gets an equal share.
use std::collections::VecDeque;

/// Frames that say how long the gap between two bursts is.
const KNOWN: usize = 32;
/// The least that says anything about it.
const ENOUGH: usize = 8;
/// The gap is the frame time that this many of them stay below. With 6x, every sixth frame is long.
/// A few stutters among them are not enough to pass for it.
const BELOW: usize = 27;
/// A burst that takes up to this many gaps took as long as the game always needs for a frame of its
/// own, also when it came without generated ones. So it is no stutter.
const USUAL: f64 = 1.6;
/// A frame that took less than this part of the gap came in the same burst as the one before.
const SHORT: f64 = 0.4;

#[derive(Default)]
pub struct Pace {
    /// Frames in a burst at most, which is 1 or less without frame generation.
    most: usize,
    recent: VecDeque<f64>,
    /// The time between two bursts, as far as it is known.
    gap: f64,
    burst: Vec<f64>,
}

impl Pace {
    pub fn set(&mut self, most: usize) {
        self.most = most;
    }

    /// Takes in the seconds of a frame, and passes on those that are certain, each with whether its
    /// burst took as long as usual. Nothing is lost or added in all.
    pub fn add(&mut self, seconds: f64, mut each: impl FnMut(f64, bool)) {
        if self.most < 2 {
            self.end(&mut each);
            self.know(seconds);
            return each(seconds, false);
        }
        let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
        // Until enough is known, every frame stands for itself.
        let below = sorted.len() * BELOW / KNOWN;
        let gap = if sorted.len() < ENOUGH { 0.0 } else { *sorted.select_nth_unstable_by(below, f64::total_cmp).1 };
        if seconds >= gap * SHORT {
            self.end(&mut each);
        }
        self.gap = gap;
        self.burst.push(seconds);
        if self.burst.len() >= self.most {
            self.end(&mut each);
        }
        self.know(seconds);
    }

    /// Learns how long the gaps are, also before frames are generated.
    fn know(&mut self, seconds: f64) {
        self.recent.push_back(seconds);
        if self.recent.len() > KNOWN {
            self.recent.pop_front();
        }
    }

    /// Passes on the last burst.
    pub fn end(&mut self, mut each: impl FnMut(f64, bool)) {
        let all = self.burst.iter().sum::<f64>();
        let (share, usual) = (all / self.burst.len().max(1) as f64, all <= self.gap * USUAL);
        self.burst.drain(..).for_each(|_| each(share, usual));
    }
}

/// The number in for example "DLSS 4x", and 1 without one.
pub fn number(maker: &str) -> usize {
    maker.rsplit(' ').next().and_then(|t| t.strip_suffix('x')?.parse().ok()).unwrap_or(1).min(9)
}

/// Does the same with the frames of a recording, in microseconds. Returns which of them took as long
/// as usual, or nothing if no frames were generated.
pub fn even(frames: &mut [u32], most: usize) -> Vec<bool> {
    let mut usual = vec![];
    if most < 2 {
        return usual;
    }
    let (mut pace, mut out, mut left) = (Pace::default(), Vec::with_capacity(frames.len()), 0.0);
    pace.set(most);
    let mut add = |micros: f64, fine: bool| {
        usual.push(fine);
        // What is cut off goes to the next frame, so that the length stays the same.
        let whole = (micros + left + 1e-3).floor();
        left += micros - whole;
        out.push(whole as u32);
    };
    frames.iter().take(KNOWN).for_each(|&f| pace.know(f64::from(f)));
    frames.iter().for_each(|&f| pace.add(f64::from(f), &mut add));
    let cut = pace.burst.len();
    pace.end(&mut add);
    frames.copy_from_slice(&out);
    // The recording mostly ends within a burst. What there is of it goes together with the one before.
    let from = if cut > 0 { frames.len().saturating_sub(cut + most) } else { frames.len() };
    let last = &mut frames[from..];
    let (count, sum) = (last.len().max(1) as u64, last.iter().map(|&f| u64::from(f)).sum::<u64>());
    last.iter_mut().zip(0..).for_each(|(f, i)| *f = (sum / count) as u32 + u32::from(i < sum % count));
    usual
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(most: usize, frames: &[f64]) -> Vec<f64> {
        judged(most, frames).0
    }

    fn judged(most: usize, frames: &[f64]) -> (Vec<f64>, Vec<bool>) {
        let (mut p, mut out, mut usual) = (Pace::default(), vec![], vec![]);
        p.set(most);
        let mut add = |s, u| {
            out.push(s);
            usual.push(u);
        };
        frames.iter().for_each(|&f| p.add(f, &mut add));
        p.end(&mut add);
        assert!((out.iter().sum::<f64>() - frames.iter().sum::<f64>()).abs() < 1e-6, "no time is lost");
        assert_eq!(out.len(), frames.len());
        (out, usual)
    }

    /// Bursts of `times` frames that take 17 in all.
    fn bursts(times: usize) -> Vec<f64> {
        (0..60 * times).map(|i| if i % times == 0 { 18.0 - times as f64 } else { 1.0 }).collect()
    }

    #[test]
    fn a_burst_is_as_even_as_it_looks() {
        for times in 2..=6 {
            let out = run(times, &bursts(times));
            let share = 17.0 / times as f64;
            assert!(out[40..].iter().all(|o| (o - share).abs() < 1e-9), "{times}x: {out:?}");
            // The number can also be higher than what runs now.
            assert!(run(6, &bursts(times))[40..].iter().all(|o| (o - share).abs() < 1e-9), "{times}x as 6x");
        }
    }

    #[test]
    fn a_real_stutter_stays_one() {
        let mut frames = bursts(4);
        frames[120] = 150.0;
        let out = run(4, &frames);
        assert_eq!(out.iter().filter(|&&o| o > 30.0).count(), 4, "its burst took far longer than the others");
        // When frames already come evenly, nothing is shared out.
        let mut even = vec![4.0; 200];
        (even[100], even[150]) = (90.0, 300.0);
        assert_eq!(run(4, &even), even);
    }

    #[test]
    fn a_frame_without_generated_ones_is_as_long_as_always() {
        let mut frames = bursts(4);
        // One comes alone, and later the game stops generating frames, as in a menu.
        frames.insert(100, 15.0);
        frames.truncate(161);
        frames.extend([16.0; 60]);
        let (out, usual) = judged(4, &frames);
        let long: Vec<usize> = (40..out.len()).filter(|&i| out[i] > 10.0).collect();
        assert!(long.len() > 55 && long.iter().all(|&i| usual[i]), "{out:?}");
        frames[130] = 60.0;
        let (out, usual) = judged(4, &frames);
        assert!((40..out.len()).any(|i| out[i] > 10.0 && !usual[i]), "and one that took four times as long is not");
        assert!(judged(1, &frames).1.iter().all(|u| !u), "nobody knows without frame generation");
    }

    #[test]
    fn nothing_changes_without_frame_generation() {
        assert_eq!(run(1, &bursts(4)), bursts(4));
        let mut frames = vec![1000, 1000, 1000, 15_000].repeat(50);
        let same = frames.clone();
        for maker in ["", "Off", "DLSS", "max", "1x"] {
            assert!(even(&mut frames, number(maker)).is_empty());
            assert_eq!(frames, same, "{maker}");
        }
        assert_eq!(even(&mut frames, number("DLSS 4x")).len(), same.len());
        assert!(frames.iter().skip(3).all(|f| (4000..=7000).contains(f)), "{frames:?}");
        assert_eq!(frames.iter().sum::<u32>(), same.iter().sum());
        // Any length, also shorter than a burst.
        for n in 0..40 {
            let mut few = same[..n].to_vec();
            even(&mut few, 4);
            assert_eq!((few.len(), few.iter().sum::<u32>()), (n, same[..n].iter().sum()));
        }
    }
}
