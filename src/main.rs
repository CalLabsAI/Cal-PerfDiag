// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Cal - PerfDiag. Finds the game, records how it runs and explains its stutters.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod advice;
mod analyse;
mod app;
mod boost;
mod busy;
mod capture;
mod cards;
mod errors;
mod expect;
mod font;
mod fonts;
mod history;
mod inject;
#[allow(dead_code)] // The plugin uses the rest.
#[path = "../streamdeck/src/json.rs"]
mod json;
mod loading;
mod model;
mod name;
mod nvidia;
mod overlay;
mod pace;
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
mod steam;
mod store;
#[cfg(test)]
mod streamdeck;
mod trace;
mod update;
mod view;
mod web;
mod win;

fn main() {
    win::run();
}
