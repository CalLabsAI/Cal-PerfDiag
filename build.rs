// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Shrinks the fonts, draws the icon, and adds icon, version and manifest to the exe.
//! The resource file is written by hand, so no resource compiler is needed.
#[allow(dead_code)]
#[path = "src/paint.rs"]
mod paint;

use paint::{Canvas, Rect};
use std::{env, fs, path::Path};
use ttf_parser::{Face, OutlineBuilder, Tag};

/// Glyph outline as bytes: 1 move, 2 line, 3 curve, 0 end. Points are little-endian i16.
struct Outline(Vec<u8>);

impl Outline {
    fn put(&mut self, op: u8, points: &[f32]) {
        self.0.push(op);
        points.iter().for_each(|p| self.0.extend((p.round() as i16).to_le_bytes()));
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.put(1, &[x, y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.put(2, &[x, y]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.put(3, &[cx, cy, x, y]);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        panic!("cubic outlines are not supported");
    }
    fn close(&mut self) {}
}

/// Doto at full weight and roundness is a grid of round dots. Keep only the grid.
struct Dots {
    bits: u64,
    min: (f32, f32),
    max: (f32, f32),
}

impl Dots {
    fn reset(&mut self) {
        (self.min, self.max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    }
    fn add(&mut self, x: f32, y: f32) {
        self.min = (self.min.0.min(x), self.min.1.min(y));
        self.max = (self.max.0.max(x), self.max.1.max(y));
    }
}

impl OutlineBuilder for Dots {
    fn move_to(&mut self, x: f32, y: f32) {
        self.reset();
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, _: f32, _: f32, x: f32, y: f32) {
        self.add(x, y);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
        self.add(x, y);
    }
    fn close(&mut self) {
        let column = ((self.min.0 + self.max.0) / 2.0 - 50.0) / 100.0;
        let row = (750.0 - (self.min.1 + self.max.1) / 2.0) / 100.0;
        assert!((column - column.round()).abs() < 0.05 && (row - row.round()).abs() < 0.05, "dot off the grid");
        assert!((-0.1..5.5).contains(&column) && (-0.1..9.5).contains(&row), "dot outside the grid: {column} {row}");
        self.bits |= 1 << (row.round() as u64 * 6 + column.round() as u64);
    }
}

fn fonts(out: &Path) {
    let data = fs::read("assets/Tomorrow-Regular.ttf").unwrap();
    let face = Face::parse(&data, 0).unwrap();
    assert_eq!(face.units_per_em(), 1000);
    let (mut table, mut body, mut count) = (Vec::new(), Vec::new(), 0u16);
    for code in (0x20..0x180).chain(0x2010..0x2040).chain([0x20ac, 0x2122]) {
        let Some(glyph) = char::from_u32(code).and_then(|c| face.glyph_index(c)) else { continue };
        let mut outline = Outline(Vec::new());
        let bounds = face.outline_glyph(glyph, &mut outline);
        outline.0.push(0);
        table.extend((code as u16).to_le_bytes());
        table.extend(face.glyph_hor_advance(glyph).unwrap().to_le_bytes());
        table.extend((body.len() as u32).to_le_bytes());
        let b = bounds.map_or([0; 4], |b| [b.x_min, b.y_min, b.x_max, b.y_max]);
        b.iter().for_each(|v| body.extend(v.to_le_bytes()));
        body.extend(outline.0);
        count += 1;
    }
    let mut file = count.to_le_bytes().to_vec();
    file.extend(table);
    file.extend(body);
    fs::write(out.join("text.bin"), file).unwrap();

    let data = fs::read("assets/Doto.ttf").unwrap();
    let mut face = Face::parse(&data, 0).unwrap();
    face.set_variation(Tag::from_bytes(b"wght"), 900.0);
    face.set_variation(Tag::from_bytes(b"ROND"), 100.0);
    let mut file = Vec::new();
    for code in (0x20u8..0x7f).map(char::from).chain(['°']) {
        let mut dots = Dots { bits: 0, min: (0.0, 0.0), max: (0.0, 0.0) };
        face.outline_glyph(face.glyph_index(code).unwrap(), &mut dots);
        file.extend(dots.bits.to_le_bytes());
    }
    fs::write(out.join("dots.bin"), file).unwrap();
}

fn icon(size: i32) -> Vec<u8> {
    let s = size as f32 / 64.0;
    let mut c = Canvas::new(size, size, s, None);
    let all = Rect::new(0.0, 0.0, 64.0, 64.0);
    c.round(all, 12.0, 0x181818, 255);
    // Small icons have no room for the unlit dots, so the lit ones grow instead.
    let (step, unlit, lit) = if size < 48 { (4.9, 0.0, 2.5) } else { (4.5, 0.783, 2.147) };
    for y in 0..13 {
        for x in 0..13 {
            let (px, py) = (32.0 + (x as f32 - 6.0) * step, 32.0 + (y as f32 - 6.0) * step);
            let corner = (x == 0 || x == 12) && (y == 0 || y == 12);
            if paint::LOGO.get(y as usize - usize::from(y > 1) * 2).is_some_and(|r| (2..10).contains(&y) && r >> x & 1 == 1) {
                c.circle(px, py + step / 2.0, lit, 0xf4f4f4);
            } else if !corner && unlit > 0.0 && !(2..10).contains(&y) {
                c.circle(px, py, unlit, 0x282828);
            }
        }
    }
    let px: Vec<u8> = c.px.iter().flat_map(|&p| straight(p)).collect();
    if size >= 256 {
        let mut file = Vec::new();
        let mut e = png::Encoder::new(&mut file, size as u32, size as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_compression(png::Compression::High);
        let rgba: Vec<u8> = px.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        e.write_header().unwrap().write_image_data(&rgba).unwrap();
        return file;
    }
    let mut file = Vec::new();
    [40, size, size * 2].iter().for_each(|v| file.extend(v.to_le_bytes()));
    [1u16, 32].iter().for_each(|v| file.extend(v.to_le_bytes()));
    file.extend([0; 24]);
    px.chunks(size as usize * 4).rev().for_each(|row| file.extend(row));
    file.extend(vec![0; ((size + 31) / 32 * 4 * size) as usize]);
    file
}

/// Premultiplied pixel to plain BGRA.
fn straight(p: u32) -> [u8; 4] {
    let a = p >> 24;
    let un = |v: u32| ((v & 255) * 255).checked_div(a).unwrap_or(0).min(255) as u8;
    [un(p), un(p >> 8), un(p >> 16), a as u8]
}

fn pad(v: &mut Vec<u8>, to: usize) {
    v.resize(v.len().next_multiple_of(to), 0);
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn node(key: &str, value: &[u8], value_len: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0; 2];
    v.extend((value_len as u16).to_le_bytes());
    v.extend(u16::from(text).to_le_bytes());
    v.extend(wide(key));
    pad(&mut v, 4);
    v.extend(value);
    for child in children {
        pad(&mut v, 4);
        v.extend(child);
    }
    let len = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&len);
    v
}

fn version() -> Vec<u8> {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = version.split('.').map(|v| v.parse().unwrap()).collect();
    let (high, low) = (n[0] << 16 | n[1], n[2] << 16);
    let fixed: Vec<u8> = [0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0]
        .iter()
        .flat_map(|v: &u32| v.to_le_bytes())
        .collect();
    let strings: Vec<_> = [
        ("CompanyName", "Cal"),
        ("FileDescription", "Cal - PerfDiag"),
        ("FileVersion", &version),
        ("InternalName", "Cal-PerfDiag"),
        ("OriginalFilename", "Cal-PerfDiag.exe"),
        ("ProductName", "Cal - PerfDiag"),
        ("ProductVersion", &version),
    ]
    .iter()
    .map(|(k, v)| node(k, &wide(v), v.len() + 1, true, &[]))
    .collect();
    let table = node("StringFileInfo", &[], 0, true, &[node("040904b0", &[], 0, true, &strings)]);
    let var = node("Translation", &[9, 4, 0xb0, 4], 4, false, &[]);
    node("VS_VERSION_INFO", &fixed, fixed.len(), false, &[table, node("VarFileInfo", &[], 0, true, &[var])])
}

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness><longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings></application>
</assembly>"#;

/// Writes one object file with a `.rsrc` section: type, then id, then language, then data.
fn resources(out: &Path) {
    let sizes = [16, 20, 24, 32, 48, 64, 256];
    let icons: Vec<_> = sizes.iter().map(|&s| icon(s)).collect();
    let mut group = [0u16, 1, sizes.len() as u16].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    for (i, (size, data)) in sizes.iter().zip(&icons).enumerate() {
        group.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend((i as u16 + 1).to_le_bytes());
    }
    let icons = icons.into_iter().enumerate().map(|(i, d)| (i as u32 + 1, d)).collect();
    type Items = Vec<(u32, Vec<u8>)>;
    let types: Vec<(u32, Items)> =
        vec![(3, icons), (14, vec![(1, group)]), (16, vec![(1, version())]), (24, vec![(1, MANIFEST.into())])];

    let items: usize = types.iter().map(|t| t.1.len()).sum();
    let ids_at = 16 + 8 * types.len();
    let langs_at = ids_at + types.iter().map(|t| 16 + 8 * t.1.len()).sum::<usize>();
    let entries_at = langs_at + items * 24;
    let mut data_at = entries_at + items * 16;
    let head = |n: usize| [vec![0; 14], (n as u16).to_le_bytes().to_vec()].concat();
    let link = |id: u32, at: usize, deeper: bool| {
        [id.to_le_bytes(), (at as u32 | u32::from(deeper) << 31).to_le_bytes()].concat()
    };
    let (mut root, mut ids, mut langs, mut entries, mut data) = (head(types.len()), vec![], vec![], vec![], vec![]);
    let (mut fixups, mut item) = (vec![], 0);
    for (kind, list) in &types {
        root.extend(link(*kind, ids_at + ids.len(), true));
        ids.extend(head(list.len()));
        for (id, bytes) in list {
            ids.extend(link(*id, langs_at + item * 24, true));
            langs.extend(head(1));
            langs.extend(link(1033, entries_at + item * 16, false));
            fixups.push((entries_at + item * 16) as u32);
            [data_at as u32, bytes.len() as u32, 0, 0].iter().for_each(|v| entries.extend(v.to_le_bytes()));
            data.extend(bytes);
            pad(&mut data, 8);
            data_at = entries_at + items * 16 + data.len();
            item += 1;
        }
    }
    let section = [root, ids, langs, entries, data].concat();

    let (machine, relative) = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => (0x8664u16, 3u16),
        "aarch64" => (0xaa64, 2),
        "x86" => (0x14c, 7),
        other => panic!("no resource support for {other}"),
    };
    let symbols_at = 60 + section.len() + fixups.len() * 10;
    let mut obj = [machine, 1].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    [0, symbols_at as u32, 1, 0].iter().for_each(|v: &u32| obj.extend(v.to_le_bytes()));
    obj.extend(b".rsrc\0\0\0");
    [0, 0, section.len() as u32, 60, 60 + section.len() as u32, 0, fixups.len() as u32, 0x4000_0040]
        .iter()
        .for_each(|v: &u32| obj.extend(v.to_le_bytes()));
    obj.extend(section);
    for at in fixups {
        obj.extend(at.to_le_bytes());
        obj.extend(0u32.to_le_bytes());
        obj.extend(relative.to_le_bytes());
    }
    obj.extend(b".rsrc\0\0\0");
    obj.extend([0, 0, 0, 0, 1, 0, 0, 0, 3, 0]);
    obj.extend(4u32.to_le_bytes());
    let file = out.join("resources.o");
    fs::write(&file, obj).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src/paint.rs");
    let out = env::var("OUT_DIR").unwrap();
    fonts(Path::new(&out));
    resources(Path::new(&out));
}
