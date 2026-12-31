// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! A number that turns into a liquid, flows, and comes together as another number.
//!
//! One current runs from the first moment to the last. It is worked out once, before it is needed:
//! where the ink at each dot came from, and where it will end up. Each picture then only looks up
//! ink, so any moment can be drawn, forwards and backwards, and costs the same.
use crate::font;
use crate::paint::{Canvas, blend, byte};
use std::thread::{self, JoinHandle};

/// Space between two small dots. The dots of the number are two apart.
const STEP: f32 = 6.4;
/// The grid of small dots, and where its first one is.
const W: usize = 71;
const H: usize = 63;
const LEFT: f32 = 220.0 - 35.0 * STEP;
const TOP: f32 = 176.0 - 21.0 * STEP;
/// The ink is twice as fine as the dots.
const FINE_W: usize = W * 2;
const FINE_H: usize = H * 2;
/// Radius of the dots of the number, and of the small ones.
const BIG: f32 = 5.76;
const SMALL: f32 = 3.25;
/// Moments that are worked out. The ones in between are blended.
const MOMENTS: usize = 180;
/// How far the ink spreads while it gets liquid, up to soft bodies.
const SPREAD: [f32; 5] = [1.0, 1.7, 2.6, 3.7, 5.0];
/// Whirls that carry each other along: middle, strength and size.
const WHIRLS: [[f32; 4]; 5] =
    [[18.0, 27.0, 760.0, 10.0], [53.0, 19.0, -640.0, 9.0], [50.0, 40.0, 760.0, 11.0], [27.0, 45.0, -700.0, 11.0], [35.0, 13.0, 400.0, 8.0]];

/// A box in pixels: left, top, right, bottom.
pub type Area = [i32; 4];

pub fn join(a: Area, b: Area) -> Area {
    if a[0] >= a[2] || a[1] >= a[3] {
        return b;
    }
    if b[0] >= b[2] || b[1] >= b[3] {
        return a;
    }
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// Starts and ends without a jolt.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn colour(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |c, s| c << 8 | (mix((a >> s & 255) as f32, (b >> s & 255) as f32, t) + 0.5) as u32)
}

/// How hard the current pushes. It builds up quickly, dies down slowly and is never level, so
/// nothing starts or stops on the way.
fn push(s: f32) -> f32 {
    s.powf(1.25) * (1.0 - s).powf(1.9)
}

/// How a whirl moves something that is this far from its middle.
fn whirl(x: f32, y: f32, strength: f32, size: f32) -> [f32; 2] {
    let far = x * x + y * y + 0.01;
    let q = strength * (1.0 - (-far / (size * size)).exp()) / far;
    [-y * q, x * q]
}

/// A place for every dot, in 200ths of a dot. The numbers are small, so two bytes are enough.
type Places = Vec<[i16; 2]>;

/// The current, as places of the ink at each moment.
struct Current {
    from: Vec<Places>,
    to: Vec<Places>,
}

/// The push at each moment, which add up to one, and where the whirls are.
fn whirls() -> (Vec<f32>, Vec<[[f32; 2]; 5]>) {
    let mut strength: Vec<f32> = (0..MOMENTS).map(|n| push((n as f32 + 0.5) / MOMENTS as f32)).collect();
    let all: f32 = strength.iter().sum();
    strength.iter_mut().for_each(|s| *s /= all);
    let mut at = WHIRLS.map(|w| [w[0], w[1]]);
    let mut list = vec![];
    for z in &strength {
        list.push(at);
        let old = at;
        for (i, a) in at.iter_mut().enumerate() {
            for (j, w) in WHIRLS.iter().enumerate().filter(|w| w.0 != i) {
                let v = whirl(old[i][0] - old[j][0], old[i][1] - old[j][1], w[2], w[3]);
                *a = [a[0] + v[0] * z * 0.55, a[1] + v[1] * z * 0.55];
            }
        }
    }
    (strength, list)
}

fn speed(whirls: &[[f32; 2]; 5], x: f32, y: f32) -> [f32; 2] {
    let mut sum = [0.0; 2];
    for (at, w) in whirls.iter().zip(&WHIRLS) {
        let v = whirl(x - at[0], y - at[1], w[2], w[3]);
        sum = [sum[0] + v[0], sum[1] + v[1]];
    }
    // The edges of the window hold it back.
    let edge = ((x + 3.0).min(W as f32 + 2.0 - x).min(y + 3.0).min(H as f32 + 2.0 - y) / 9.0).clamp(0.0, 1.0);
    sum.map(|v| v * edge * (2.0 - edge))
}

/// Follows the ink through all moments: back to the start, or on to the end.
fn follow(on: bool) -> Vec<Places> {
    let (strength, whirls) = whirls();
    let own = |k: usize| [(k % W) as f32, (k / W) as f32];
    let mut now: Vec<[f32; 2]> = (0..W * H).map(own).collect();
    let small = |list: &[[f32; 2]]| list.iter().map(|p| p.map(|v| (v * 200.0) as i16)).collect::<Places>();
    let mut all = vec![small(&now)];
    for i in 0..MOMENTS {
        let n = if on { MOMENTS - 1 - i } else { i };
        let z = if on { strength[n] } else { -strength[n] };
        now = (0..W * H)
            .map(|k| {
                let [x, y] = own(k);
                let half = speed(&whirls[n], x, y);
                let v = speed(&whirls[n], x + half[0] * z / 2.0, y + half[1] * z / 2.0);
                let (x, y) = (x + v[0] * z, y + v[1] * z);
                let (cx, cy) = (x.clamp(0.0, W as f32 - 1.001), y.clamp(0.0, H as f32 - 1.001));
                let (a, b, c) = (cx.fract(), cy.fract(), cy as usize * W + cx as usize);
                let at = |i: usize| mix(mix(now[c][i], now[c + 1][i], a), mix(now[c + W][i], now[c + W + 1][i], a), b);
                [at(0) + x - cx, at(1) + y - cy]
            })
            .collect();
        all.push(small(&now));
    }
    if on {
        all.reverse();
    }
    all
}

/// A number as ink: first its dots, and then ever more liquid.
struct Ink {
    layers: Vec<Vec<f32>>,
    /// The dots that belong to the number.
    big: Vec<bool>,
}

/// How far apart the middles of two neighbouring characters are.
fn advance(a: char, b: char) -> i32 {
    match (a, b) {
        (_, '.') => 13,
        ('.', _) => 5,
        _ => 12,
    }
}

impl Ink {
    fn new(text: &str, middle: f32) -> Self {
        let (mut dots, mut big) = (vec![0.0f32; FINE_W * FINE_H], vec![false; W * H]);
        let chars: Vec<char> = text.chars().collect();
        let wide = chars.windows(2).map(|c| advance(c[0], c[1])).sum::<i32>() + if chars.is_empty() { 0 } else { 8 };
        let (mut left, top) = (35 - wide / 2, ((middle - TOP) / STEP).round() as i32 - 6);
        for (i, &c) in chars.iter().enumerate() {
            // The font's own full stop is five dots, which look like a comma at this size.
            let bits = if c == '.' { 1 << (7 * 6) } else { font::dots(c) };
            for b in (0..60).filter(|b| bits >> b & 1 == 1) {
                // Row 0 is above the digits.
                let (x, y) = (left + b % 6 * 2, top + (b / 6 - 1) * 2);
                if (0..W as i32).contains(&x) && (0..H as i32).contains(&y) {
                    let (x, y) = (x as usize, y as usize);
                    big[y * W + x] = true;
                    for k in 0..4 {
                        dots[(y * 2 + k / 2) * FINE_W + x * 2 + k % 2] = 1.0;
                    }
                }
            }
            left += chars.get(i + 1).map_or(0, |&n| advance(c, n));
        }
        let mut layers = vec![dots];
        for spread in SPREAD {
            let across = blur(&layers[0], spread, 1, FINE_W);
            let mut soft = blur(&across, spread, FINE_W, FINE_H);
            let most = soft.iter().fold(0.001f32, |a, b| a.max(*b));
            soft.iter_mut().for_each(|v| *v = (*v / most * 1.35).min(1.0));
            layers.push(soft);
        }
        Self { layers, big }
    }

    /// How much ink is at a place of the grid, `liquid` layers deep.
    fn at(&self, [x, y]: [f32; 2], liquid: f32) -> f32 {
        let (x, y) = (x * 2.0 + 0.5, y * 2.0 + 0.5);
        if !(0.0..FINE_W as f32 - 1.0).contains(&x) || !(0.0..FINE_H as f32 - 1.0).contains(&y) {
            return 0.0;
        }
        let (a, b, c) = (x.fract(), y.fract(), y as usize * FINE_W + x as usize);
        let look = |f: &[f32]| mix(mix(f[c], f[c + 1], a), mix(f[c + FINE_W], f[c + FINE_W + 1], a), b);
        let n = liquid as usize;
        mix(look(&self.layers[n]), look(&self.layers[n + 1]), liquid.fract())
    }
}

/// Spreads ink along rows (`step` 1) or columns.
fn blur(from: &[f32], spread: f32, step: usize, long: usize) -> Vec<f32> {
    let reach = (spread * 3.0).ceil() as i32;
    let weight: Vec<f32> = (-reach..=reach).map(|k| (-((k * k) as f32) / (2.0 * spread * spread)).exp()).collect();
    let all: f32 = weight.iter().sum();
    (0..from.len())
        .map(|i| {
            let at = (i / step % long) as i32;
            let near = |k: i32| (0..long as i32).contains(&(at + k)).then(|| from[(i as i32 + k * step as i32) as usize]);
            (-reach..=reach).zip(&weight).filter_map(|(k, w)| near(k).map(|v| v * w)).sum::<f32>() / all
        })
        .collect()
}

/// Ink comes and goes from its edges: a stream gets thinner until it is gone, and never pales.
fn wet(ink: f32, part: f32) -> f32 {
    ((ink - 0.05 - (1.0 - part) * 0.95) / 0.8).clamp(0.0, 1.0)
}

pub struct Flow {
    start: Ink,
    end: Ink,
    current: Option<Current>,
    /// Still working it out.
    coming: Option<[JoinHandle<Vec<Places>>; 2]>,
}

impl Flow {
    /// The number to begin with, and the middle of its height.
    pub fn new(text: &str, middle: f32) -> Self {
        let coming = Some([thread::spawn(|| follow(false)), thread::spawn(|| follow(true))]);
        Self { start: Ink::new(text, middle), end: Ink::new("", middle), current: None, coming }
    }

    /// What it turns into. An empty text lets it flow away.
    pub fn turn_into(&mut self, text: &str, middle: f32) {
        self.end = Ink::new(text, middle);
        if let Some([from, to]) = self.coming.take() {
            self.current = from.join().ok().zip(to.join().ok()).map(|(from, to)| Current { from, to });
        }
    }

    /// Gives the memory back. After this only the start and the end can be drawn.
    pub fn rest(&mut self) {
        (self.current, self.coming) = (None, None);
    }

    /// Draws the moment `s`, from 0 to 1, and returns the part of the picture that it changed.
    pub fn draw(&self, c: &mut Canvas, s: f32, ink: u32, hot: u32) -> Area {
        let s = match self.current {
            Some(_) => s.clamp(0.0, 1.0),
            None => s.round().clamp(0.0, 1.0),
        };
        let (n, part) = (((s * MOMENTS as f32) as usize).min(MOMENTS - 1), s * MOMENTS as f32);
        let part = part - n as f32;
        // Up and down again in one swell.
        let soft = (std::f32::consts::PI * s.powf(0.74)).sin().max(0.0).powf(1.75);
        let liquid = soft * (SPREAD.len() as f32 - 0.001);
        let large = mix(SMALL, BIG, (1.0 - soft) * (1.0 - soft));
        // The old ink leaves while the new ink arrives, in the same current.
        let (old, new) = (1.0 - ease((s - 0.3) / 0.34), ease((s - 0.12) / 0.36));
        let mut area = [c.w, c.h, 0, 0];
        for k in 0..W * H {
            // Where the ink is, and how far it moves until the next moment.
            let place = |list: &dyn Fn(&Current) -> [[i16; 2]; 2]| match &self.current {
                None => ([(k % W) as f32, (k / W) as f32], 0.0),
                Some(current) => {
                    let [a, b] = list(current).map(|p| p.map(|v| f32::from(v) / 200.0));
                    ([mix(a[0], b[0], part), mix(a[1], b[1], part)], (b[0] - a[0]).hypot(b[1] - a[1]))
                }
            };
            let (mut wetness, mut pace) = (0.0, 0.0);
            if old > 0.0 {
                let (at, fast) = place(&|c| [c.from[n][k], c.from[n + 1][k]]);
                wetness += wet(self.start.at(at, liquid), old);
                pace += fast * old;
            }
            if new > 0.0 {
                let (at, fast) = place(&|c| [c.to[n][k], c.to[n + 1][k]]);
                wetness += wet(self.end.at(at, liquid), new);
                pace += fast * new;
            }
            let wetness = wetness.min(1.0);
            let (x, y) = (LEFT + (k % W) as f32 * STEP, TOP + (k / W) as f32 * STEP);
            let own = if s < 0.5 { self.start.big[k] } else { self.end.big[k] };
            // Nothing runs into the title bar.
            let r = if own { large } else { SMALL } * (wetness * wetness * (3.0 - 2.0 * wetness)).sqrt() * ((y - 40.0) / 20.0).clamp(0.0, 1.0);
            if r < 0.04 {
                continue;
            }
            // Where it runs fast and thin it takes on the accent colour.
            let warm = (pace * soft * (1.3 - wetness) * 1.7).min(0.8);
            dot(c, x, y, r, colour(ink, hot, warm), &mut area);
        }
        if area[0] >= area[2] { [0; 4] } else { area }
    }
}

/// A round dot of any size. Below a pixel it gets fainter, so that it grows without steps.
fn dot(c: &mut Canvas, x: f32, y: f32, r: f32, rgb: u32, area: &mut Area) {
    let (x, y, r) = (x * c.scale, y * c.scale, r * c.scale);
    let (size, strong) = if r < 0.8 { (0.8, r * r / 0.64) } else { (r, 1.0) };
    let e = size + 0.5;
    let (x0, y0) = (((x - e).floor() as i32).max(0), ((y - e).floor() as i32).max(0));
    let (x1, y1) = (((x + e).ceil() as i32).min(c.w), ((y + e).ceil() as i32).min(c.h));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - y;
        let row = (py * c.w) as usize;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - x;
            blend(&mut c.px[row + px as usize], rgb, byte((e - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * strong));
        }
    }
    *area = [area[0].min(x0), area[1].min(y0), area[2].max(x1), area[3].max(y1)];
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn flow() -> Flow {
        let mut f = Flow::new("0.3.0", 112.0);
        f.turn_into("0.3.0", 176.0);
        f
    }

    fn picture(f: &Flow, s: f32, k: f32) -> Canvas {
        let mut c = Canvas::new((440.0 * k) as i32, (440.0 * k) as i32, k, Some(0));
        f.draw(&mut c, s, 0xffffff, 0xffffff);
        c
    }

    #[test]
    fn it_begins_and_ends_as_the_apps_own_dots() {
        let f = flow();
        for (s, middle) in [(0.0, 112.0), (1.0, 176.0)] {
            let mut own = Canvas::new(440, 440, 1.0, Some(0));
            // The digits as the app draws them, which are 12.8 apart at this size.
            for (c, x) in [('0', 79.2), ('3', 194.4), ('0', 309.6)] {
                for b in (0..60).filter(|b| font::dots(c) >> b & 1 == 1) {
                    own.circle(x + (b % 6) as f32 * 12.8, middle + ((b / 6) as f32 - 4.0) * 12.8, BIG, 0xffffff);
                }
            }
            for x in [162.4, 277.6] {
                own.circle(x, middle + 38.4, BIG, 0xffffff);
            }
            let c = picture(&f, s, 1.0);
            let off = c.px.iter().zip(&own.px).map(|(a, b)| (a & 255).abs_diff(b & 255)).max().unwrap();
            assert!(off < 12, "{off} at {s}");
        }
    }

    /// The complaint about an earlier animation was that it stuttered. This one may not.
    #[test]
    fn it_is_one_movement_without_jumps() {
        let f = flow();
        let mut old = picture(&f, 0.0, 1.0);
        let mut paces: Vec<f32> = vec![];
        for i in 1..=1056 {
            let new = picture(&f, i as f32 / 1056.0, 1.0);
            paces.push(new.px.iter().zip(&old.px).map(|(a, b)| (a & 255).abs_diff(b & 255) as f32).sum());
            old = new;
        }
        let top = paces.iter().fold(0.0f32, |a, b| a.max(*b));
        let jump = paces.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0f32, f32::max);
        assert!(jump < top * 0.15, "a step of {jump} with a top pace of {top}");
        assert!(paces[0] < top * 0.05 && paces[1055] < top * 0.05, "it starts and ends gently");
        let still = paces[60..900].iter().filter(|p| **p < top * 0.04).count();
        assert_eq!(still, 0, "it never stops on the way");
    }

    #[test]
    fn it_can_flow_away_and_rest() {
        let mut f = Flow::new("0.10.10", 112.0);
        f.turn_into("", 112.0);
        let lit = |f: &Flow, s: f32| picture(f, s, 1.0).px.iter().filter(|p| **p & 255 > 9).count();
        assert!(lit(&f, 0.3) > 5000);
        assert_eq!(lit(&f, 0.65), 0);
        f.rest();
        assert!(lit(&f, 0.0) > 5000 && lit(&f, 1.0) == 0);
        // No text at all, characters that are not digits, and more than fits.
        for text in ["", "a-b", "100.200.300.400"] {
            picture(&Flow::new(text, 20.0), 0.0, 1.5);
        }
    }

    /// `.\build.ps1 test --package perfdiag-setup speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let start = Instant::now();
        let f = flow();
        println!("prepared in {:?}", start.elapsed());
        for k in [1.0f32, 1.5, 2.0] {
            let mut c = Canvas::new((440.0 * k) as i32, (440.0 * k) as i32, k, Some(0));
            let mut times: Vec<Duration> = vec![];
            for i in 0..1000 {
                let start = Instant::now();
                f.draw(&mut c, i as f32 / 1000.0, 0xf4f4f4, 0xe8adaa);
                times.push(start.elapsed());
            }
            times.sort();
            println!("scale {k}: middle {:?}, slowest 1% {:?}, worst {:?}", times[500], times[989], times[999]);
        }
    }
}
