// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The Stream Deck plugin for PerfDiag. The Stream Deck software starts it, and it shows what the
//! running app shows. It does nothing on its own: without a visible key it only waits.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod deck;
mod json;
mod keys;
mod perfdiag;
#[allow(dead_code)] // The app uses the rest.
#[path = "../../src/shared.rs"]
mod shared;
mod ws;

use deck::{Deck, Press};
use perfdiag::PerfDiag;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use ws::{Event, Socket};

/// The app has new figures twice a second.
const OFTEN: Duration = Duration::from_millis(500);
/// How often to look whether the app was started.
const SELDOM: Duration = Duration::from_secs(2);

/// What the Stream Deck software puts on the command line.
#[derive(PartialEq, Debug)]
struct Start {
    port: u16,
    event: String,
    uuid: String,
    /// The class of the app's window. Only tests give another one.
    window: String,
}

impl Start {
    fn from(args: &[String]) -> Option<Self> {
        let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        Some(Self {
            port: after("-port")?.parse().ok()?,
            event: after("-registerEvent")?,
            uuid: after("-pluginUUID")?,
            window: after("-window").unwrap_or(shared::WINDOW.into()),
        })
    }
}

/// Runs until the Stream Deck software closes the connection.
fn run(start: &Start) -> std::io::Result<()> {
    let app = PerfDiag::new(&start.window);
    let mut deck = Deck::default();
    let mut socket = Socket::open(start.port)?;
    socket.send(&format!(r#"{{"event":{},"uuid":{}}}"#, json::quote(&start.event), json::quote(&start.uuid)))?;
    let mut due = Instant::now();
    loop {
        // Nothing has to be looked at while no key is visible.
        match socket.next((!deck.is_empty()).then_some(due))? {
            Event::Text(text) => match deck.hear(&text, || app.look()) {
                Some((_, Press::Send(command))) if app.send(command) => {}
                Some((key, Press::Send(_) | Press::Alert)) => socket.send(&deck::alert(&key))?,
                Some((_, Press::Nothing)) | None => {}
            },
            Event::Nothing => {}
            Event::Closed => return Ok(()),
        }
        let now = Instant::now();
        let tick = now >= due;
        if tick && !deck.is_empty() || deck.has_new() {
            let state = app.look();
            for message in deck.draw(state.as_ref(), !tick) {
                socket.send(&message)?;
            }
            if tick {
                due = now + if state.is_some() { OFTEN } else { SELDOM };
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    match Start::from(&args).map(|s| run(&s)) {
        Some(Ok(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_read() {
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let start = Start::from(&args("x.exe -port 28196 -pluginUUID ABC -registerEvent registerPlugin -info {}")).unwrap();
        assert_eq!((start.port, start.uuid.as_str(), start.event.as_str()), (28196, "ABC", "registerPlugin"));
        assert_eq!(start.window, shared::WINDOW);
        for bad in ["x.exe", "-port", "-port 99999 -pluginUUID A -registerEvent B", "-port 1 -pluginUUID A"] {
            assert_eq!(Start::from(&args(bad)), None);
        }
    }
}
