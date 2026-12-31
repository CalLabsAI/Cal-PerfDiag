// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Cal - PerfDiag. Finds the game, records how it runs and explains its stutters.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod analyse;
mod app;
mod boost;
mod capture;
mod font;
mod fonts;
mod inject;
mod loading;
mod model;
mod name;
mod nvidia;
mod overlay;
mod paint;
#[cfg(test)]
mod board;
#[cfg(test)]
mod readme;
mod record;
mod remote;
mod sensors;
#[allow(dead_code)] // The plugin uses the rest.
mod shared;
mod store;
#[cfg(test)]
mod streamdeck;
mod trace;
mod update;
mod view;
mod win;

fn main() {
    win::run();
}
