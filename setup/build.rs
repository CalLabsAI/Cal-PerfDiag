// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Gives the installer the app's fonts and icon, and puts the app itself into it.
#[allow(dead_code)]
#[path = "../build.rs"]
mod app;

use std::{env, fs, path::Path};

/// Copies a file that `build.ps1` built first. Without it the installer still builds, for tests,
/// and says that it has no app to install.
fn pack(out: &Path, name: &str, to: &str) -> bool {
    println!("cargo:rerun-if-env-changed={name}");
    let data = env::var(name).ok().filter(|p| !p.is_empty()).map(|path| {
        println!("cargo:rerun-if-changed={path}");
        fs::read(&path).unwrap_or_else(|e| panic!("{name} is {path}: {e}"))
    });
    let there = data.is_some();
    fs::write(out.join(to), data.unwrap_or_default()).unwrap();
    there
}

fn main() {
    for file in ["build.rs", "../build.rs", "../resource.rs", "../assets", "../src/paint.rs"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let real = pack(out, "CAL_SETUP_APP", "app.bin") && env::var_os("CARGO_FEATURE_TRIAL").is_none();
    pack(out, "CAL_SETUP_PLUGIN", "plugin.bin");
    // The app's script finds the fonts from its own folder.
    env::set_current_dir("..").unwrap();
    app::fonts(out);
    // Tests and trials have nothing to install for everyone, so Windows need not ask.
    let level = if real { "requireAdministrator" } else { "asInvoker" };
    app::resources(out, "Cal - PerfDiag setup", "Cal-PerfDiag-Setup.exe", level);
}
