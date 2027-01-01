// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Finds stutters in a recording and what lines up with them. Nothing here touches Windows,
//! so every rule is tested with made-up games that have a known answer.
use crate::loading;
use crate::model::{CAUSES, Cause, Facts, SAMPLES, Session, Stutter};
use crate::record::{App, Look, Recording};
use crate::sensors::Reading;

/// How many times slower than normal, and by how many milliseconds, a stutter has to be.
pub const LIMITS: [(f32, f32); 3] = [(3.5, 16.0), (2.5, 8.0), (1.8, 5.0)];

const WINDOW: usize = 101;
/// Slow frames this close together, in seconds, are one stutter.
const JOIN: f32 = 0.25;
/// Seconds of play that say enough to report on.
pub const SHORTEST: f32 = 20.0;

/// Watches frame times go by and spots the ones that are far from the recent normal.
pub struct Spotter {
    limits: (f32, f32),
    recent: Vec<f32>,
    sorted: Vec<f32>,
    next: usize,
}

impl Spotter {
    pub fn new(sensitivity: u8) -> Self {
        let limits = LIMITS[(sensitivity as usize).min(LIMITS.len() - 1)];
        Self { limits, recent: Vec::with_capacity(WINDOW), sorted: Vec::with_capacity(WINDOW), next: 0 }
    }

    pub fn normal(&self) -> Option<f32> {
        (self.sorted.len() >= 30).then(|| self.sorted[self.sorted.len() / 2])
    }

    /// Starts again, for a new normal.
    pub fn forget(&mut self) {
        (self.next, self.recent, self.sorted) = (0, Vec::with_capacity(WINDOW), Vec::with_capacity(WINDOW));
    }

    pub fn slow(&mut self, ms: f32) -> bool {
        let slow = self.normal().is_some_and(|n| ms >= n * self.limits.0 && ms >= n + self.limits.1);
        let place = |s: &[f32], v: f32| s.partition_point(|&o| o < v);
        if self.recent.len() < WINDOW {
            self.recent.push(ms);
            self.sorted.insert(place(&self.sorted, ms), ms);
        } else {
            let old = std::mem::replace(&mut self.recent[self.next], ms);
            self.next = (self.next + 1) % WINDOW;
            // Only what lies between the old and the new value has to move.
            let (from, to) = (place(&self.sorted, old), place(&self.sorted, ms));
            if to > from {
                self.sorted.copy_within(from + 1..to, from);
                self.sorted[to - 1] = ms;
            } else {
                self.sorted.copy_within(to..from, to + 1);
                self.sorted[to] = ms;
            }
        }
        slow
    }
}

/// A stutter's first and last moment in seconds, and its slowest frame in milliseconds.
#[derive(Clone, Copy, Debug)]
struct Event {
    from: f32,
    to: f32,
    ms: f32,
}

/// Loading frames are not even used to learn what is normal.
fn events(rec: &Recording, loading: &[(f32, f32)], sensitivity: u8) -> Vec<Event> {
    let mut spotter = Spotter::new(sensitivity);
    let mut found: Vec<Event> = vec![];
    let mut at = 0f64;
    for (i, &f) in rec.frames.iter().enumerate() {
        let ms = f as f32 / 1000.0;
        let from = at as f32;
        at += f64::from(f) / 1e6;
        let usual = rec.usual.get(i).is_some_and(|&u| u);
        if !loading::touches(loading, from, at as f32) && spotter.slow(ms) && !usual {
            match found.last_mut().filter(|e| from - e.to <= JOIN) {
                Some(e) => (e.to, e.ms) = (at as f32, e.ms.max(ms)),
                None => found.push(Event { from, to: at as f32, ms }),
            }
        }
    }
    found
}

fn median(mut v: Vec<f32>) -> f32 {
    v.retain(|x| !x.is_nan());
    if v.is_empty() {
        return f32::NAN;
    }
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Average frame rate over the slowest part of the frames, such as 0.01 for the "1% low".
/// Changes their order, but only as far as needed to find that part.
fn low(frames: &mut [u32], part: f64) -> u32 {
    let n = ((frames.len() as f64 * part) as usize).max(1);
    let from = frames.len().saturating_sub(n);
    if from > 0 {
        frames.select_nth_unstable(from);
    }
    let total: u64 = frames[from..].iter().map(|&f| u64::from(f)).sum();
    rate(n, total)
}

fn rate(frames: usize, micros: u64) -> u32 {
    if micros == 0 { 0 } else { (frames as f64 * 1e6 / micros as f64).round() as u32 }
}

/// What this game looks like when nothing is wrong.
struct Usual {
    r: Reading,
    /// Median CPU and disk use of every named program.
    apps: Vec<(f32, f32)>,
    frame: f32,
}

/// The figures around one moment.
struct Moment<'a> {
    samples: &'a [(f32, Reading)],
    looks: &'a [Look],
    frames: &'a Frames<'a>,
    /// The seconds whose frames show how fast the game ran around it.
    span: (f32, f32),
}

struct Sign {
    cause: Cause,
    note: String,
    tip: String,
    app: String,
    /// For the table of evidence.
    proof: String,
}

fn between<T>(list: &[T], at: impl Fn(&T) -> f32, from: f32, to: f32) -> &[T] {
    let (a, b) = (list.partition_point(|v| at(v) < from), list.partition_point(|v| at(v) <= to));
    &list[a..b.max(a)]
}

impl Moment<'_> {
    fn max(&self, f: impl Fn(&Reading) -> f32) -> f32 {
        self.samples.iter().map(|s| f(&s.1)).fold(f32::NAN, f32::max)
    }
    fn min(&self, f: impl Fn(&Reading) -> f32) -> f32 {
        self.samples.iter().map(|s| f(&s.1)).fold(f32::NAN, f32::min)
    }

    /// The program that rose furthest above its own normal, if one did.
    fn culprit(&self, usual: &Usual) -> Option<(App, bool)> {
        let mut best: Option<(App, bool, f32)> = None;
        for a in self.looks.iter().flat_map(|l| &l.apps) {
            let (cpu, io) = usual.apps[a.name as usize];
            let (by_cpu, by_io) = ((a.cpu - cpu) / 8.0, (a.io - io) / 80.0);
            let cpu_led = by_cpu >= by_io;
            let score = if cpu_led { by_cpu } else { by_io };
            let rose = if cpu_led { a.cpu >= cpu * 3.0 } else { a.io >= io * 3.0 };
            if score >= 1.0 && rose && best.is_none_or(|b| score > b.2) {
                best = Some((*a, cpu_led, score));
            }
        }
        best.map(|b| (b.0, b.1))
    }

    /// Whether one cause's evidence is present. A figure that is missing (`NAN`) never counts.
    fn sign(&self, cause: Cause, usual: &Usual, names: &[String]) -> Option<Sign> {
        let u = &usual.r;
        let sign = |note: String, tip: &str, proof: String| Some(Sign { cause, note, tip: tip.into(), app: String::new(), proof });
        match cause {
            Cause::Background => {
                let (app, by_cpu) = self.culprit(usual)?;
                let name = &names[app.name as usize];
                let (cpu, io) = usual.apps[app.name as usize];
                let (note, proof) = if by_cpu {
                    (format!("{name} jumped to about {:.0}% CPU.", app.cpu), format!("CPU use {cpu:.0}% to {:.0}%", app.cpu))
                } else {
                    (format!("{name} moved {:.0} MB/s of files.", app.io), format!("{io:.0} to {:.0} MB/s", app.io))
                };
                sign(note, &tip_for(name), proof).map(|s| Sign { app: name.clone(), ..s })
            }
            Cause::VideoMemory => {
                let full = self.max(|r| r.vram / r.vram_size) * 100.0;
                let spill = self.max(|r| r.spill);
                (full >= 94.0 && spill >= u.spill + 0.1).then_some(())?;
                sign(
                    format!("Video memory reached {full:.0}% and spilled into RAM."),
                    "Try lowering texture quality one step.",
                    format!("Reached {full:.0}%"),
                )
            }
            Cause::Ram => {
                let full = self.max(|r| r.ram / r.ram_size) * 100.0;
                let paging = self.max(|r| r.paging);
                (full >= 92.0 && paging >= (u.paging * 4.0).max(20.0)).then_some(())?;
                sign(
                    format!("RAM was {full:.0}% full and Windows used the disk instead."),
                    "Try closing other apps before you play.",
                    format!("{full:.0}% full"),
                )
            }
            Cause::Storage => {
                let wait = self.max(|r| r.disk_wait);
                (wait >= (u.disk_wait * 4.0).max(20.0) && self.max(|r| r.disk) >= 1.0).then_some(())?;
                sign(
                    format!("The disk took {wait:.0} ms to answer."),
                    "Try moving the game to a faster drive.",
                    format!("{wait:.0} ms waits"),
                )
            }
            Cause::GpuHeat => {
                let (temp, clock) = (self.max(|r| r.gpu_temp), self.min(|r| r.gpu_ghz));
                (temp >= 83.0 && clock <= u.gpu_ghz * 0.9 && self.max(|r| r.gpu) >= 70.0).then_some(())?;
                sign(
                    format!("The GPU reached {temp:.0}° and slowed to {clock:.1} GHz."),
                    "Try cleaning the fans or improving airflow.",
                    format!("{temp:.0}°, {clock:.1} GHz"),
                )
            }
            Cause::CpuSlow => {
                let clock = self.min(|r| r.cpu_ghz);
                (clock <= u.cpu_ghz * 0.85 && self.max(|r| r.cpu) >= u.cpu * 0.8).then_some(())?;
                sign(
                    format!("The CPU slowed from {:.1} to {clock:.1} GHz.", u.cpu_ghz),
                    "Heat or a power limit can cause this.",
                    format!("{:.1} to {clock:.1} GHz", u.cpu_ghz),
                )
            }
            Cause::Cpu => {
                let (cpu, core) = (self.max(|r| r.cpu), self.max(|r| r.core));
                let full = cpu >= 92.0 && cpu >= u.cpu + 3.0;
                let one = core >= 97.0 && core >= u.core + 3.0;
                ((full || one) && self.min(|r| r.gpu) <= u.gpu - 10.0).then_some(())?;
                let (what, value) = if full { ("The CPU", cpu) } else { ("One CPU core", core) };
                sign(
                    format!("{what} reached {value:.0}% while the GPU waited."),
                    "Try lowering crowd or view distance settings.",
                    format!("{value:.0}%, GPU waiting"),
                )
            }
            Cause::Gpu => {
                let gpu = self.max(|r| r.gpu);
                (gpu >= 97.0 && self.frames.around(self.span.0, self.span.1) >= usual.frame * 1.3).then_some(())?;
                sign(
                    "The GPU was full and every frame got slower.".into(),
                    "Try lowering resolution or shadows.",
                    format!("{gpu:.0}% during slow parts"),
                )
            }
            Cause::Unclear => None,
        }
    }
}

fn tip_for(name: &str) -> String {
    let lower = name.to_lowercase();
    match () {
        _ if lower.starts_with("searchindexer") || lower.starts_with("searchprotocol") => {
            "Try pausing Windows search indexing.".into()
        }
        _ if lower == "msmpeng.exe" => "Windows was scanning. Try a scan when you are not playing.".into(),
        _ if lower == "tiworker.exe" || lower == "trustedinstaller.exe" => "Windows was updating. Let it finish first.".into(),
        _ if lower == "memory compression" => "RAM was filling up. Try closing other apps first.".into(),
        _ => format!("Try closing {} while you play.", name.strip_suffix(".exe").unwrap_or(name)),
    }
}

/// Median time of the frames around a moment, and the frame count before each second.
struct Frames<'a> {
    list: &'a [u32],
    ends: Vec<f32>,
}

impl Frames<'_> {
    fn around(&self, from: f32, to: f32) -> f32 {
        let (a, b) = (self.ends.partition_point(|&t| t < from), self.ends.partition_point(|&t| t <= to));
        median(self.list[a..b.max(a)].iter().map(|&f| f as f32 / 1000.0).collect())
    }
}

pub fn analyse(rec: &Recording, title: &str, sensitivity: u8) -> Session {
    let mut loading = loading::of(rec);
    let mut at = 0f64;
    let ends: Vec<f32> = rec
        .frames
        .iter()
        .map(|&f| {
            at += f64::from(f) / 1e6;
            at as f32
        })
        .collect();
    let total = at as f32;
    // With so little play left there is no usual to go by, so everything counts.
    if total - loading::length(&loading) < SHORTEST {
        loading.clear();
    }
    let loads = |from: f32, to: f32| loading::touches(&loading, from, to);
    let events = events(rec, &loading, sensitivity);
    let frames = Frames { list: &rec.frames, ends };
    let play: Vec<u32> = {
        let own = |(&f, &end): (&u32, &f32)| (!loads(end - f as f32 / 1e6, end)).then_some(f);
        rec.frames.iter().zip(&frames.ends).filter_map(own).collect()
    };

    let near = |t: f32| {
        let i = events.partition_point(|e| e.to < t - 1.25);
        events.get(i).is_some_and(|e| e.from <= t + 1.25)
    };
    let near = |t: f32| near(t) || loads(t - 0.25, t + 0.25);
    let usual = usual(rec, &play, &near);
    let moment = |from: f32, to: f32| Moment {
        samples: between(&rec.samples, |s| s.0, from - 0.3, to + 0.5),
        // A look covers the second before it.
        looks: between(&rec.looks, |l| l.at, from, to + 1.1),
        frames: &frames,
        span: (from - 1.0, to + 1.0),
    };

    // How often each sign also shows up while the game runs well.
    let probes: Vec<f32> = {
        let step = (total / 300.0).max(1.0);
        (1..).map(|i| i as f32 * step).take_while(|&t| t < total).filter(|&t| !near(t)).collect()
    };
    let false_rate = CAUSES.map(|c| {
        let hits = probes.iter().filter(|&&t| moment(t, t).sign(c, &usual, &rec.names).is_some()).count();
        if probes.is_empty() { 0.0 } else { hits as f32 / probes.len() as f32 }
    });

    let place = |t: f32| ((t / total.max(0.001) * SAMPLES as f32) as usize).min(SAMPLES - 1);
    let mut proofs: Vec<(Cause, String, f32)> = vec![];
    let stutters: Vec<Stutter> = events
        .iter()
        .map(|e| {
            let m = moment(e.from, e.to);
            // A sign that is there a quarter of the time anyway explains nothing.
            let sign = CAUSES.iter().filter(|&&c| false_rate[c as usize] <= 0.25);
            let sign = sign.filter_map(|&c| m.sign(c, &usual, &rec.names)).next().unwrap_or_else(|| Sign {
                cause: Cause::Unclear,
                note: "Nothing measured changed.".into(),
                tip: "Record again to see if it repeats.".into(),
                app: String::new(),
                proof: String::new(),
            });
            if sign.cause != Cause::Unclear {
                match proofs.iter_mut().find(|p| p.0 == sign.cause) {
                    Some(p) if p.2 < e.ms => (p.1, p.2) = (sign.proof, e.ms),
                    Some(_) => {}
                    None => proofs.push((sign.cause, sign.proof, e.ms)),
                }
            }
            let (second, ms) = (e.from as u32, e.ms.round() as u32);
            Stutter { at: place(e.from), second, ms, cause: sign.cause, note: sign.note, tip: sign.tip, app: sign.app }
        })
        .collect();

    let count = |c: Cause| stutters.iter().filter(|s| s.cause == c).count();
    proofs.sort_by_key(|p| std::cmp::Reverse(count(p.0)));
    let evidence = proofs
        .into_iter()
        .map(|(c, proof, _)| {
            let strong = false_rate[c as usize] <= 0.03 && count(c) > 1;
            [c.name().into(), proof, if strong { "Strong" } else { "Likely" }.into()]
        })
        .collect();

    let mut frame_ms = vec![0f32; SAMPLES];
    for (f, end) in rec.frames.iter().zip(&frames.ends) {
        let ms = *f as f32 / 1000.0;
        let spot = &mut frame_ms[place(end - ms / 1000.0)];
        *spot = spot.max(ms);
    }
    // A long frame can cover several places. Those show the frame that covers them.
    for i in 1..SAMPLES {
        if frame_ms[i] == 0.0 {
            frame_ms[i] = frame_ms[i - 1];
        }
    }
    let mut slowest = play.clone();
    Session {
        title: title.into(),
        seconds: total.round() as u32,
        boost: boost(&rec.boost),
        loading: loading::length(&loading).round() as u32,
        average: rate(play.len(), play.iter().map(|&f| u64::from(f)).sum()),
        low: low(&mut slowest, 0.01),
        low01: low(&mut slowest, 0.001),
        frame_ms,
        lanes: lanes(rec, total),
        stutters,
        evidence,
        apps: unusual(rec, &usual),
        facts: facts(rec, &usual, play, &loads),
        errors: rec.errors.clone(),
    }
}

/// What suggestions are made from. `play` is the frames without loading.
fn facts(rec: &Recording, usual: &Usual, mut play: Vec<u32>, loads: &impl Fn(f32, f32) -> bool) -> Facts {
    let mut part = |p: f32| {
        let at = (play.len() as f32 * p) as usize;
        if play.is_empty() { 0.0 } else { *play.select_nth_unstable(at).1 as f32 }
    };
    let (fast, mid, slow) = (part(0.1), part(0.5), part(0.9));
    // One high reading can be chance, so the highest twentieth is left out.
    let mut vram: Vec<f32> = rec.samples.iter().filter(|s| !loads(s.0, s.0)).map(|s| s.1.vram / s.1.vram_size * 100.0).filter(|v| v.is_finite()).collect();
    let high = vram.len() * 19 / 20;
    let vram = if vram.is_empty() { f32::NAN } else { *vram.select_nth_unstable_by(high, f32::total_cmp).1 };
    let [upscaler, maker] = known(&rec.boost);
    let times = maker.rsplit(' ').next().and_then(|t| t.strip_suffix('x')?.parse().ok()).unwrap_or(1.0);
    Facts {
        gpu: usual.r.gpu,
        gpu_temp: usual.r.gpu_temp,
        gpu_ghz: usual.r.gpu_ghz,
        cpu_ghz: usual.r.cpu_ghz,
        ram: usual.r.ram / usual.r.ram_size * 100.0,
        core: usual.r.core,
        vram,
        vram_size: usual.r.vram_size,
        held: if slow > 0.0 { (1e6 / slow) as u32 } else { 0 },
        steady: fast >= mid * 0.93 && slow <= mid * 1.07,
        upscaler,
        maker,
        times,
    }
}

/// The upscaler and the frame generation in a recording, as far as it can be trusted. The text is
/// from a file, so it is kept short.
fn known([upscaler, maker]: &[String; 2]) -> [String; 2] {
    let clean = |s: &str| s.chars().filter(|&c| crate::font::has(c)).take(20).collect();
    // Version 0.3.0 noted every upscaler that a game had loaded, such as "FSR, DLSS, XeSS". Which one
    // was in use is not known then, and neither is who made the other frames. Only their number was measured.
    if upscaler.contains(',') {
        let sure = |t: &&str| t.ends_with('x') || *t == "Off";
        return [String::new(), clean(maker.rsplit(' ').next().filter(sure).unwrap_or(""))];
    }
    [clean(upscaler), clean(maker)]
}

/// The upscaler and the frame generation in words.
fn boost(noted: &[String; 2]) -> [String; 2] {
    let word = |s: &str, what: &str| if s.is_empty() || s == "Off" { String::new() } else { format!("{s} {what}") };
    let [upscaler, maker] = known(noted);
    [word(&upscaler, "upscaling"), word(&maker, "frame gen")]
}

/// `play` is the frames without loading.
fn usual(rec: &Recording, play: &[u32], near: &impl Fn(f32) -> bool) -> Usual {
    let mut calm: Vec<&Reading> = rec.samples.iter().filter(|s| !near(s.0)).map(|s| &s.1).collect();
    if calm.len() < 8 {
        calm = rec.samples.iter().map(|s| &s.1).collect();
    }
    let mid = |f: fn(&Reading) -> f32| median(calm.iter().map(|r| f(r)).collect());
    let r = Reading {
        cpu: mid(|r| r.cpu),
        core: mid(|r| r.core),
        gpu: mid(|r| r.gpu),
        cpu_ghz: mid(|r| r.cpu_ghz),
        gpu_ghz: mid(|r| r.gpu_ghz),
        gpu_temp: mid(|r| r.gpu_temp),
        gpu_power: mid(|r| r.gpu_power),
        vram: mid(|r| r.vram),
        vram_size: mid(|r| r.vram_size),
        spill: mid(|r| r.spill),
        ram: mid(|r| r.ram),
        ram_size: mid(|r| r.ram_size),
        disk: mid(|r| r.disk),
        disk_wait: mid(|r| r.disk_wait),
        paging: mid(|r| r.paging),
    };
    let mut quiet: Vec<&Look> = rec.looks.iter().filter(|l| !near(l.at) && !near(l.at - 1.0)).collect();
    if quiet.len() < 4 {
        quiet = rec.looks.iter().collect();
    }
    let mut use_of = vec![(vec![], vec![]); rec.names.len()];
    for a in quiet.iter().flat_map(|l| &l.apps) {
        use_of[a.name as usize].0.push(a.cpu);
        use_of[a.name as usize].1.push(a.io);
    }
    let apps = use_of
        .into_iter()
        .map(|(mut cpu, mut io)| {
            // Idle programs are not recorded, so the seconds they are missing from count as none.
            cpu.resize(quiet.len().max(cpu.len()).max(1), 0.0);
            io.resize(cpu.len(), 0.0);
            (median(cpu), median(io))
        })
        .collect();
    Usual { r, apps, frame: median(play.iter().map(|&f| f as f32 / 1000.0).collect()) }
}

/// CPU, GPU, GPU temperature, video memory and RAM in `SAMPLES` even steps. Each step keeps
/// its highest value, or the lowest for the GPU, so that a short spike or drop stays visible.
fn lanes(rec: &Recording, total: f32) -> [Vec<f32>; 5] {
    let mut lanes: [Vec<f32>; 5] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
    let last = rec.samples.len().saturating_sub(1);
    let step = total / SAMPLES as f32;
    for i in 0..SAMPLES {
        let from = rec.samples.partition_point(|s| s.0 < i as f32 * step).min(last);
        let to = rec.samples.partition_point(|s| s.0 < (i + 1) as f32 * step).max(from + 1);
        let mut best = [f32::NAN; 5];
        for (_, r) in rec.samples.get(from..to).unwrap_or(&[]) {
            let now = [r.cpu, r.gpu, r.gpu_temp, r.vram / r.vram_size * 100.0, r.ram / r.ram_size * 100.0];
            for (k, (b, v)) in best.iter_mut().zip(now).enumerate() {
                *b = if k == 1 { b.min(v) } else { b.max(v) };
            }
        }
        lanes.iter_mut().zip(best).for_each(|(l, v)| l.push(v));
    }
    lanes
}

/// Programs that peaked far above their normal: name, usual, peak and RAM.
fn unusual(rec: &Recording, usual: &Usual) -> Vec<[String; 4]> {
    let mut peaks = vec![(0f32, 0f32); rec.names.len()];
    for a in rec.looks.iter().flat_map(|l| &l.apps) {
        let p = &mut peaks[a.name as usize];
        *p = (p.0.max(a.cpu), p.1.max(a.ram));
    }
    let mut found: Vec<usize> =
        (0..peaks.len()).filter(|&i| peaks[i].0 >= 8.0 && peaks[i].0 >= usual.apps[i].0 * 3.0).collect();
    found.sort_by(|&a, &b| peaks[b].0.total_cmp(&peaks[a].0));
    let row = |i: usize| {
        let (cpu, ram) = peaks[i];
        [rec.names[i].clone(), format!("{:.0}%", usual.apps[i].0), format!("{cpu:.0}%"), size(ram)]
    };
    found.into_iter().map(row).collect()
}

/// Megabytes as people say them.
pub fn size(mb: f32) -> String {
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upscaling_and_frame_generation_become_words() {
        let words = |a: &str, b: &str| boost(&[a.into(), b.into()]);
        assert_eq!(words("DLSS", "DLSS 2x"), ["DLSS upscaling", "DLSS 2x frame gen"]);
        assert_eq!([words("FSR", "Off"), words("", "2x"), words("", "")], [["FSR upscaling", ""], ["", "2x frame gen"], ["", ""]]);
        // Recordings of 0.3.0 can hold a list, which does not say what was in use.
        assert_eq!(words("FSR, DLSS, XeSS", "XeSS 3x"), ["", "3x frame gen"]);
        assert_eq!([words("FSR, DLSS", "Off"), words("FSR, DLSS", "XeSS"), words("FSR, DLSS", "")], [["", ""]; 3]);
    }
    #[test]
    fn facts_are_how_the_game_usually_ran() {
        let mut rec = game(|_, _, r, _| (r.gpu, r.vram, r.vram_size) = (71.0, 9.0, 12.0));
        rec.boost = ["DLSS".into(), "DLSS 4x".into()];
        let f = analyse(&rec, "", 1).facts;
        assert_eq!((f.gpu, f.vram, f.steady, f.times), (71.0, 75.0, true, 4.0));
        assert!((97..=100).contains(&f.held), "{}", f.held);
        // Every fifth frame takes twice as long.
        rec.frames.iter_mut().step_by(5).for_each(|f| *f *= 2);
        rec.boost = ["FSR, DLSS".into(), "XeSS 3x".into()];
        let f = analyse(&rec, "", 1).facts;
        assert_eq!((f.steady, f.times, f.upscaler.as_str(), f.maker.as_str()), (false, 3.0, "", "3x"));
        assert!((48..=50).contains(&f.held), "{}", f.held);
        let f = analyse(&Recording::default(), "", 1).facts;
        assert!(f.gpu.is_nan() && f.vram.is_nan() && f.held == 0);
    }
    use crate::record::tests::reading;

    /// Five minutes at 100 FPS with a stutter every 30 seconds. `f` changes the figures: it gets
    /// the second and whether a stutter is happening.
    fn game(f: impl Fn(f32, bool, &mut Reading, &mut Vec<App>)) -> Recording {
        let mut rec = Recording { game: "Test".into(), names: vec!["bad.exe".into(), "browser.exe".into()], ..Default::default() };
        let busy = |t: f32| t > 20.0 && (t % 30.0) < 1.0;
        let mut t = 0f64;
        let mut hit = false;
        while t < 300.0 {
            let start = busy(t as f32 - 0.4) && !std::mem::replace(&mut hit, busy(t as f32 - 0.4));
            hit &= busy(t as f32 - 0.4);
            let micros = if start { 60_000 } else { 9_800 + (t * 1000.0) as u32 % 400 };
            rec.frames.push(micros);
            t += f64::from(micros) / 1e6;
        }
        for i in 0..1200 {
            let at = i as f32 / 4.0;
            let (mut r, mut apps) = (reading(), vec![]);
            f(at, busy(at), &mut r, &mut apps);
            rec.samples.push((at, r));
        }
        for i in 1..300 {
            let (mut r, mut apps) = (reading(), vec![App { name: 1, cpu: 3.0, io: 0.1, ram: 2400.0 }]);
            f(i as f32, busy(i as f32 - 0.5), &mut r, &mut apps);
            rec.looks.push(Look { at: i as f32, game_ram: 8000.0, apps });
        }
        rec
    }

    fn only_cause(rec: &Recording) -> (Cause, String) {
        let s = analyse(rec, "Test", 1);
        assert_eq!(s.stutters.len(), 9, "{:?}", s.stutters.iter().map(|s| s.second).collect::<Vec<_>>());
        let first = s.stutters[0].cause;
        assert!(s.stutters.iter().all(|e| e.cause == first), "{:?}", s.stutters.iter().map(|s| s.cause).collect::<Vec<_>>());
        (first, s.evidence.first().map_or(String::new(), |e| e[2].clone()))
    }

    fn strong(cause: Cause) -> (Cause, String) {
        (cause, "Strong".into())
    }

    #[test]
    fn shortcuts_give_the_same_figures_as_sorting() {
        let mut spotter = Spotter::new(1);
        let mut seed = 7u32;
        let mut all: Vec<u32> = vec![];
        for _ in 0..2000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // Few different values, so that many are equal.
            all.push(4000 + (seed >> 16) % 40 * 250);
            spotter.slow(*all.last().unwrap() as f32 / 1000.0);
            let mut recent: Vec<f32> = all.iter().rev().take(WINDOW).map(|&f| f as f32 / 1000.0).collect();
            recent.sort_by(f32::total_cmp);
            assert_eq!(spotter.sorted, recent);
        }
        for count in [0, 1, 2, 99, 100, 101, 2000] {
            let mut sorted = all[..count].to_vec();
            sorted.sort_unstable();
            for part in [0.01, 0.001] {
                let n = ((count as f64 * part) as usize).max(1);
                let total = sorted.iter().rev().take(n).map(|&f| u64::from(f)).sum();
                assert_eq!(low(&mut all[..count].to_vec(), part), rate(n, total));
            }
        }
    }

    #[test]
    fn a_background_app_is_named() {
        let rec = game(|_, bad, _, apps| {
            if bad {
                apps.push(App { name: 0, cpu: 34.0, io: 1.0, ram: 310.0 });
            }
        });
        assert_eq!(only_cause(&rec), strong(Cause::Background));
        let s = analyse(&rec, "Test", 1);
        assert_eq!(s.stutters[0].note, "bad.exe jumped to about 34% CPU.");
        assert_eq!(s.stutters[0].tip, "Try closing bad while you play.");
        assert_eq!(s.apps, [["bad.exe", "0%", "34%", "310 MB"].map(String::from)]);
        let rec = game(|_, bad, _, apps| {
            if bad {
                apps.push(App { name: 0, cpu: 1.0, io: 400.0, ram: 310.0 });
            }
        });
        assert_eq!(only_cause(&rec), strong(Cause::Background));
    }

    #[test]
    fn each_shortage_is_recognised() {
        type Change = fn(&mut Reading);
        let cases: [(Cause, Change); 7] = [
            (Cause::VideoMemory, |r| (r.vram, r.spill) = (11.8, 1.4)),
            (Cause::Ram, |r| (r.ram, r.paging) = (31.0, 200.0)),
            (Cause::Storage, |r| (r.disk, r.disk_wait) = (40.0, 90.0)),
            (Cause::GpuHeat, |r| (r.gpu_temp, r.gpu_ghz) = (88.0, 1.6)),
            (Cause::CpuSlow, |r| r.cpu_ghz = 3.0),
            (Cause::Cpu, |r| (r.cpu, r.core, r.gpu) = (99.0, 100.0, 55.0)),
            (Cause::Cpu, |r| (r.core, r.gpu) = (100.0, 60.0)),
        ];
        for (cause, change) in cases {
            let rec = game(|_, bad, r, _| if bad { change(r) });
            assert_eq!(only_cause(&rec), strong(cause));
        }
    }

    #[test]
    fn a_full_gpu_needs_slower_frames_too() {
        let mut rec = game(|_, bad, r, _| if bad { r.gpu = 99.0 });
        assert_eq!(only_cause(&rec).0, Cause::Unclear);
        // The same game, but every frame around the stutters is slower as well.
        rec.frames.clear();
        let (mut t, mut done) = (0f64, 0);
        while t < 300.0 {
            let (turn, into) = ((t / 30.0) as u32, t % 30.0);
            let micros = match () {
                _ if turn > done && into > 0.4 => {
                    done = turn;
                    60_000
                }
                _ if t > 20.0 && !(1.9..29.0).contains(&into) => 15_000,
                _ => 10_000,
            };
            rec.frames.push(micros);
            t += f64::from(micros) / 1e6;
        }
        assert_eq!(only_cause(&rec), strong(Cause::Gpu));
    }

    #[test]
    fn weak_evidence_is_called_unclear() {
        assert_eq!(only_cause(&game(|_, _, _, _| {})).0, Cause::Unclear);
        // A CPU that is always full does not explain why only some moments stutter.
        let always = game(|_, _, r, _| (r.vram, r.spill) = (11.9, 1.0));
        assert_eq!(only_cause(&always).0, Cause::Unclear);
        let often = game(|t, bad, _, apps| {
            if bad || (t as u32).is_multiple_of(3) {
                apps.push(App { name: 0, cpu: 34.0, io: 1.0, ram: 310.0 });
            }
        });
        assert_eq!(only_cause(&often).0, Cause::Unclear);
    }

    #[test]
    fn a_sign_that_sometimes_comes_alone_is_only_likely() {
        let rec = game(|t, bad, _, apps| {
            if bad || (t as u32).is_multiple_of(16) {
                apps.push(App { name: 0, cpu: 34.0, io: 1.0, ram: 310.0 });
            }
        });
        assert_eq!(only_cause(&rec), (Cause::Background, "Likely".into()));
    }

    #[test]
    fn missing_readings_are_never_blamed() {
        let n = f32::NAN;
        let none = Reading {
            cpu: n, core: n, gpu: n, cpu_ghz: n, gpu_ghz: n, gpu_temp: n, gpu_power: n, vram: n, vram_size: n, spill: n,
            ram: n, ram_size: n, disk: n, disk_wait: n, paging: n,
        };
        let rec = game(|_, _, r, _| *r = none);
        assert_eq!(only_cause(&rec).0, Cause::Unclear);
        assert!(analyse(&rec, "", 1).lanes.iter().flatten().all(|v| v.is_nan()));
    }

    #[test]
    fn figures_are_worked_out_correctly() {
        let mut rec = Recording { frames: vec![10_000; 990], ..Default::default() };
        rec.frames.extend([50_000; 10]);
        let s = analyse(&rec, "T", 1);
        assert_eq!((s.average, s.low, s.low01, s.seconds), (96, 20, 20, 10));
        assert_eq!((s.stutters.len(), s.stutters[0].ms, s.stutters[0].second), (1, 50, 9), "close frames are one stutter");
        assert!(s.frame_ms.iter().all(|&v| v > 0.0));
    }

    #[test]
    fn short_peaks_stay_visible_and_slow_frames_light_one_place() {
        let rec = game(|_, bad, r, _| if bad { (r.cpu, r.gpu) = (99.0, 40.0) });
        let s = analyse(&rec, "", 1);
        for e in &s.stutters {
            let near = |lane: usize| &s.lanes[lane][e.at..=e.at + 1];
            assert!(near(0).contains(&99.0) && near(1).contains(&40.0), "at {}", e.second);
            assert_eq!(s.frame_ms[e.at], 60.0);
        }
        assert_eq!(s.frame_ms.iter().filter(|&&v| v > 50.0).count(), 9);
    }

    #[test]
    fn sensitivity_changes_what_counts() {
        let mut frames = vec![10_000; 3000];
        for (at, ms) in [(500, 19), (1000, 27), (1500, 40)] {
            frames[at] = ms * 1000;
        }
        let rec = Recording { frames, ..Default::default() };
        assert_eq!([0, 1, 2].map(|s| analyse(&rec, "", s).stutters.len()), [1, 2, 3]);
        // A steady 30 FPS, and a drop that lasts, are slow but do not stutter for ever.
        let mut frames = vec![8_000; 1000];
        frames.extend([33_000; 1000]);
        assert_eq!(analyse(&Recording { frames, ..Default::default() }, "", 1).stutters.len(), 1);
    }

    #[test]
    fn odd_recordings_are_safe() {
        for frames in [vec![], vec![0], vec![0; 500], vec![u32::MAX; 3], vec![10_000]] {
            let s = analyse(&Recording { frames, ..Default::default() }, "", 2);
            assert_eq!(s.frame_ms.len(), SAMPLES);
            assert!(s.stutters.iter().all(|e| e.at < SAMPLES));
        }
    }
}
