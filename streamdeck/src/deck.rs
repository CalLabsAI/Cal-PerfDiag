// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Which keys are visible, what they show, and what a press does. Nothing here talks to Windows
//! or the network.
use crate::json::{Json, quote};
use crate::keys;
use crate::shared::{Command, State};
use std::collections::BTreeMap;

/// The plugin's name in the Stream Deck software, and the start of every action's name.
pub const PLUGIN: &str = "com.callabsai.perfdiag";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Reading,
    Overlay,
    Preset,
    Record,
    Open,
}

impl Action {
    pub const ALL: [Action; 5] = [Action::Reading, Action::Overlay, Action::Preset, Action::Record, Action::Open];

    /// The end of its name in the manifest.
    pub fn name(self) -> &'static str {
        ["reading", "overlay", "preset", "record", "open"][self as usize]
    }

    fn from(uuid: &str) -> Option<Self> {
        let name = uuid.strip_prefix(PLUGIN)?.strip_prefix('.')?;
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

#[derive(PartialEq, Debug)]
pub enum Press {
    Nothing,
    Send(Command),
    /// The press can do nothing now, and the key should say so.
    Alert,
}

/// What a press does. The app checks everything again, but only here can the key show an alert.
fn press(action: Action, state: Option<&State>) -> Press {
    let Some(s) = state else { return Press::Alert };
    let (able, command) = match action {
        Action::Reading => return Press::Nothing,
        // An overlay that is on but not on screen is left alone, as the app's shortcut does.
        Action::Overlay => (!s.overlay || s.on_screen, Command::Overlay),
        Action::Preset => (!s.editing, Command::NextPreset),
        Action::Record => (!s.game.is_empty(), Command::Record),
        Action::Open => (true, Command::Open),
    };
    if able { Press::Send(command) } else { Press::Alert }
}

struct Key {
    action: Action,
    reading: usize,
    /// The picture that was sent last. `None` right after the key appeared or was set.
    shown: Option<String>,
}

/// The visible keys, by the name the Stream Deck software gives them.
#[derive(Default)]
pub struct Deck {
    keys: BTreeMap<String, Key>,
}

impl Deck {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Takes in a message. Gives the key that was pressed, with what it does.
    pub fn hear(&mut self, text: &str, look: impl FnOnce() -> Option<State>) -> Option<(String, Press)> {
        let message = Json::parse(text)?;
        let context = message.get("context").text()?;
        let action = Action::from(message.get("action").text()?);
        let payload = message.get("payload");
        match message.get("event").text()? {
            // Steps in a multi-action are never seen, so there is nothing to draw.
            "willAppear" | "didReceiveSettings" if !payload.get("isInMultiAction").is_true() => {
                let reading = payload.get("settings").get("reading").whole().unwrap_or(0);
                self.keys.insert(context.into(), Key { action: action?, reading, shown: None });
            }
            "willDisappear" => _ = self.keys.remove(context),
            "keyDown" => return Some((context.into(), press(action?, look().as_ref()))),
            _ => {}
        }
        None
    }

    /// The messages that bring the keys up to date. `new` only looks at keys without a picture.
    pub fn draw(&mut self, state: Option<&State>, new: bool) -> Vec<String> {
        let mut all = vec![];
        for (context, key) in &mut self.keys {
            if new && key.shown.is_some() {
                continue;
            }
            let picture = keys::draw(key.action, key.reading, state);
            if key.shown.as_ref() != Some(&picture) {
                all.push(format!(
                    r#"{{"event":"setImage","context":{},"payload":{{"image":"{}"}}}}"#,
                    quote(context),
                    keys::image(&picture)
                ));
                key.shown = Some(picture);
            }
        }
        all
    }

    /// Whether a key was just added or set, and has no picture yet.
    pub fn has_new(&self) -> bool {
        self.keys.values().any(|k| k.shown.is_none())
    }
}

pub fn alert(context: &str) -> String {
    format!(r#"{{"event":"showAlert","context":{}}}"#, quote(context))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::state;

    fn event(event: &str, action: &str, context: &str, payload: &str) -> String {
        format!(r#"{{"event":"{event}","action":"{PLUGIN}.{action}","context":"{context}","device":"d","payload":{payload}}}"#)
    }

    fn hear(deck: &mut Deck, text: &str) -> Option<(String, Press)> {
        deck.hear(text, || Some(state()))
    }

    #[test]
    fn only_changed_keys_are_sent_again() {
        let mut deck = Deck::default();
        hear(&mut deck, &event("willAppear", "reading", "a", r#"{"settings":{"reading":4}}"#));
        hear(&mut deck, &event("willAppear", "preset", "b", r#"{"settings":{}}"#));
        assert!(deck.has_new());
        let mut s = state();
        assert_eq!(deck.draw(Some(&s), true).len(), 2);
        assert!(!deck.has_new() && deck.draw(Some(&s), false).is_empty());
        s.readings[4].1 = "95%".into();
        s.readings[5].1 = "99°".into();
        let sent = deck.draw(Some(&s), false);
        assert_eq!(sent.len(), 1);
        let sent = Json::parse(&sent[0]).unwrap();
        assert_eq!((sent.get("event").text(), sent.get("context").text()), (Some("setImage"), Some("a")));
        assert!(sent.get("payload").get("image").text().unwrap().starts_with("data:image/svg+xml;base64,PHN2Zy"));
        assert_eq!(deck.draw(None, false).len(), 2, "the app was closed");
    }

    #[test]
    fn keys_follow_their_settings_and_disappear() {
        let mut deck = Deck::default();
        hear(&mut deck, &event("willAppear", "reading", "a", "{}"));
        assert_eq!(deck.keys["a"].reading, 0, "FPS until something is chosen");
        deck.draw(None, false);
        hear(&mut deck, &event("didReceiveSettings", "reading", "a", r#"{"settings":{"reading":"7"}}"#));
        assert_eq!((deck.keys["a"].reading, deck.has_new()), (7, true));
        hear(&mut deck, &event("willDisappear", "reading", "a", "{}"));
        assert!(deck.is_empty());
        hear(&mut deck, &event("willAppear", "record", "m", r#"{"isInMultiAction":true}"#));
        assert!(deck.is_empty(), "a step in a multi-action has no picture");
    }

    #[test]
    fn a_press_does_what_the_app_would_do() {
        let on = state();
        let with = |f: fn(&mut State)| {
            let mut s = state();
            f(&mut s);
            s
        };
        assert_eq!(Action::ALL.map(|a| press(a, Some(&on))), [
            Press::Nothing, Press::Send(Command::Overlay), Press::Send(Command::NextPreset), Press::Send(Command::Record), Press::Send(Command::Open),
        ]);
        assert!(Action::ALL.iter().all(|&a| press(a, None) == Press::Alert), "not running");
        assert_eq!(press(Action::Record, Some(&with(|s| s.game.clear()))), Press::Alert);
        assert_eq!(press(Action::Preset, Some(&with(|s| s.editing = true))), Press::Alert);
        assert_eq!(press(Action::Overlay, Some(&with(|s| s.on_screen = false))), Press::Alert, "on, but not on screen");
        let off = with(|s| (s.on_screen, s.overlay) = (false, false));
        assert_eq!(press(Action::Overlay, Some(&off)), Press::Send(Command::Overlay));
        let mut deck = Deck::default();
        let pressed = hear(&mut deck, &event("keyDown", "record", "k\\\\\\\"", "{}"));
        assert_eq!(pressed, Some(("k\\\"".into(), Press::Send(Command::Record))));
        assert_eq!(Json::parse(&alert(&pressed.unwrap().0)).unwrap().get("context").text(), Some("k\\\""));
    }

    #[test]
    fn strange_messages_change_nothing() {
        let mut deck = Deck::default();
        let other = event("willAppear", "reading", "a", "{}").replace(PLUGIN, "com.example.other");
        for text in ["", "{}", "[]", "not json", r#"{"event":"systemDidWakeUp"}"#, &other, &event("keyDown", "unknown", "a", "{}")] {
            assert_eq!(hear(&mut deck, text), None);
            assert!(deck.is_empty());
        }
    }
}
