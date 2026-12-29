// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Writes icons, version details and the like for the exe and the DLL to an object file by hand,
//! so no resource compiler is needed. Used by both build scripts.
use std::env;

/// Ids with their data.
type Items = Vec<(u32, Vec<u8>)>;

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

/// The version details that Windows shows for a file. `kind` is 1 for a program and 2 for a DLL.
pub fn version(about: &str, file: &str, kind: u32) -> Vec<u8> {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = version.split('.').map(|v| v.parse().unwrap()).collect();
    let (high, low) = (n[0] << 16 | n[1], n[2] << 16);
    let fixed: Vec<u8> = [0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, kind, 0, 0, 0]
        .iter()
        .flat_map(|v: &u32| v.to_le_bytes())
        .collect();
    let strings: Vec<_> = [
        ("CompanyName", "Cal"),
        ("FileDescription", about),
        ("FileVersion", &version),
        ("InternalName", file.split('.').next().unwrap_or(file)),
        ("OriginalFilename", file),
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

/// One object file with a `.rsrc` section: type, then id, then language, then data.
pub fn object(types: &[(u32, Items)]) -> Vec<u8> {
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
    for (kind, list) in types {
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
    obj
}
