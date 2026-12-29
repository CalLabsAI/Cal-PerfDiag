// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Gives the DLL version details, so that anyone who finds it in a game can see what it is.
#[path = "../resource.rs"]
mod resource;

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../resource.rs");
    let version = resource::version("Draws the Cal - PerfDiag overlay in a game", "perfdiag_hook.dll", 2);
    let file = Path::new(&env::var("OUT_DIR").unwrap()).join("resources.o");
    fs::write(&file, resource::object(&[(16, vec![(1, version)])])).unwrap();
    println!("cargo:rustc-link-arg-cdylib={}", file.display());
}
