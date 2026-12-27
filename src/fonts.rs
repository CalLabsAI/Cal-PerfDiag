// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Fonts installed in Windows, for the overlay. Their outlines are copied into the same form as
//! the app's own font, so one renderer draws both and the exe does not grow.
use crate::font;
use crate::model::Family;
use std::{mem, ptr};
use windows_sys::Win32::{Foundation::LPARAM, Graphics::Gdi::*};

/// Names of every font that can be used, in alphabetical order.
pub fn installed() -> Vec<String> {
    unsafe extern "system" fn each(font: *const LOGFONTW, _: *const TEXTMETRICW, kind: u32, out: LPARAM) -> i32 {
        // SAFETY: Windows passes a valid font, and `out` is the list given below.
        let (name, out) = unsafe { (Family((*font).lfFaceName).name(), &mut *(out as *mut Vec<String>)) };
        // Names with an @ are the same fonts turned on their side.
        if kind & TRUETYPE_FONTTYPE != 0 && !name.is_empty() && !name.starts_with('@') && name.chars().all(font::has) {
            out.push(name);
        }
        1
    }
    let mut names: Vec<String> = vec![];
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        let mut want: LOGFONTW = mem::zeroed();
        want.lfCharSet = ANSI_CHARSET; // Leaves out fonts that only hold symbols.
        EnumFontFamiliesExW(dc, &want, Some(each), (&raw mut names) as LPARAM, 0);
        DeleteDC(dc);
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// The outlines of one font in the form `build.rs` describes, and how far the baseline is below
/// the middle of a capital. `None` when the font is not installed on this PC.
pub fn load(family: &Family, bold: bool) -> Option<(Vec<u8>, f32)> {
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        let mut want: LOGFONTW = mem::zeroed();
        want.lfHeight = -1000; // One unit is then a thousandth of the text size.
        want.lfWeight = if bold { FW_BOLD } else { FW_NORMAL } as i32;
        want.lfCharSet = DEFAULT_CHARSET;
        want.lfOutPrecision = OUT_TT_ONLY_PRECIS;
        want.lfFaceName = family.0;
        let font = CreateFontIndirectW(&want);
        let old = SelectObject(dc, font);
        // Windows quietly picks another font when this one is missing.
        let mut got = [0u16; 32];
        GetTextFaceW(dc, 32, got.as_mut_ptr());
        let found = Family(got).name().eq_ignore_ascii_case(&family.name());
        let made = found.then(|| outlines(dc));
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
        made
    }
}

unsafe fn outlines(dc: HDC) -> (Vec<u8>, f32) {
    let (mut table, mut body, mut count, mut base) = (vec![], vec![], 0u16, 0.36);
    for code in (0x20..0x7f).chain([0xb0]).chain(0xc0..0x100) {
        let Some((advance, bounds, shape)) = (unsafe { glyph(dc, code) }) else { continue };
        table.extend(code.to_le_bytes());
        table.extend(advance.to_le_bytes());
        table.extend((body.len() as u32).to_le_bytes());
        bounds.iter().for_each(|v| body.extend(v.to_le_bytes()));
        body.extend(shape);
        count += 1;
        if code == u16::from(b'H') {
            base = (bounds[3] as f32 / 2000.0).clamp(0.2, 0.5);
        }
    }
    ([count.to_le_bytes().to_vec(), table, body].concat(), base)
}

/// Advance width, bounds and outline of one character.
unsafe fn glyph(dc: HDC, code: u16) -> Option<(u16, [i16; 4], Vec<u8>)> {
    let mut index = 0;
    let same = FIXED { fract: 0, value: 1 };
    let none = FIXED { fract: 0, value: 0 };
    let turn = MAT2 { eM11: same, eM12: none, eM21: none, eM22: same };
    let how = GGO_NATIVE | GGO_UNHINTED;
    let data = unsafe {
        GetGlyphIndicesW(dc, &code, 1, &mut index, GGI_MARK_NONEXISTING_GLYPHS);
        if index == 0xffff {
            return None;
        }
        let mut about: GLYPHMETRICS = mem::zeroed();
        let size = GetGlyphOutlineW(dc, code.into(), how, &mut about, 0, ptr::null_mut(), &turn);
        if size == u32::MAX {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if size > 0 && GetGlyphOutlineW(dc, code.into(), how, &mut about, size, data.as_mut_ptr().cast(), &turn) == u32::MAX {
            return None;
        }
        (about.gmCellIncX.max(0) as u16, data)
    };
    let (bounds, shape) = convert(&data.1);
    Some((data.0, bounds, shape))
}

/// Turns the outline Windows gives into moves (1), lines (2) and curves (3), ending with 0.
fn convert(data: &[u8]) -> ([i16; 4], Vec<u8>) {
    let (mut out, mut bounds) = (vec![], [i16::MAX, i16::MAX, i16::MIN, i16::MIN]);
    let mut put = |op: u8, points: &[(f32, f32)]| {
        out.push(op);
        for &(x, y) in points {
            let (x, y) = (x.round() as i16, y.round() as i16);
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
            out.extend(x.to_le_bytes());
            out.extend(y.to_le_bytes());
        }
    };
    let half = |at: usize| data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    // A fraction, then a whole number.
    let fixed = |at: usize| half(at + 2) as i16 as f32 + half(at) as f32 / 65536.0;
    let point = |at: usize| (fixed(at), fixed(at + 4));
    let mut at = 0;
    while at + 16 <= data.len() {
        let end = at + (half(at) as usize | (half(at + 2) as usize) << 16).max(16);
        put(1, &[point(at + 8)]);
        at += 16;
        while at + 4 <= end.min(data.len()) {
            let (curved, count) = (half(at) == TT_PRIM_QSPLINE as u16, half(at + 2) as usize);
            let p = |i: usize| point(at + 4 + i * 8);
            if curved {
                // The points between two bends are left out, because they are halfway.
                for i in 0..count.saturating_sub(1) {
                    let (bend, next) = (p(i), p(i + 1));
                    let to = if i + 2 == count { next } else { ((bend.0 + next.0) / 2.0, (bend.1 + next.1) / 2.0) };
                    put(3, &[bend, to]);
                }
            } else {
                (0..count).for_each(|i| put(2, &[p(i)]));
            }
            at += 4 + count * 8;
        }
        at = end;
    }
    out.push(0);
    (if out.len() > 1 { bounds } else { [0; 4] }, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_fonts_load() {
        let names = installed();
        assert!(names.iter().any(|n| n == "Arial"), "{} fonts", names.len());
        let arial = Family::new("arial").unwrap();
        let ((data, base), bold) = (load(&arial, false).unwrap(), load(&arial, true).unwrap().0);
        assert!((0.33..0.39).contains(&base), "{base}");
        assert!(data != bold && data.len() > 5000);
        assert!(load(&Family::new("No Such Font").unwrap(), false).is_none());
    }

    #[test]
    fn a_damaged_outline_does_no_harm() {
        assert_eq!(convert(&[]), ([0; 4], vec![0]));
        for n in 0..64 {
            convert(&vec![255; n]);
            convert(&vec![1; n]);
        }
    }
}
