// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Just enough JSON to talk to the Stream Deck software.

#[derive(Clone, PartialEq, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// How deep lists and objects may go. Bad data must not use up the stack.
const DEPTH: usize = 64;

impl Json {
    /// `None` if the text is not exactly one JSON value.
    pub fn parse(text: &str) -> Option<Self> {
        let mut p = Parser { text, at: 0 };
        let value = p.value(0)?;
        p.space();
        (p.at == text.len()).then_some(value)
    }

    /// The part with this name. Missing parts are `Null`, so lookups can follow each other.
    pub fn get(&self, name: &str) -> &Json {
        match self {
            Json::Object(parts) => parts.iter().rev().find(|p| p.0 == name).map_or(&Json::Null, |p| &p.1),
            _ => &Json::Null,
        }
    }

    pub fn text(&self) -> Option<&str> {
        if let Json::Text(s) = self { Some(s) } else { None }
    }

    /// A whole number. Text with a number in it counts too, because web pages often send that.
    pub fn whole(&self) -> Option<usize> {
        match self {
            Json::Number(n) => (n.fract() == 0.0 && (0.0..1e9).contains(n)).then_some(*n as usize),
            Json::Text(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn is_true(&self) -> bool {
        *self == Json::Bool(true)
    }
}

/// The text in quotation marks, ready to be put into JSON.
pub fn quote(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('"');
    for c in text.chars() {
        match c {
            '"' => s += "\\\"",
            '\\' => s += "\\\\",
            c if c < ' ' => s += &format!("\\u{:04x}", c as u32),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

struct Parser<'a> {
    text: &'a str,
    /// Always between two characters.
    at: usize,
}

impl Parser<'_> {
    fn next(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.next(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    /// Steps over this text if it comes next.
    fn eat(&mut self, what: &str) -> Option<()> {
        self.text[self.at..].starts_with(what).then(|| self.at += what.len())
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > DEPTH {
            return None;
        }
        self.space();
        match self.next()? {
            b'n' => self.eat("null").map(|_| Json::Null),
            b't' => self.eat("true").map(|_| Json::Bool(true)),
            b'f' => self.eat("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Text),
            b'[' => {
                let mut all = vec![];
                self.items("[", "]", |p| p.value(depth + 1).map(|v| all.push(v)))?;
                Some(Json::List(all))
            }
            b'{' => {
                let mut all = vec![];
                self.items("{", "}", |p| {
                    p.space();
                    let name = p.string()?;
                    p.space();
                    p.eat(":")?;
                    p.value(depth + 1).map(|v| all.push((name, v)))
                })?;
                Some(Json::Object(all))
            }
            _ => self.number(),
        }
    }

    /// Reads what is between two brackets, with commas in between.
    fn items(&mut self, open: &str, close: &str, mut one: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.eat(open)?;
        self.space();
        if self.eat(close).is_some() {
            return Some(());
        }
        loop {
            one(self)?;
            self.space();
            if self.eat(close).is_some() {
                return Some(());
            }
            self.eat(",")?;
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while matches!(self.next(), Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) {
            self.at += 1;
        }
        let n: f64 = self.text[start..self.at].parse().ok()?;
        n.is_finite().then_some(Json::Number(n))
    }

    fn string(&mut self) -> Option<String> {
        self.eat("\"")?;
        let mut s = String::new();
        loop {
            let c = self.text[self.at..].chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(s),
                '\\' => s.push(self.escape()?),
                c if c < ' ' => return None,
                c => s.push(c),
            }
        }
    }

    fn escape(&mut self) -> Option<char> {
        let c = self.next()?;
        self.eat(c.is_ascii().then_some(c as char)?.encode_utf8(&mut [0; 4]))?;
        Some(match c {
            b'"' | b'\\' | b'/' => c as char,
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex()?;
                let mut code = first;
                // Characters outside the first 65,536 come as two halves.
                if (0xd800..0xdc00).contains(&first) {
                    let after = self.at;
                    let second = self.eat("\\u").and_then(|_| self.hex());
                    match second.filter(|s| (0xdc00..0xe000).contains(s)) {
                        Some(second) => code = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00),
                        None => self.at = after,
                    }
                }
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            _ => return None,
        })
    }

    fn hex(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        self.at += 4;
        digits.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u32::from_str_radix(digits, 16).ok())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_read() {
        let m = Json::parse(
            r#" {"event":"keyDown","payload":{"settings":{"reading":"5"},"isInMultiAction":false,"list":[1,-2.5e1,null,{}]}} "#,
        )
        .unwrap();
        assert_eq!(m.get("event").text(), Some("keyDown"));
        assert_eq!(m.get("payload").get("settings").get("reading").whole(), Some(5));
        assert!(!m.get("payload").get("isInMultiAction").is_true());
        assert_eq!(m.get("payload").get("list"), &Json::List(vec![Json::Number(1.0), Json::Number(-25.0), Json::Null, Json::Object(vec![])]));
        assert_eq!(m.get("missing").get("deeper"), &Json::Null);
    }

    #[test]
    fn escapes_go_both_ways() {
        let odd = "a\"b\\c/\n\t\u{1}é😀";
        assert_eq!(Json::parse(&quote(odd)), Some(Json::Text(odd.into())));
        let text = |s: &str| Json::parse(s).and_then(|j| j.text().map(String::from));
        assert_eq!(text(r#""\u00e9\ud83d\ude00\/""#).as_deref(), Some("é😀/"));
        assert_eq!(text(r#""\ud83dx\udc00\ud83d\u0041""#).as_deref(), Some("\u{fffd}x\u{fffd}\u{fffd}A"), "halves on their own");
    }

    #[test]
    fn bad_text_is_turned_down_without_a_panic() {
        let bad = [
            "", " ", "{", "[", "[1,", "[1,]", "{\"a\"}", "{\"a\":}", "{a:1}", "\"", "\"\\", "\"\\u12", "\"\\u12é4\"", "\"\\é\"", "nul", "1 2",
            "--1", "1e999", "+", "\"\n\"", "{}}", "é",
        ];
        for text in bad {
            assert_eq!(Json::parse(text), None, "{text}");
        }
        assert_eq!(Json::parse(&"[".repeat(100_000)), None);
        // Cut at every place, a good message is never read as a whole one.
        let good = r#"{"a":[1,"é\u00e9",{"b":true}]}"#;
        assert!(Json::parse(good).is_some());
        good.char_indices().for_each(|(i, _)| assert_eq!(Json::parse(&good[..i]), None));
    }

    #[test]
    fn only_whole_numbers_count() {
        let whole = |s| Json::parse(s).unwrap().whole();
        assert_eq!(["7", "\"7\"", "7.5", "-1", "1e300", "null", "\"x\""].map(whole), [Some(7), Some(7), None, None, None, None, None]);
    }
}
