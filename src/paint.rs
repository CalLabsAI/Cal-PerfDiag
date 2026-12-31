// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! A small software renderer. Positions are in window units and are scaled to pixels here.
//! Pixels are premultiplied `0xAARRGGBB`, which is what Windows expects.

/// The logo as rows of dots, left to right from bit 0.
pub const LOGO: [u16; 8] = [
    0b0000001000000, 0b0000010100000, 0b0000010100000, 0b0000010100000,
    0b0000100010000, 0b0000100010000, 0b0100100001110, 0b0011000000000,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn mid(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn grow(&self, by: f32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + by * 2.0, self.h + by * 2.0)
    }
    pub fn meet(&self, o: &Rect) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Self::new(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
}

pub struct Canvas {
    pub px: Vec<u32>,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    clip: [i32; 4],
    cover: Vec<f32>,
}

#[inline]
pub fn blend(under: &mut u32, rgb: u32, alpha: u32) {
    match alpha {
        0 => {}
        255 => *under = 0xff00_0000 | rgb,
        _ => {
            let over = 0xff00_0000 | rgb;
            let mix = |d: u32, s: u32| {
                let t = d * (255 - alpha) + s * alpha + 0x0080_0080;
                ((t + ((t >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
            };
            let low = mix(*under & 0x00ff_00ff, over & 0x00ff_00ff);
            let high = mix(*under >> 8 & 0x00ff_00ff, over >> 8 & 0x00ff_00ff);
            *under = high << 8 | low;
        }
    }
}

#[inline]
pub fn byte(cover: f32) -> u32 {
    (cover.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}

impl Canvas {
    /// `back` of `None` gives a see-through canvas.
    pub fn new(w: i32, h: i32, scale: f32, back: Option<u32>) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        let px = vec![back.map_or(0, |c| 0xff00_0000 | c); (w * h) as usize];
        Self { px, w, h, scale, clip: [0, 0, w, h], cover: Vec::new() }
    }

    pub fn clip(&mut self, r: Option<Rect>) {
        self.clip = match r {
            None => [0, 0, self.w, self.h],
            Some(r) => {
                let e = |v: f32, max: i32| ((v * self.scale).round() as i32).clamp(0, max);
                [e(r.x, self.w), e(r.y, self.h), e(r.right(), self.w), e(r.bottom(), self.h)]
            }
        };
    }

    /// Runs `cover` for every pixel centre near a box, given in pixels.
    #[inline]
    fn each(&mut self, b: [f32; 4], rgb: u32, alpha: u32, cover: impl Fn(f32, f32) -> f32) {
        let [cx0, cy0, cx1, cy1] = self.clip;
        let (x0, x1) = ((b[0].floor() as i32).max(cx0), (b[2].ceil() as i32).min(cx1));
        let (y0, y1) = ((b[1].floor() as i32).max(cy0), (b[3].ceil() as i32).min(cy1));
        for y in y0..y1 {
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                let a = byte(cover(x as f32 + 0.5, y as f32 + 0.5));
                blend(&mut self.px[row + x as usize], rgb, a * alpha / 255);
            }
        }
    }

    /// A box with sharp edges, always on whole pixels.
    pub fn fill(&mut self, r: Rect, rgb: u32) {
        let s = self.scale;
        let [cx0, cy0, cx1, cy1] = self.clip;
        let (x0, x1) = (((r.x * s).round() as i32).max(cx0), ((r.right() * s).round() as i32).min(cx1));
        let (y0, y1) = (((r.y * s).round() as i32).max(cy0), ((r.bottom() * s).round() as i32).min(cy1));
        for y in y0..y1 {
            if x1 > x0 {
                self.px[(y * self.w + x0) as usize..(y * self.w + x1) as usize].fill(0xff00_0000 | rgb);
            }
        }
    }

    /// A horizontal line that is never thinner than one pixel.
    pub fn rule(&mut self, x: f32, y: f32, w: f32, thick: f32, rgb: u32) {
        let (y, t) = ((y * self.scale).round() / self.scale, (thick * self.scale).round().max(1.0) / self.scale);
        self.fill(Rect::new(x, y, w, t), rgb);
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, rgb: u32) {
        let (x, y, r) = (x * self.scale, y * self.scale, r * self.scale);
        let b = [x - r - 0.5, y - r - 0.5, x + r + 0.5, y + r + 0.5];
        if r >= 1.5 {
            self.each(b, rgb, 255, |px, py| r + 0.5 - ((px - x) * (px - x) + (py - y) * (py - y)).sqrt());
        } else {
            // Tiny dots: count 16 points in each pixel, so their size stays even.
            self.each(b, rgb, 255, |px, py| {
                let mut n = 0;
                for i in 0..16 {
                    let (dx, dy) = (px - x + (i % 4) as f32 * 0.25 - 0.375, py - y + (i / 4) as f32 * 0.25 - 0.375);
                    n += i32::from(dx * dx + dy * dy <= r * r);
                }
                n as f32 / 16.0
            });
        }
    }

    pub fn ring(&mut self, x: f32, y: f32, r: f32, thick: f32, rgb: u32) {
        let s = self.scale;
        let (x, y, r, half) = (x * s, y * s, r * s, thick * s / 2.0);
        let e = r + half + 0.5;
        self.each([x - e, y - e, x + e, y + e], rgb, 255, |px, py| {
            half + 0.5 - (((px - x) * (px - x) + (py - y) * (py - y)).sqrt() - r).abs()
        });
    }

    /// Distance from a rounded box, in pixels. Negative is inside.
    fn edge(&self, r: Rect, radius: f32) -> impl Fn(f32, f32) -> f32 + use<> {
        let s = self.scale;
        let (cx, cy) = ((r.x + r.w / 2.0) * s, (r.y + r.h / 2.0) * s);
        let k = radius * s;
        let (hw, hh) = (r.w * s / 2.0 - k, r.h * s / 2.0 - k);
        move |x, y| {
            let (dx, dy) = ((x - cx).abs() - hw, (y - cy).abs() - hh);
            let (ox, oy) = (dx.max(0.0), dy.max(0.0));
            (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - k
        }
    }

    fn bounds(&self, r: Rect, by: f32) -> [f32; 4] {
        let s = self.scale;
        [r.x * s - by, r.y * s - by, r.right() * s + by, r.bottom() * s + by]
    }

    fn snap(&self, r: Rect) -> Rect {
        let e = |v: f32| (v * self.scale).round() / self.scale;
        Rect::new(e(r.x), e(r.y), e(r.right()) - e(r.x), e(r.bottom()) - e(r.y))
    }

    pub fn round(&mut self, r: Rect, radius: f32, rgb: u32, alpha: u32) {
        let r = self.snap(r);
        let d = self.edge(r, radius);
        self.each(self.bounds(r, 0.0), rgb, alpha, |x, y| 0.5 - d(x, y));
    }

    /// An outline drawn inside the box.
    pub fn frame(&mut self, r: Rect, radius: f32, thick: f32, rgb: u32) {
        let r = self.snap(r);
        let t = (thick * self.scale).round().max(1.0);
        let d = self.edge(r, radius);
        self.each(self.bounds(r, 0.0), rgb, 255, |x, y| {
            let d = d(x, y);
            (0.5 - d).min(d + t + 0.5)
        });
    }

    /// Paints everything outside the rounded corners of a box.
    pub fn corners(&mut self, r: Rect, radius: f32, rgb: u32) {
        let r = self.snap(r);
        let d = self.edge(r, radius);
        self.each(self.bounds(r, 0.0), rgb, 255, |x, y| 0.5 + d(x, y));
    }

    pub fn shadow(&mut self, r: Rect) {
        let r = Rect::new(r.x, r.y + 8.0, r.w, r.h);
        let (d, soft) = (self.edge(r, 6.0), 26.0 * self.scale);
        self.each(self.bounds(r, soft), 0, 130, |x, y| {
            let t = (0.5 - d(x, y) / soft / 2.0).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        });
    }

    /// A joined line through the points.
    pub fn line(&mut self, points: &[(f32, f32)], thick: f32, rgb: u32) {
        let (s, half) = (self.scale, thick * self.scale / 2.0);
        let fold = |f: fn(f32, f32) -> f32, v: f32, i: fn(&(f32, f32)) -> f32| points.iter().map(i).fold(v, f) * s;
        let x0 = (fold(f32::min, f32::MAX, |p| p.0) - half - 1.0).floor();
        let y0 = (fold(f32::min, f32::MAX, |p| p.1) - half - 1.0).floor();
        let w = ((fold(f32::max, f32::MIN, |p| p.0) + half + 1.0).ceil() - x0) as i32;
        let h = ((fold(f32::max, f32::MIN, |p| p.1) + half + 1.0).ceil() - y0) as i32;
        if points.len() < 2 || w <= 0 || h <= 0 {
            return;
        }
        let mut cover = std::mem::take(&mut self.cover);
        cover.clear();
        cover.resize((w * h) as usize, 0.0);
        for p in points.windows(2) {
            let (ax, ay) = (p[0].0 * s - x0, p[0].1 * s - y0);
            let (dx, dy) = (p[1].0 * s - x0 - ax, p[1].1 * s - y0 - ay);
            let len = (dx * dx + dy * dy).max(1e-6);
            let e = half + 0.5;
            let span = |a: f32, d: f32, max: i32| {
                (((a.min(a + d) - e).floor() as i32).max(0), ((a.max(a + d) + e).ceil() as i32).min(max))
            };
            let ((xa, xb), (ya, yb)) = (span(ax, dx, w), span(ay, dy, h));
            for y in ya..yb {
                for x in xa..xb {
                    let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                    let t = ((px * dx + py * dy) / len).clamp(0.0, 1.0);
                    let (qx, qy) = (px - dx * t, py - dy * t);
                    let c = &mut cover[(y * w + x) as usize];
                    *c = c.max(e - (qx * qx + qy * qy).sqrt());
                }
            }
        }
        self.pour(&cover, x0 as i32, y0 as i32, w, h, rgb, false);
        self.cover = cover;
    }

    /// Starts a filled shape. The box is in pixels and must hold every point.
    pub fn shape(&mut self, b: [f32; 4]) -> Shape {
        let (x0, y0) = (b[0].floor(), b[1].floor());
        let (w, h) = ((b[2].ceil() - x0) as i32 + 2, (b[3].ceil() - y0) as i32 + 1);
        let mut cover = std::mem::take(&mut self.cover);
        cover.clear();
        cover.resize((w * h) as usize, 0.0);
        Shape { cover, x0, y0, w, h, at: (0.0, 0.0), start: (0.0, 0.0) }
    }

    pub fn finish(&mut self, mut shape: Shape, rgb: u32) {
        shape.close();
        self.pour(&shape.cover, shape.x0 as i32, shape.y0 as i32, shape.w, shape.h, rgb, true);
        self.cover = shape.cover;
    }

    #[allow(clippy::too_many_arguments)]
    fn pour(&mut self, cover: &[f32], x0: i32, y0: i32, w: i32, h: i32, rgb: u32, sum: bool) {
        let [cx0, cy0, cx1, cy1] = self.clip;
        for y in cy0.max(y0)..cy1.min(y0 + h) {
            let from = &cover[((y - y0) * w) as usize..((y - y0 + 1) * w) as usize];
            let mut total = 0.0;
            for (i, c) in from.iter().enumerate() {
                total = if sum { total + c } else { *c };
                let x = x0 + i as i32;
                if x >= cx0 && x < cx1 {
                    blend(&mut self.px[(y * self.w + x) as usize], rgb, byte(total.abs()));
                }
            }
        }
    }

    /// Draws another canvas on top, faded by `alpha` of 255. The position is in pixels.
    pub fn blit(&mut self, from: &Canvas, x0: i32, y0: i32, alpha: u32) {
        let [cx0, cy0, cx1, cy1] = self.clip;
        for y in cy0.max(y0)..cy1.min(y0 + from.h) {
            for x in cx0.max(x0)..cx1.min(x0 + from.w) {
                let s = from.px[((y - y0) * from.w + x - x0) as usize];
                let d = &mut self.px[(y * self.w + x) as usize];
                let keep = 255 - (s >> 24) * alpha / 255;
                let mix = |shift: u32| (((s >> shift & 255) * alpha + (*d >> shift & 255) * keep + 127) / 255).min(255) << shift;
                *d = mix(0) | mix(8) | mix(16) | mix(24);
            }
        }
    }
}

/// Collects how much of each pixel a filled shape covers. Points are in pixels.
pub struct Shape {
    cover: Vec<f32>,
    x0: f32,
    y0: f32,
    w: i32,
    h: i32,
    at: (f32, f32),
    start: (f32, f32),
}

impl Shape {
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.at = (x - self.x0, y - self.y0);
        self.start = self.at;
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        self.edge((x - self.x0, y - self.y0));
    }

    pub fn curve_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, c, b) = (self.at, (cx - self.x0, cy - self.y0), (x - self.x0, y - self.y0));
        let bend = (a.0 - 2.0 * c.0 + b.0).abs() + (a.1 - 2.0 * c.1 + b.1).abs();
        let steps = (bend * 2.0).sqrt().ceil().clamp(1.0, 24.0);
        for i in 1..=steps as i32 {
            let t = i as f32 / steps;
            let u = 1.0 - t;
            let at = |a: f32, c: f32, b: f32| u * u * a + 2.0 * u * t * c + t * t * b;
            self.edge((at(a.0, c.0, b.0), at(a.1, c.1, b.1)));
        }
    }

    fn close(&mut self) {
        if self.at != self.start {
            self.edge(self.start);
        }
    }

    /// Adds one edge using signed area, so a running sum along the row gives the cover.
    fn edge(&mut self, to: (f32, f32)) {
        let from = std::mem::replace(&mut self.at, to);
        if from.1 == to.1 {
            return;
        }
        let (dir, a, b) = if from.1 < to.1 { (1.0, from, to) } else { (-1.0, to, from) };
        let slope = (b.0 - a.0) / (b.1 - a.1);
        let mut x = if a.1 < 0.0 { a.0 - a.1 * slope } else { a.0 };
        let far = (self.w - 2) as f32;
        for y in (a.1.max(0.0) as i32)..self.h.min(b.1.ceil() as i32) {
            let row = &mut self.cover[(y * self.w) as usize..((y + 1) * self.w) as usize];
            let dy = (y as f32 + 1.0).min(b.1) - (y as f32).max(a.1);
            let next = x + slope * dy;
            let d = dy * dir;
            let (x0, x1) = (x.min(next).clamp(0.0, far), x.max(next).clamp(0.0, far));
            x = next;
            let (first, last) = (x0.floor(), x1.ceil());
            let i = first as usize;
            if last <= first + 1.0 {
                let right = (x0 + x1) * 0.5 - first;
                row[i] += d * (1.0 - right);
                row[i + 1] += d * right;
                continue;
            }
            let s = 1.0 / (x1 - x0);
            let (head, tail) = (1.0 - (x0 - first), x1 - last + 1.0);
            let (area0, area1) = (0.5 * s * head * head, 0.5 * s * tail * tail);
            let end = last as usize;
            row[i] += d * area0;
            if end == i + 2 {
                row[i + 1] += d * (1.0 - area0 - area1);
            } else {
                let one = s * (0.5 + head);
                row[i + 1] += d * (one - area0);
                row[i + 2..end - 1].iter_mut().for_each(|c| *c += d * s);
                row[end - 1] += d * (1.0 - (one + (end - i - 3) as f32 * s) - area1);
            }
            row[end] += d * area1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_is_exact_at_both_ends() {
        let mut p = 0xff10_2030;
        blend(&mut p, 0xffffff, 0);
        assert_eq!(p, 0xff10_2030);
        blend(&mut p, 0xa0b0c0, 255);
        assert_eq!(p, 0xffa0_b0c0);
        let mut clear = 0;
        blend(&mut clear, 0xffffff, 128);
        assert_eq!(clear, 0x8080_8080);
        let mut same = 0xff7f_7f7f;
        blend(&mut same, 0x7f7f7f, 77);
        assert_eq!(same, 0xff7f_7f7f);
    }

    #[test]
    fn shapes_cover_the_right_area() {
        let mut c = Canvas::new(20, 20, 1.0, Some(0));
        let mut s = c.shape([2.0, 2.0, 12.5, 10.0]);
        s.move_to(2.0, 2.0);
        s.line_to(12.5, 2.0);
        s.line_to(12.5, 10.0);
        s.line_to(2.0, 10.0);
        c.finish(s, 0xffffff);
        assert_eq!(c.px[5 * 20 + 5], 0xffff_ffff);
        assert_eq!(c.px[5 * 20 + 12] & 255, 128);
        assert_eq!(c.px[5 * 20 + 13] & 255, 0);
        // A triangle covers half of its box.
        let mut c = Canvas::new(40, 40, 1.0, Some(0));
        let mut s = c.shape([0.0, 0.0, 40.0, 40.0]);
        s.move_to(0.0, 0.0);
        s.line_to(37.0, 40.0);
        s.line_to(0.0, 40.0);
        c.finish(s, 0xffffff);
        let area: f32 = c.px.iter().map(|p| (p & 255) as f32 / 255.0).sum();
        assert!((area - 740.0).abs() < 3.0, "{area}");
    }

    #[test]
    fn drawing_off_the_edge_is_safe() {
        let mut c = Canvas::new(30, 30, 1.5, Some(0));
        let r = Rect::new(-10.0, -10.0, 100.0, 100.0);
        c.fill(r, 1);
        c.round(r, 5.0, 2, 200);
        c.frame(r, 5.0, 1.0, 3);
        c.shadow(r);
        c.corners(r, 4.0, 5);
        c.circle(-3.0, 40.0, 9.0, 4);
        c.line(&[(-20.0, -20.0), (90.0, 70.0)], 2.0, 6);
        let other = Canvas::new(50, 50, 1.0, Some(9));
        c.blit(&other, -10, -10, 128);
        c.clip(Some(Rect::new(5.0, 5.0, 0.0, 0.0)));
        let before = c.px.clone();
        c.fill(r, 0xffffff);
        c.circle(5.0, 5.0, 9.0, 0xffffff);
        assert!(before == c.px);
    }
}
