// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Installs, updates and removes PerfDiag. One window, drawn with the app's own renderer.
#![cfg_attr(not(test), windows_subsystem = "windows")]

#[allow(dead_code)] // The app uses the rest.
#[path = "../../src/font.rs"]
mod font;
#[allow(dead_code)]
#[path = "../../src/fonts.rs"]
mod fonts;
mod flow;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../src/board.rs"]
mod board;
#[allow(dead_code)]
#[path = "../../src/model.rs"]
mod model;
#[allow(dead_code)]
#[path = "../../src/paint.rs"]
mod paint;

mod link;
mod page;
#[allow(dead_code)]
#[path = "../../src/shared.rs"]
mod shared;
mod window;
mod work;

/// `--remove` is what Windows' list of installed apps starts.
fn main() {
    window::run(std::env::args().any(|a| a == "--remove"));
}
