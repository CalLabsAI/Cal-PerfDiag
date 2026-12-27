// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Lays out and draws the overlay. The preview and the real overlay window share this.
use crate::font::{self, Face};
use crate::model::{BACK, Cfg, GRAPH, Live, NUMBERS, READING, READINGS};
use crate::paint::{Canvas, Rect};

/// Sizes are in `em`, the text size, so a plan can be scaled without measuring again.
pub struct Plan {
    face: Face,
    cols: [f32; 6],
    count: usize,
    rows: usize,
    gap: f32,
    pad: (f32, f32),
    pub w: f32,
    pub h: f32,
}

/// Space above and below, compared with the sides.
const PAD_Y: f32 = 0.63;
/// How far bold moves its second copy, for the fonts that have no bold of their own.
const BOLD: f32 = 0.05;
const LINE: f32 = 1.25;
const BETWEEN: f32 = 1.0;

/// The readings to draw. One that this PC does not report is empty, and is left out.
fn shown<'a>(cfg: &'a Cfg, live: &'a Live) -> impl Iterator<Item = u8> + 'a {
    cfg.live().filter(|&id| id == GRAPH || !live.values[id as usize].is_empty())
}

/// Calls `f` with each reading and its row and column. The graph always gets its own row.
fn place(cfg: &Cfg, live: &Live, count: usize, mut f: impl FnMut(u8, usize, usize)) -> usize {
    let (mut row, mut col) = (0, 0);
    for id in shown(cfg, live) {
        if id == GRAPH && col > 0 {
            (row, col) = (row + 1, 0);
        }
        f(id, row, col);
        col += 1;
        if id == GRAPH || col == count {
            (row, col) = (row + 1, 0);
        }
    }
    row + usize::from(col > 0)
}

impl Plan {
    /// Gives `None` when every reading is off.
    pub fn new(cfg: &Cfg, live: &Live) -> Option<Self> {
        let texts = shown(cfg, live).filter(|&id| id != GRAPH).count();
        let count = (cfg.cols as usize).clamp(1, 6).min(texts.max(1));
        let face = font::choose(cfg.font, cfg.bold);
        let mut cols = [0f32; 6];
        let rows = place(cfg, live, count, |id, _, col| {
            if id != GRAPH {
                let label = if cfg.labels { font::width(face, 1.0, READING[id as usize].1) + 0.6 } else { 0.0 };
                cols[col] = cols[col].max(label + font::width(face, 1.0, &live.values[id as usize]));
            }
        });
        if rows == 0 {
            return None;
        }
        if cfg.shows(GRAPH) {
            let total = cols[..count].iter().sum::<f32>() + (count - 1) as f32 * BETWEEN;
            cols[count - 1] += (7.0 - total).max(0.0);
        }
        let px = |v: u8| v as f32 / cfg.size.max(1) as f32;
        let (gap, pad) = (px(cfg.gap), (px(cfg.pad), px(cfg.pad) * PAD_Y));
        let w = cols[..count].iter().sum::<f32>() + (count - 1) as f32 * BETWEEN + pad.0 * 2.0;
        let h = rows as f32 * LINE + (rows - 1) as f32 * gap + pad.1 * 2.0;
        Some(Self { face, cols, count, rows, gap, pad, w, h })
    }

    /// Draws at a given text size on a see-through canvas that fits exactly.
    pub fn draw(&self, cfg: &Cfg, live: &Live, em: f32, scale: f32) -> Canvas {
        let size = |v: f32| (v * em * scale).ceil() as i32;
        let mut c = Canvas::new(size(self.w), size(self.h), scale, None);
        let all = Rect::new(0.0, 0.0, self.w * em, self.h * em);
        let round = cfg.round as f32 / cfg.size.max(1) as f32;
        c.round(all, (round * em).min(all.h / 2.0).min(all.w / 2.0), cfg.colours[BACK], cfg.back as u32 * 255 / 100);
        let inside = (self.w - self.pad.0 * 2.0) * em;
        debug_assert!(self.rows <= READINGS);
        place(cfg, live, self.count, |id, row, col| {
            let x = (self.pad.0 + self.cols[..col].iter().sum::<f32>() + col as f32 * BETWEEN) * em;
            let mid = (self.pad.1 + row as f32 * (LINE + self.gap) + LINE / 2.0) * em;
            if id == GRAPH {
                let step = inside / (live.graph.len().max(2) - 1) as f32;
                let at = |(i, v): (usize, &f32)| (x + i as f32 * step, mid + (0.5 - v.clamp(0.0, 1.0)) * em);
                let points: Vec<_> = live.graph.iter().enumerate().map(at).collect();
                c.line(&points, 1.25, cfg.colours[NUMBERS]);
                return;
            }
            if cfg.labels {
                self.write(&mut c, cfg, em, x, mid, READING[id as usize].1, cfg.label_colour(id));
            }
            let value = &live.values[id as usize];
            let x = x + self.cols[col] * em - font::width(self.face, em, value);
            self.write(&mut c, cfg, em, x, mid, value, cfg.number_colour(id));
        });
        c
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, c: &mut Canvas, cfg: &Cfg, em: f32, x: f32, mid: f32, s: &str, rgb: u32) {
        let copies: &[f32] = if cfg.bold && self.face != Face::Own { &[0.0, BOLD] } else { &[0.0] };
        if cfg.outline {
            let d = (em * 0.07).max(1.0 / c.scale);
            for (right, down) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                for copy in copies {
                    c.text(self.face, em, x + copy * em + right * d, mid + down * d, s, cfg.colours[BACK]);
                }
            }
        }
        for copy in copies {
            c.text(self.face, em, x + copy * em, mid, s, rgb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Family, Font, built_in, sample};

    #[test]
    fn every_mix_of_settings_draws() {
        let live = sample::live();
        for preset in 0..4 {
            for cols in 0..=7 {
                for labels in [false, true] {
                    let cfg = Cfg { cols, labels, gap: 12, ..built_in(preset) };
                    let plan = Plan::new(&cfg, &live).unwrap();
                    let c = plan.draw(&cfg, &live, 11.0, 1.25);
                    assert!(c.px.iter().any(|p| *p != 0));
                }
            }
        }
    }

    #[test]
    fn every_style_changes_the_picture() {
        let live = sample::live();
        let draw = |cfg: &Cfg| Plan::new(cfg, &live).unwrap().draw(cfg, &live, cfg.size as f32, 1.0);
        let arial = Font::Installed(Family::new("Arial").unwrap());
        for font in [Font::Dots, Font::Plain, arial] {
            let plain = Cfg { font, back: 0, ..built_in(1) };
            let first = draw(&plain);
            for new in [Cfg { bold: true, ..plain }, Cfg { outline: true, ..plain }, Cfg { pad: 24, ..plain }] {
                let c = draw(&new);
                assert!(c.w != first.w || c.px != first.px, "{new:?}");
            }
            let solid = Cfg { back: 100, ..plain };
            assert!(draw(&solid).px != draw(&Cfg { round: 20, ..solid }).px);
            draw(&Cfg { pad: 0, round: 20, size: 10, on: 1, ..solid });
        }
        assert!(draw(&Cfg { font: arial, ..built_in(1) }).px != draw(&Cfg { font: Font::Plain, ..built_in(1) }).px);
    }

    #[test]
    fn no_readings_means_no_overlay() {
        assert!(Plan::new(&Cfg { on: 0, ..built_in(1) }, &sample::live()).is_none());
        assert!(Plan::new(&Cfg { on: 1 << GRAPH, ..built_in(1) }, &sample::live()).is_some());
    }

    #[test]
    fn readings_the_pc_does_not_give_are_left_out() {
        let (cfg, mut live) = (built_in(1), sample::live());
        let all = Plan::new(&cfg, &live).unwrap().rows;
        live.values[5].clear();
        assert_eq!(Plan::new(&cfg, &live).unwrap().rows, all - 1);
    }

    #[test]
    fn the_graph_takes_a_whole_row() {
        let mut cfg = Cfg { cols: 2, ..built_in(1) };
        cfg.reorder(GRAPH, 1);
        let mut seen = vec![];
        let rows = place(&cfg, &sample::live(), 2, |id, r, c| seen.push((id, r, c)));
        assert_eq!(seen[..3], [(0, 0, 0), (GRAPH, 1, 0), (1, 2, 0)]);
        assert_eq!(rows, 5);
    }
}
