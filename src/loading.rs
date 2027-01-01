// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Decides which stretches of play are really loading, so that their slow frames do not count
//! as stutters. Nothing here touches Windows. The live screen and the report use the same rules.
//!
//! Play is cut into short cells. A cell looks like loading when the GPU has gone quiet, the game
//! is taking in data (reading files or filling RAM), and something else agrees: frames that stop,
//! crawl or run at another steady rate, or a busier CPU. No sign is enough alone, and it has to
//! last. When in doubt it is a stutter, because hiding a real one is worse than showing one more.
use crate::record::Recording;
use crate::sensors::{Reading, Usage};

/// Seconds in a cell. Sensors are read this often, so shorter cells would know no more.
const CELL: f64 = 0.25;
/// Cells on each side that a cell is judged with, about a second in all. Reads come in bursts.
const AROUND: usize = 2;
/// A day of play. A damaged file can claim any length, and must not fill the memory.
const MOST: usize = 24 * 3600 * 4;

/// A frame this long, in milliseconds, means that drawing has stopped.
const HALT: f32 = 500.0;
/// Frames that crawl take this long, and this many times longer than usual. A drop to 30 FPS in a
/// heavy scene is slow play, and must not pass for a loading screen at 10 FPS.
const CRAWL: (f32, f32) = (50.0, 2.5);
/// A steady rate this many times above or below the usual one is another screen, not play.
const PINNED: f32 = 1.4;
/// Frames within a tenth of each other are steady, if they fill this much of the time.
const STEADY: (f32, f32) = (0.1, 0.6);

/// The GPU is quiet at half its usual use, taken over the cells around. One stutter also lets it
/// rest, but not for that long.
const QUIET: f32 = 0.5;
/// At this part of its usual use it is drawing the game, so the cell is play.
const BUSY: f32 = 0.7;
/// Games that need less of the GPU than this, in percent, do not show when it goes quiet.
const LIGHT: f32 = 25.0;
/// Without a usual to compare with, this much GPU use is still certainly play.
const SURELY_BUSY: f32 = 70.0;

/// Megabytes a second, and times the usual, that the game reads while it loads. Streaming a world
/// is mostly below the first, or is that game's usual.
const READS: (f32, f32) = (20.0, 3.0);
/// Megabytes a second that the game's RAM grows while it loads. This also shows loads from files
/// that Windows still had in memory, which never reach the disk.
const GROWS: f32 = 60.0;
/// The game's own CPU use while it unpacks: times the usual, and percent above it.
const WORKS: (f32, f32) = (1.3, 5.0);
/// Signs needed besides a quiet GPU. Halted and crawling frames count twice. With only two, a game
/// that holds 30 FPS in a pause menu looked like loading whenever something wrote to the disk.
const NEED: u8 = 3;
/// With this many, everything agrees, and a shorter time is enough.
const SURE: u8 = 4;

/// Seconds that loading lasts at least when frames stop or crawl. Open-world hitches are shorter.
const LASTS: f32 = 1.5;
/// The same when everything agrees, as in a quick load from a menu.
const LASTS_SURE: f32 = 1.0;
/// The same when it is a single long frame, which can be one bad stutter.
const ALONE: f32 = 2.0;
/// The same when frames keep coming at a good rate, which could also be a map or a cutscene.
const LASTS_SMOOTH: f32 = 3.0;
/// Cells without signs that do not end a stretch.
const HOLES: usize = 2;
/// Two loads this many seconds apart are one if the GPU stayed quiet between them.
const BRIDGE: f32 = 5.0;
/// Seconds left out before and after. The first frame of a load comes just before the signs, and
/// games stutter for a moment while the new scene settles.
const BEFORE: f32 = 0.5;
const AFTER: f32 = 1.5;

/// Seconds after the start in which a game may still be starting up. That it has not drawn
/// properly yet counts as one sign.
const STARTING: f32 = 30.0;
/// Loading that begins within this many seconds of finding a game that was just launched is part of
/// its start-up. So is all that came before it: logos, shaders and menus are no play.
const LAUNCH: f32 = 45.0;
/// Seconds after that loading in which a game can still be catching up, as long as it shows.
const CATCHES_UP: f32 = 10.0;
/// Percent of GPU use, and seconds of it, that show that start-up is over.
const SETTLED: (f32, f32) = (40.0, 5.0);
/// Seconds of play needed to say what is usual.
const ENOUGH: f32 = 3.0;
/// Seconds of recent play that decide what is usual on the live screen.
const RECENT: f32 = 300.0;
/// Seconds that the live screen waits before it believes a stutter.
pub const HOLD: f64 = 2.0;

/// The part of a cell that comes from its frames.
#[derive(Clone, Copy)]
struct Shape {
    /// The frame time that half of the cell was spent below, in milliseconds.
    mid: f32,
    /// The longest frame that touches it.
    long: f32,
    steady: bool,
}

/// What the sensors said at one moment, about the time since the moment before.
#[derive(Clone, Copy, Debug)]
pub struct Sign {
    /// Seconds of play.
    pub at: f32,
    /// Percent.
    pub gpu: f32,
    /// The game's own CPU use in percent, reads in megabytes a second, and RAM in megabytes.
    /// Close guesses where only the figures for the whole PC are known.
    pub cpu: f32,
    pub reads: f32,
    pub ram: f32,
}

impl Sign {
    /// `game` is the game's own CPU use and reads if they are known, and `others` is what other
    /// programs used. Taking theirs away keeps a virus scan from looking like loading.
    pub fn new(at: f32, r: &Reading, game: Option<(f32, f32)>, ram: f32, others: (f32, f32)) -> Self {
        let disk = (r.disk - others.1).max(0.0);
        let (cpu, own) = game.unwrap_or(((r.cpu - others.0).max(0.0), if r.disk.is_nan() { f32::NAN } else { disk }));
        // Files that are mapped into memory show up as paging, and not in the game's own reads.
        let mapped = if r.paging.is_nan() || r.disk.is_nan() { f32::NAN } else { r.paging.min(disk) };
        Self { at, gpu: r.gpu, cpu: if game.is_none() && r.cpu.is_nan() { f32::NAN } else { cpu }, reads: own.max(mapped), ram }
    }

    pub fn live(at: f32, r: &Reading, game: Option<&Usage>, busy: &[Usage]) -> Self {
        let others = busy.iter().fold((0.0, 0.0), |o, b| (o.0 + b.cpu, o.1 + b.io));
        Self::new(at, r, game.map(|g| (g.cpu, g.io)), game.map_or(f32::NAN, |g| g.ram), others)
    }

    fn none() -> Self {
        Self { at: 0.0, gpu: f32::NAN, cpu: f32::NAN, reads: f32::NAN, ram: f32::NAN }
    }
}

/// Stretches of loading in seconds of play, in order and apart from each other.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Found {
    pub list: Vec<(f32, f32)>,
    /// Where something began at the end that may still turn out to be loading.
    pub open: Option<f32>,
    /// Where the start-up of a game that was just launched ended, which is in `list` too.
    pub start: f32,
}

/// Whether any of the time between two moments is loading.
pub fn touches(list: &[(f32, f32)], from: f32, to: f32) -> bool {
    let i = list.partition_point(|s| s.1 <= from);
    list.get(i).is_some_and(|s| s.0 < to)
}

/// Seconds of loading in all.
pub fn length(list: &[(f32, f32)]) -> f32 {
    list.iter().map(|s| s.1 - s.0).sum()
}

/// Cuts frames into cells.
#[derive(Default)]
struct Shapes {
    cells: Vec<Shape>,
    /// Cells that came before the first of `cells`.
    skipped: usize,
    /// Frame times in the cell being filled, and the seconds each takes up in it.
    parts: Vec<(f32, f32)>,
    clock: f64,
}

impl Shapes {
    fn add(&mut self, seconds: f64) {
        let (ms, mut left) = (seconds as f32 * 1000.0, seconds);
        while left > 0.0 && self.skipped + self.cells.len() < MOST {
            let end = (self.skipped + self.cells.len() + 1) as f64 * CELL;
            let take = (end - self.clock).clamp(0.0, left);
            self.parts.push((ms, take as f32));
            left -= take;
            self.clock += take;
            if self.clock >= end - 1e-9 {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        self.parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all: f32 = self.parts.iter().map(|p| p.1).sum();
        let mut sum = 0.0;
        let mid = self.parts.iter().find(|p| {
            sum += p.1;
            sum * 2.0 >= all
        });
        let mid = mid.map_or(0.0, |p| p.0);
        let near: f32 = self.parts.iter().filter(|p| (p.0 - mid).abs() <= mid * STEADY.0).map(|p| p.1).sum();
        let long = self.parts.last().map_or(0.0, |p| p.0);
        self.cells.push(Shape { mid, long, steady: near >= all * STEADY.1 });
        self.parts.clear();
    }
}

/// Everything about a game that helps to recognise loading. A few bytes for each moment of play.
#[derive(Default)]
pub struct Log {
    shapes: Shapes,
    senses: Vec<Sign>,
    /// The time of the last sign.
    last: f32,
    /// Cells at which drawing stopped for so long that the time was not recorded at all.
    breaks: Vec<usize>,
    /// The game was launched a moment before it was found.
    pub launched: bool,
}

/// What this game looks like while it is played.
struct Usual {
    /// `NAN` if the GPU says nothing about this game.
    gpu: f32,
    frame: f32,
    cpu: f32,
    reads: f32,
}

/// One cell as the rules see it.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// Frames stop or crawl.
    stuck: bool,
    busy: bool,
    quiet: bool,
    core: bool,
    sure: bool,
    /// The game takes in data or unpacks it, whatever its frames do.
    moves: bool,
}

fn middle(mut v: Vec<f32>, part: f32) -> f32 {
    v.retain(|x| !x.is_nan());
    if v.is_empty() {
        return f32::NAN;
    }
    let i = ((v.len() as f32 * part) as usize).min(v.len() - 1);
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}

fn cells(seconds: f32) -> usize {
    (seconds as f64 / CELL).round() as usize
}

impl Usual {
    fn of(shapes: &[Shape], senses: &[Sign]) -> Self {
        // Loading and menus can fill most of a short recording, so a fifth of real play is enough.
        let top = middle(senses.iter().map(|s| s.gpu).collect(), 0.8);
        let light = top.is_nan() || top < LIGHT;
        let calm = |i: usize| light || senses.get(i).is_some_and(|s| s.gpu >= top * BUSY);
        let of = |f: fn(&Sign) -> f32| middle((0..senses.len()).filter(|&i| calm(i)).map(|i| f(&senses[i])).collect(), 0.5);
        Self {
            gpu: if light { f32::NAN } else { of(|s| s.gpu) },
            frame: middle((0..shapes.len()).filter(|&i| calm(i)).map(|i| shapes[i].mid).collect(), 0.5),
            cpu: of(|s| s.cpu),
            reads: of(|s| s.reads),
        }
    }
}

impl Log {
    pub fn frame(&mut self, seconds: f64) {
        self.shapes.add(seconds);
    }

    /// Signs come in order, except that time starts again at the last frame after a long pause.
    pub fn sign(&mut self, s: Sign) {
        // A sign covers the time before it, so it belongs to the cells whose middle has passed.
        let end = (f64::from(s.at) / CELL + 0.5) as usize;
        if !s.at.is_finite() || end > MOST {
            return;
        }
        if s.at < self.last {
            if self.last - s.at > 2.0 {
                self.breaks.push(end);
            }
            self.senses.truncate(end);
        }
        self.last = s.at;
        while self.senses.len() < end {
            // Old signs say nothing about a time that nobody looked at.
            let near = end - self.senses.len() <= 4;
            self.senses.push(if near { s } else { Sign::none() });
        }
    }

    /// Drawing stopped for longer than the clock counts.
    pub fn pause(&mut self) {
        let at = (self.shapes.clock / CELL + 0.5) as usize;
        self.senses.truncate(at);
        self.last = self.shapes.clock as f32;
        self.breaks.push(at);
    }

    /// Whether enough has been seen to know loading from play in a game that just started.
    pub fn settled(&self) -> bool {
        let busy = self.senses.iter().filter(|s| s.gpu >= SETTLED.0).count();
        self.shapes.clock as f32 >= STARTING || busy >= cells(SETTLED.1)
    }

    /// Finds loading up to `now`, going by the last few minutes. If the last frame came before
    /// `now`, the next one is still being waited for.
    pub fn recent(&self, now: f32) -> Found {
        self.find(self.shapes.cells.len().saturating_sub(cells(RECENT)), now)
    }

    /// Finds all loading between two moments, in seconds after the first.
    pub fn all(&self, from: f32, to: f32) -> Vec<(f32, f32)> {
        let cut = |s: (f32, f32)| (s.0.max(from) - from, s.1.min(to) - from);
        self.find(0, 0.0).list.into_iter().map(cut).filter(|s| s.0 < s.1).collect()
    }

    fn find(&self, first: usize, now: f32) -> Found {
        let own = &self.shapes;
        let mut tail = Shapes { cells: vec![], skipped: own.cells.len(), parts: own.parts.clone(), clock: own.clock };
        tail.add(f64::from(now) - self.shapes.clock);
        if !tail.parts.is_empty() {
            tail.close();
        }
        let mut shapes = self.shapes.cells[first..].to_vec();
        shapes.append(&mut tail.cells);
        let senses = self.senses.get(first..).unwrap_or(&[]);
        let breaks: Vec<usize> = self.breaks.iter().filter_map(|b| b.checked_sub(first)).collect();
        if shapes.len() < cells(ENOUGH) {
            return Found::default();
        }
        let judged = judge(&shapes, senses, &Usual::of(&shapes, senses), first == 0);
        let (runs, open) = runs(&judged, &shapes);
        let at = |cell: usize| ((first + cell) as f64 * CELL) as f32;
        let start = if self.launched && first == 0 { launch(&runs, &breaks, &judged).map_or(0.0, at) } else { 0.0 };
        let mut list = join(runs, &breaks, &judged, at);
        if start > 0.0 {
            let end = list.iter().filter(|l| l.0 <= start).fold(start, |e, l| e.max(l.1));
            list.retain(|l| l.0 > start);
            list.insert(0, (0.0, end));
        }
        let start = if start > 0.0 { list[0].1 } else { 0.0 };
        Found { list, open: open.map(|o| at(o) - BEFORE), start }
    }
}

/// The cell at which the start-up of a launched game ends, if it loaded something.
fn launch(runs: &[(usize, usize)], breaks: &[usize], judged: &[Cell]) -> Option<usize> {
    let all = runs.iter().copied().chain(breaks.iter().map(|&b| (b, b)));
    let loaded = all.filter(|r| r.0 < cells(LAUNCH)).map(|r| r.1).max()?;
    let most = (loaded + cells(CATCHES_UP)).min(judged.len());
    // A second without any of it means that the game has caught up.
    let busy = |i: &usize| judged[*i..(i + cells(1.0)).min(judged.len())].iter().any(|c| c.moves);
    Some((loaded..most).take_while(busy).last().map_or(loaded, |i| i + 1))
}

fn judge(shapes: &[Shape], senses: &[Sign], usual: &Usual, start: bool) -> Vec<Cell> {
    let sense = |i: usize| senses.get(i).copied().unwrap_or(Sign::none());
    let known = !usual.gpu.is_nan();
    let busy = |i: usize| {
        let gpu = sense(i).gpu;
        if known { gpu >= usual.gpu * BUSY } else { gpu >= SURELY_BUSY }
    };
    // Start-up ends at the first whole second of real drawing.
    let mut row = 0;
    let begun = (0..shapes.len()).find(|&i| {
        row = if busy(i) { row + 1 } else { 0 };
        row == 4
    });
    let starting = |i: usize| start && known && i < begun.unwrap_or(0).min(cells(STARTING));

    let cell = |i: usize| {
        let near = i.saturating_sub(AROUND)..(i + AROUND + 1).min(shapes.len());
        let typical = middle(shapes[near.clone()].iter().map(|s| s.mid).collect(), 0.5);
        let crawl = typical >= CRAWL.0 && typical >= usual.frame * CRAWL.1;
        let stuck = shapes[i].long >= HALT || crawl;
        let steady = shapes[near.clone()].iter().filter(|s| s.steady).count() * 2 > near.len();
        let pinned = steady && (typical >= usual.frame * PINNED || typical * PINNED <= usual.frame);

        let much = |k: usize| {
            let r = sense(k).reads;
            r >= READS.0 && (usual.reads.is_nan() || r >= usual.reads * READS.1)
        };
        let reading = near.clone().filter(|&k| much(k)).count();
        let reads = reading > 0;
        // While frames keep coming, reads that go on say more than one burst.
        let flows = !stuck && reading + 1 >= near.len();
        // Only growth is added up, because a load also frees what the last level used.
        let more = |k: usize| if k == 0 { 0.0 } else { (sense(k).ram - sense(k - 1).ram).max(0.0) };
        let grows = near.clone().map(more).sum::<f32>() >= GROWS * near.len() as f32 * CELL as f32;
        let cpu = sense(i).cpu;
        let works = cpu >= usual.cpu * WORKS.0 && cpu >= usual.cpu + WORKS.1;

        let rest: Vec<f32> = near.clone().map(|k| sense(k).gpu).filter(|g| !g.is_nan()).collect();
        let quiet = !rest.is_empty() && rest.iter().sum::<f32>() / rest.len() as f32 <= usual.gpu * QUIET;
        let signs = [reads, flows, grows, works, starting(i)].iter().filter(|&&s| s).count() as u8;
        let signs = signs + if stuck { 2 } else { u8::from(pinned) };
        let core = if known {
            quiet && !busy(i) && (reads || grows) && signs >= NEED
        } else {
            // Nothing says that the GPU went quiet, so everything else has to agree.
            !busy(i) && stuck && reads && (grows || works)
        };
        Cell { stuck, busy: busy(i), quiet, core, sure: core && signs >= SURE, moves: reads || works }
    };
    (0..shapes.len()).map(cell).collect()
}

/// Rows of cells that last long enough, first cell to one past the last, and the start of a row
/// at the very end that may still get there.
fn runs(judged: &[Cell], shapes: &[Shape]) -> (Vec<(usize, usize)>, Option<usize>) {
    let mut rows: Vec<(usize, usize)> = vec![];
    for i in (0..judged.len()).filter(|&i| judged[i].core) {
        match rows.last_mut().filter(|r| i - r.1 <= HOLES && !judged[r.1..i].iter().any(|c| c.busy)) {
            Some(r) => r.1 = i + 1,
            None => rows.push((i, i + 1)),
        }
    }
    let grow = |&(a, b): &(usize, usize)| {
        let more = |c: &&Cell| c.stuck && !c.busy;
        let before = judged[..a].iter().rev().take_while(more).count();
        (a - before, b + judged[b..].iter().take_while(more).count())
    };
    let rows: Vec<_> = rows.iter().map(grow).collect();
    let lasts = |&(a, b): &(usize, usize)| {
        let long = (b - a) as f32 * CELL as f32;
        let longest = shapes[a..b].iter().fold(0f32, |m, s| m.max(s.long)) / 1000.0;
        let most = |f: fn(&Cell) -> bool| judged[a..b].iter().filter(|c| f(c)).count() * 2 >= b - a;
        let need = match () {
            _ if most(|c| c.stuck && c.sure) => LASTS_SURE,
            _ if most(|c| c.stuck) => LASTS,
            _ => LASTS_SMOOTH,
        };
        long >= need && (longest < long * 0.75 || longest >= ALONE)
    };
    let open = rows.last().filter(|r| r.1 + HOLES >= judged.len() && !lasts(r)).map(|r| r.0);
    (rows.into_iter().filter(lasts).collect(), open)
}

/// Adds the time around each stretch, and makes one of those that belong together.
fn join(runs: Vec<(usize, usize)>, breaks: &[usize], judged: &[Cell], at: impl Fn(usize) -> f32) -> Vec<(f32, f32)> {
    let mut all: Vec<_> = runs.into_iter().chain(breaks.iter().map(|&b| (b, b))).collect();
    all.sort_unstable();
    let mut list: Vec<(f32, f32)> = vec![];
    let mut end = 0;
    for (a, b) in all {
        let (from, to) = ((at(a) - BEFORE).max(0.0), at(b) + AFTER);
        let calm = |cells: &[Cell]| cells.iter().all(|c| c.quiet && !c.busy);
        let near = a <= end || ((a - end) as f64 * CELL <= f64::from(BRIDGE) && judged.get(end..a).is_some_and(calm));
        match list.last_mut().filter(|l| near || from <= l.1) {
            Some(l) => l.1 = l.1.max(to),
            None => list.push((from, to)),
        }
        end = end.max(b);
    }
    list
}

/// The loading in a recording: what was noted while it was made, or for older ones and those cut
/// short by a crash, what the same rules find in its readings.
pub fn of(rec: &Recording) -> Vec<(f32, f32)> {
    if let Some(noted) = &rec.loading {
        return noted.clone();
    }
    let mut log = Log::default();
    rec.frames.iter().for_each(|&f| log.frame(f64::from(f) / 1e6));
    let mut looks = &rec.looks[..];
    for (at, r) in &rec.samples {
        // The nearest look. Both lists are in the order they were made, but time can go back after a pause.
        while let [a, b, ..] = looks && !((a.at - at).abs() < (b.at - at).abs()) {
            looks = &looks[1..];
        }
        let look = looks.first().filter(|l| (l.at - at).abs() <= 1.1);
        let others = look.map_or((0.0, 0.0), |l| l.apps.iter().fold((0.0, 0.0), |o, a| (o.0 + a.cpu, o.1 + a.io)));
        log.sign(Sign::new(*at, r, None, look.map_or(f32::NAN, |l| l.game_ram), others));
    }
    log.all(0.0, log.shapes.clock as f32)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::analyse::analyse;
    use crate::record::{App, Look, tests::reading};

    /// How a game runs at one moment.
    #[derive(Clone, Copy)]
    pub struct Now {
        ms: f32,
        gpu: f32,
        /// The game's own CPU use, reads and RAM growth.
        cpu: f32,
        reads: f32,
        grows: f32,
        /// Files that Windows still had in memory: the game reads them, but the disk does not.
        cached: bool,
        wait: f32,
        paging: f32,
        spill: bool,
        /// Another program's CPU use and files.
        other: (f32, f32),
    }

    type Part = (f32, f32, Box<dyn Fn(f32, &mut Now)>);

    /// A made-up game. `parts` change how it runs between two moments, and `hits` are single slow
    /// frames, with whatever goes wrong around them.
    pub struct Game {
        pub name: &'static str,
        pub fps: f32,
        pub seconds: f32,
        gpu: f32,
        parts: Vec<Part>,
        hits: Vec<(f32, f32, fn(&mut Now))>,
        /// The stutters that are real.
        pub right: usize,
    }

    /// A recording as 0.1.x made it, and what only the live screen knows: the game's own use.
    pub struct Made {
        pub rec: Recording,
        pub own: Vec<Usage>,
    }

    impl Game {
        fn new(name: &'static str, fps: f32) -> Self {
            Self { name, fps, seconds: 150.0, gpu: 95.0, parts: vec![], hits: vec![], right: 0 }
        }
        fn part(mut self, from: f32, to: f32, f: impl Fn(f32, &mut Now) + 'static) -> Self {
            self.parts.push((from, to, Box::new(f)));
            self
        }
        /// Slow frames that are real stutters, with a length for this frame rate that every setting sees.
        fn stutters(mut self, at: &[f32], ms: f32, f: fn(&mut Now)) -> Self {
            let ms = ms.max(5000.0 / self.fps);
            self.hits.extend(at.iter().map(|&a| (a, ms, f)));
            self.right += at.len();
            self
        }

        pub fn make(&self) -> Made {
            let mut rec = Recording { game: "Test".into(), names: vec!["other.exe".into()], ..Default::default() };
            let (mut own, mut seed) = (vec![], 7u32);
            let (mut t, mut next, mut look) = (0f64, 0.25f64, 0);
            let (mut sum, mut time) = ([0f32; 8], 0f32);
            let (mut ram, mut left) = (3000f32, self.hits.clone());
            let mut hit_until = 0f32;
            let mut hit: fn(&mut Now) = |_| ();
            while t < f64::from(self.seconds) {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let random = (seed >> 16) as f32 / 65536.0;
                let mut n = Now {
                    ms: 1000.0 / self.fps * (0.96 + random * 0.08), gpu: self.gpu, cpu: 30.0, reads: 3.0, grows: 1.0,
                    cached: false, wait: 0.3, paging: 0.5, spill: false, other: (0.0, 0.0),
                };
                for (_, _, f) in self.parts.iter().filter(|p| (p.0..p.1).contains(&(t as f32))) {
                    f(random, &mut n);
                }
                if let Some(i) = left.iter().position(|h| t as f32 >= h.0) {
                    let (at, ms, f) = left.remove(i);
                    (n.ms, n.gpu) = (ms, n.gpu * 0.4);
                    (hit, hit_until) = (f, at + ms / 1000.0 + 0.4);
                }
                if (t as f32) < hit_until {
                    hit(&mut n);
                }
                rec.frames.push((n.ms * 1000.0) as u32);
                let mut rest = f64::from((n.ms * 1000.0) as u32) / 1e6;
                while rest > 0.0 {
                    let step = rest.min(next - t);
                    (t, rest) = (t + step, rest - step);
                    let s = step as f32;
                    ram += n.grows * s;
                    let disk = if n.cached { 0.0 } else { n.reads } + n.other.1;
                    let spill = if n.spill { 1.0 } else { 0.0 };
                    let all = [n.gpu, n.cpu, n.reads, disk, n.paging, n.other.0, n.other.1, spill];
                    sum.iter_mut().zip(all).for_each(|(a, v)| *a += v * s);
                    time += s;
                    if t < next - 1e-9 {
                        continue;
                    }
                    let [gpu, cpu, reads, disk, paging, other, files, spill] = sum.map(|v| v / time);
                    let r = Reading {
                        gpu, cpu: cpu + other + 5.0, core: (cpu * 2.0).min(100.0), disk, disk_wait: n.wait, paging,
                        vram: if spill > 0.2 { 11.8 } else { 8.0 }, spill: 0.2 + spill, ..reading()
                    };
                    rec.samples.push((t as f32, r));
                    own.push(Usage { pid: 1, name: "game.exe".into(), cpu, io: reads, ram });
                    look += 1;
                    if look % 2 == 0 {
                        let apps = if other > 0.4 || files > 4.0 { vec![App { name: 0, cpu: other, io: files, ram: 300.0 }] } else { vec![] };
                        rec.looks.push(Look { at: t as f32, game_ram: ram, apps });
                    }
                    (sum, time, next) = ([0.0; 8], 0.0, next + 0.25);
                }
            }
            Made { rec, own }
        }
    }

    fn load(ms: f32, random: f32, n: &mut Now) {
        (n.ms, n.gpu, n.cpu) = (ms * (0.8 + random * 0.4), 4.0 + random * 4.0, 50.0);
        (n.reads, n.grows) = (if random < 0.7 { 160.0 } else { 5.0 }, 120.0 * random);
    }
    /// 10 FPS, with a longer frame now and then.
    fn crawl(random: f32, n: &mut Now) {
        load(if random > 0.8 { 300.0 } else { 100.0 }, random, n);
    }
    /// A steady 60 with a 300 ms hitch every second or two.
    fn smooth(random: f32, n: &mut Now) {
        load(16.7, 0.5, n);
        n.reads = 40.0 + random * 80.0;
        if random > 0.985 {
            n.ms = 300.0;
        }
    }
    fn freeze(_: f32, n: &mut Now) {
        load(3000.0, 0.5, n);
    }
    fn slow_disk(n: &mut Now) {
        (n.reads, n.wait) = (45.0, 90.0);
    }
    fn nothing(_: &mut Now) {}

    pub fn games(fps: f32) -> Vec<Game> {
        let new = |name| Game::new(name, fps);
        vec![
            new("play, stutters of many causes")
                .stutters(&[31.0, 62.0], 80.0, |n| n.other = (35.0, 1.0))
                .stutters(&[41.0, 72.0], 80.0, slow_disk)
                .stutters(&[51.0, 82.0], 80.0, |n| n.spill = true)
                .stutters(&[91.0, 101.0], 80.0, |n| (n.cpu, n.gpu) = (95.0, 45.0))
                .stutters(&[111.0, 121.0], 80.0, nothing),
            new("15 s at 10 FPS, heavy reads").part(60.0, 75.0, crawl).stutters(&[40.0, 90.0], 80.0, slow_disk),
            new("15 s smooth 60, 300 ms hitches").part(60.0, 75.0, smooth).stutters(&[40.0, 90.0], 80.0, nothing),
            new("freezes for 3 s").part(60.0, 60.1, freeze).stutters(&[40.0, 90.0], 80.0, nothing),
            new("3 s freeze, files in memory").part(60.0, 60.1, |r, n| {
                freeze(r, n);
                n.cached = true;
                n.grows = 150.0;
            }).stutters(&[40.0, 90.0], 80.0, nothing),
            new("1.2 s quick load from a menu").part(50.0, 60.0, |_, n| (n.ms, n.gpu, n.cpu) = (16.7, 6.0, 10.0))
                .part(60.0, 61.1, |r, n| {
                    load(250.0, r, n);
                    (n.cached, n.grows) = (true, 150.0);
                }).stutters(&[40.0, 90.0], 80.0, nothing),
            new("20 s start-up").part(0.0, 20.0, smooth).stutters(&[40.0, 90.0], 80.0, nothing),
            new("20 s start-up at 10 FPS").part(0.0, 20.0, crawl).stutters(&[40.0], 80.0, nothing),
            new("two loads, 4 s of play between").part(60.0, 68.0, crawl).part(72.0, 80.0, crawl)
                .stutters(&[40.0, 70.5, 90.0], 80.0, nothing),
            new("slow storage in play").stutters(&[30.0, 45.0, 60.0, 61.0, 62.0, 90.0], 150.0, slow_disk)
                .stutters(&[75.0, 110.0, 111.2, 112.4], 700.0, slow_disk)
                .stutters(&[130.0], 1400.0, slow_disk),
            new("another program on the disk").part(50.0, 70.0, |_, n| {
                (n.other, n.wait, n.paging) = ((12.0, 400.0), 60.0, 100.0);
                n.gpu *= 0.45;
            }).stutters(&[51.0, 53.0, 56.0, 59.0, 63.0, 68.0], 200.0, nothing),
            new("scan and a 2.5 s freeze").part(50.0, 70.0, |_, n| n.other = (40.0, 300.0))
                .stutters(&[60.0], 2500.0, nothing),
            new("menu at 60, no reads").part(60.0, 90.0, |_, n| (n.ms, n.gpu, n.cpu) = (16.7, 6.0, 15.0))
                .stutters(&[40.0, 70.0, 80.0], 120.0, nothing),
            new("paused at 30, bursts on the disk").part(60.0, 88.0, |_, n| (n.ms, n.gpu, n.cpu, n.grows) = (33.3, 21.0, 22.0, 10.0))
                .part(60.5, 61.0, |_, n| n.reads = 600.0).part(64.0, 64.3, |_, n| n.reads = 150.0)
                .part(68.0, 68.3, |_, n| n.reads = 100.0).part(87.0, 88.0, |_, n| n.reads = 500.0)
                .stutters(&[40.0, 70.0, 80.0], 170.0, nothing),
            new("crowd: 4 s far slower, CPU full").part(60.0, 64.0, move |_, n| {
                (n.ms, n.gpu, n.cpu) = (n.ms * 2.2, 42.0, 70.0);
            }).stutters(&[40.0, 90.0], 80.0, nothing),
            new("open world, 40 MB/s all the time").part(0.0, 150.0, |r, n| (n.reads, n.grows) = (40.0 * r * 2.0, 20.0))
                .stutters(&[30.0, 45.0, 60.0, 75.0], 400.0, |n| n.reads = 150.0),
        ]
    }

    impl Game {
        /// Whether something in it is loading.
        pub fn loads(&self) -> bool {
            ["FPS,", "smooth", "freezes", "3 s freeze, f", "load", "start-up"].iter().any(|w| self.name.contains(w))
        }
        /// Real stutters that would be hidden.
        pub fn hidden(&self, list: &[(f32, f32)]) -> usize {
            self.hits.iter().filter(|h| touches(list, h.0, h.0 + h.1 / 1000.0)).count()
        }
    }

    const RATES: [f32; 5] = [30.0, 60.0, 90.0, 144.0, 240.0];

    #[test]
    fn stutters_while_loading_are_left_out_and_all_others_stay() {
        for fps in RATES {
            for g in games(fps) {
                let made = g.make();
                let (old, new) = (of(&made.rec), noted(&made));
                assert_eq!((g.hidden(&old), g.hidden(&new)), (0, 0), "{} at {fps}: {old:?} {new:?}", g.name);
                assert_eq!((old.is_empty(), new.is_empty()), (!g.loads(), !g.loads()), "{} at {fps}", g.name);
                for s in 0..3 {
                    let [all, old, new] = [Some(vec![]), None, Some(new.clone())].map(|n| count(&made.rec, n, s));
                    // Going from fast play to a menu at 60 looks like one slow frame, loading or not.
                    let menu = usize::from(g.name.contains("menu"));
                    let right = if g.loads() { g.right..=g.right + menu } else { all..=all };
                    assert!(right.contains(&old) && right.contains(&new), "{} at {fps}, {s}: {all} {old} {new}", g.name);
                }
            }
        }
    }

    /// With fewer signs, less is recognised, but a real stutter must still never be hidden.
    #[test]
    fn odd_pcs_and_odd_games_lose_no_stutters() {
        for (kind, gpu) in [("no GPU figure", f32::NAN), ("capped", 45.0), ("light game", 9.0)] {
            for fps in RATES {
                for mut g in games(fps) {
                    g.gpu = if gpu.is_nan() { 95.0 } else { gpu };
                    let mut made = g.make();
                    if gpu.is_nan() {
                        made.rec.samples.iter_mut().for_each(|s| s.1.gpu = f32::NAN);
                    }
                    let (old, new) = (of(&made.rec), noted(&made));
                    assert_eq!((g.hidden(&old), g.hidden(&new)), (0, 0), "{kind}, {} at {fps}: {old:?} {new:?}", g.name);
                    assert!(g.loads() || (old.is_empty() && new.is_empty()), "{kind}, {} at {fps}: {old:?} {new:?}", g.name);
                    if g.name.contains("10 FPS") || g.name == "freezes for 3 s" {
                        assert_eq!([old, new].map(|n| count(&made.rec, Some(n), 1)), [g.right; 2], "{kind}, {} at {fps}", g.name);
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_is_blamed_without_readings() {
        let mut made = games(60.0).remove(1).make();
        (made.rec.samples, made.rec.looks) = (vec![], vec![]);
        assert_eq!(of(&made.rec), []);
        let nan = f32::NAN;
        let none = Reading { gpu: nan, cpu: nan, disk: nan, paging: nan, ..reading() };
        made.rec.samples = (0..600).map(|i| (i as f32 / 4.0, none)).collect();
        assert_eq!(of(&made.rec), []);
    }

    #[test]
    fn a_pause_too_long_to_record_is_loading_too() {
        let mut log = Log::default();
        let calm = |at| Sign::new(at, &reading(), None, 3000.0, (0.0, 0.0));
        for i in 1..=80 {
            (0..15).for_each(|_| log.frame(1.0 / 60.0));
            log.sign(calm(i as f32 / 4.0));
        }
        let mut old = Log::default();
        (0..80 * 15).for_each(|_| old.frame(1.0 / 60.0));
        (1..=80).for_each(|i| old.sign(calm(i as f32 / 4.0)));
        // While waiting, signs keep coming. In an old recording they are still there, and time then goes back.
        (81..100).for_each(|i| [&mut log, &mut old].iter_mut().for_each(|l| l.sign(calm(i as f32 / 4.0))));
        log.pause();
        for l in [&mut log, &mut old] {
            for i in 81..=160 {
                (0..15).for_each(|_| l.frame(1.0 / 60.0));
                l.sign(calm(i as f32 / 4.0));
            }
            let [all, late] = [0.0, 20.0].map(|from| l.all(from, 40.0));
            // An old recording only shows it at its next reading, a quarter of a second later.
            assert!(all.len() == 1 && (19.5..=19.75).contains(&all[0].0) && (21.5..=21.75).contains(&all[0].1), "{all:?}");
            assert_eq!(late, [(0.0, all[0].1 - 20.0)], "a recording can start later than the game");
        }
    }

    #[test]
    fn the_start_up_of_a_launched_game_is_no_play() {
        for fps in RATES {
            // Logos on a busy GPU, the first world, and a few seconds of catching up in it.
            let g = Game::new("", fps)
                .part(12.0, 18.0, crawl)
                .part(18.0, 24.0, |_, n| (n.cpu, n.reads) = (70.0, 300.0))
                .stutters(&[3.0, 7.0, 9.0, 20.0, 22.0], 90.0, |_| ())
                .stutters(&[40.0, 90.0], 90.0, |_| ());
            let made = g.make();
            let stutters = |launched: bool| {
                let list = listed(&made, launched);
                (analyse(&Recording { loading: Some(list.clone()), ..g.make().rec }, "", 1).stutters.len(), list)
            };
            let (count, list) = stutters(true);
            assert_eq!((count, list.len(), list[0].0), (2, 1, 0.0), "{fps}: {list:?}");
            assert!((23.5..27.0).contains(&list[0].1), "{fps}: {list:?}");
            assert_eq!(stutters(false).0, 7, "PerfDiag was opened in the middle of a game");
        }
        // A game that loads nothing at first, or only later, was played from the start.
        for from in [200.0, 60.0] {
            let g = Game::new("", 60.0).part(from, from + 8.0, crawl).stutters(&[3.0, 7.0, 30.0], 90.0, |_| ());
            let list = listed(&g.make(), true);
            assert_eq!((list.len(), g.hidden(&list)), (usize::from(from < 100.0), 0), "{list:?}");
        }
    }

    #[test]
    fn a_recording_that_is_nearly_all_loading_is_reported_whole() {
        let g = Game { seconds: 45.0, ..Game::new("", 60.0) }.part(0.0, 30.0, crawl);
        let rec = g.make().rec;
        assert!(length(&of(&rec)) > 25.0);
        let s = analyse(&rec, "", 1);
        assert_eq!((s.loading, s.stutters.is_empty()), (0, false));
        let s = analyse(&Game { seconds: 60.0, ..g }.make().rec, "", 1);
        assert!((31..=32).contains(&s.loading) && s.stutters.is_empty());
        assert!((59..=61).contains(&s.average) && s.low >= 55, "{} {}", s.average, s.low);
    }

    fn count(rec: &Recording, noted: Option<Vec<(f32, f32)>>, sensitivity: u8) -> usize {
        let rec = Recording {
            game: String::new(), start: 0, frames: rec.frames.clone(), samples: rec.samples.clone(),
            names: rec.names.clone(), looks: rec.looks.clone(), loading: noted,
            ..Default::default()
        };
        analyse(&rec, "", sensitivity).stutters.len()
    }

    /// Prints what changes: `.\build.ps1 test loading_table -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn loading_table() {
        for fps in [30.0, 60.0, 144.0, 240.0] {
            println!("--- {fps} FPS: before, old file, new file (low, normal, high sensitivity), right");
            for g in games(fps) {
                let made = g.make();
                let new = noted(&made);
                let row = [Some(vec![]), None, Some(new.clone())].map(|n| [0, 1, 2].map(|s| count(&made.rec, n.clone(), s)));
                println!("{:36} {row:?} {}   {new:.1?} {:.1?}", g.name, g.right, of(&made.rec));
            }
        }
    }

    /// Times the work done four times a second while playing: `.\build.ps1 test --release judging_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn judging_cost() {
        let mut log = Log::default();
        for i in 1..=3 * 3600 * 4 {
            (0..60).for_each(|_| log.frame(1.0 / 240.0));
            log.sign(Sign::new(i as f32 / 4.0, &reading(), None, 3000.0, (0.0, 0.0)));
        }
        let start = std::time::Instant::now();
        (0..100).for_each(|_| _ = std::hint::black_box(log.recent(3.0 * 3600.0)));
        println!("each time {:.3} ms", start.elapsed().as_secs_f64() * 10.0);
        let start = std::time::Instant::now();
        std::hint::black_box(log.all(0.0, 3.0 * 3600.0));
        println!("at the end of three hours {:?}, {} KB", start.elapsed(), log.senses.len() * (size_of::<Sign>() + size_of::<Shape>()) / 1024);
    }

    /// What these rules make of recordings made on this PC. Reads the folder in `PERFDIAG_SESSIONS`,
    /// changes nothing, and names no game: `.\build.ps1 test real_recordings -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_recordings() {
        let Some(folder) = std::env::var_os("PERFDIAG_SESSIONS") else { return };
        let mut total = [0; 2];
        let files = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path());
        let mut files: Vec<_> = files.filter(|p| p.extension().is_some_and(|e| e == "cpd")).collect();
        files.sort();
        for (i, file) in files.iter().enumerate() {
            let Some(rec) = crate::record::decode(&std::fs::read(file).unwrap()) else { continue };
            let counts = [Some(vec![]), None].map(|n| count(&rec, n, 1));
            total = [total[0] + counts[0], total[1] + counts[1]];
            let seconds = rec.frames.iter().map(|&f| f as f32 / 1e6).sum::<f32>();
            println!("{i:2}: {seconds:4.0} s, stutters {counts:?}, loading {:.1?}", of(&rec));
        }
        println!("all: {total:?}");
    }

    /// What the app writes at the end of a recording.
    pub fn noted(made: &Made) -> Vec<(f32, f32)> {
        listed(made, false)
    }

    fn listed(made: &Made, launched: bool) -> Vec<(f32, f32)> {
        let mut log = Log { launched, ..Log::default() };
        made.rec.frames.iter().for_each(|&f| log.frame(f64::from(f) / 1e6));
        for ((at, r), own) in made.rec.samples.iter().zip(&made.own) {
            let other = made.rec.looks.iter().find(|l| l.at >= *at).and_then(|l| l.apps.first());
            let busy: Vec<_> = other.map(|a| Usage { cpu: a.cpu, io: a.io, ..own.clone() }).into_iter().collect();
            log.sign(Sign::live(*at, r, Some(own), &busy));
        }
        log.all(0.0, log.shapes.clock as f32)
    }
}
