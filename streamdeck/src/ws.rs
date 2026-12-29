// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The client half of a WebSocket (RFC 6455), as far as the Stream Deck software needs it.
use std::hash::{BuildHasher, Hasher};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// More than any real message. Past this, something is wrong.
const LARGEST: usize = 16 << 20;
const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

fn bad(why: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}

pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let all = part.iter().chain([&0, &0]).take(3).fold(0, |all, &b| all << 8 | b as usize);
        for i in 0..4 {
            s.push(if i <= part.len() { LETTERS[all >> (18 - 6 * i) & 63] as char } else { '=' });
        }
    }
    s
}

/// Only for the opening handshake, which is defined with it. It protects nothing.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut all = data.to_vec();
    all.push(0x80);
    all.resize((all.len() + 8).next_multiple_of(64) - 8, 0);
    all.extend((data.len() as u64 * 8).to_be_bytes());
    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in all.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..80 {
            w[i] = if i < 16 {
                u32::from_be_bytes(std::array::from_fn(|b| block[i * 4 + b]))
            } else {
                (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1)
            };
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.into_iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => (b & c | b & d | c & d, 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w);
            (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
        }
        h.iter_mut().zip([a, b, c, d, e]).for_each(|(h, v)| *h = h.wrapping_add(v));
    }
    std::array::from_fn(|i| h[i / 4].to_be_bytes()[i % 4])
}

/// The answer that proves the server understood the key.
pub fn accept(key: &str) -> String {
    base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

/// Different numbers every time. The masking has to be hard to guess, but keeps no secrets.
fn random() -> u64 {
    std::hash::RandomState::new().build_hasher().finish()
}

/// One whole frame. What a client sends is always masked.
pub fn frame(op: u8, data: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = vec![0x80 | op];
    match data.len() {
        n @ 0..126 => f.push(0x80 | n as u8),
        n @ 126..0x10000 => {
            f.push(0x80 | 126);
            f.extend((n as u16).to_be_bytes());
        }
        n => {
            f.push(0x80 | 127);
            f.extend((n as u64).to_be_bytes());
        }
    }
    f.extend(mask);
    f.extend(data.iter().zip(mask.iter().cycle()).map(|(d, m)| d ^ m));
    f
}

#[derive(PartialEq, Debug)]
pub enum Message {
    Text(String),
    Ping(Vec<u8>),
    Close,
}

/// Puts messages together from bytes that arrive in pieces of any size.
#[derive(Default)]
pub struct Inbox {
    bytes: Vec<u8>,
    /// The start of a message that comes in several frames, and whether it is text.
    parts: Option<(bool, Vec<u8>)>,
}

impl Inbox {
    pub fn add(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// The next frame: whether it is the last of its message, its kind and its data.
    fn frame(&mut self) -> io::Result<Option<(bool, u8, Vec<u8>)>> {
        let b = &self.bytes;
        let (Some(&first), Some(&second)) = (b.first(), b.get(1)) else { return Ok(None) };
        if first & 0x70 != 0 || second & 0x80 != 0 {
            return Err(bad("a frame that a server may not send"));
        }
        let (last, op) = (first & 0x80 != 0, first & 15);
        let extra = match second {
            126 => 2,
            127 => 8,
            _ => 0,
        };
        if op >= 8 && (!last || extra > 0) {
            return Err(bad("a control frame that is too long"));
        }
        let Some(size) = b.get(2..2 + extra) else { return Ok(None) };
        let size = if extra == 0 { u64::from(second) } else { size.iter().fold(0, |n, &b| n << 8 | u64::from(b)) };
        if size > LARGEST as u64 {
            return Err(bad("a frame that is too large"));
        }
        let (start, end) = (2 + extra, 2 + extra + size as usize);
        let Some(data) = b.get(start..end) else { return Ok(None) };
        let data = data.to_vec();
        self.bytes.drain(..end);
        Ok(Some((last, op, data)))
    }

    /// The next whole message, or `None` until more bytes arrive.
    pub fn take(&mut self) -> io::Result<Option<Message>> {
        while let Some((last, op, data)) = self.frame()? {
            match op {
                CLOSE => return Ok(Some(Message::Close)),
                PING => return Ok(Some(Message::Ping(data))),
                PONG => continue,
                0 => match &mut self.parts {
                    Some((_, all)) if all.len() + data.len() <= LARGEST => all.extend(data),
                    _ => return Err(bad("a continuation that does not fit")),
                },
                1 | 2 if self.parts.is_none() => self.parts = Some((op == TEXT, data)),
                _ => return Err(bad("an unexpected frame")),
            }
            // Binary messages mean nothing here.
            if last && let Some((true, all)) = self.parts.take() {
                return Ok(Some(Message::Text(String::from_utf8_lossy(&all).into_owned())));
            }
        }
        Ok(None)
    }
}

#[derive(PartialEq, Debug)]
pub enum Event {
    Text(String),
    /// The time was up before anything arrived.
    Nothing,
    Closed,
}

pub struct Socket {
    stream: TcpStream,
    inbox: Inbox,
}

impl Socket {
    /// Connects to a program on this PC.
    pub fn open(port: u16) -> io::Result<Self> {
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let limit = Duration::from_secs(10);
        let mut stream = TcpStream::connect_timeout(&at, limit)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(limit))?;
        let key = base64(&[random().to_le_bytes(), random().to_le_bytes()].concat());
        let hello = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(hello.as_bytes())?;
        let mut answer = vec![];
        let end = loop {
            if let Some(i) = answer.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            let mut piece = [0; 1024];
            let n = stream.read(&mut piece)?;
            if n == 0 || answer.len() > 16 << 10 {
                return Err(bad("no answer to the handshake"));
            }
            answer.extend(&piece[..n]);
        };
        if !welcome(&String::from_utf8_lossy(&answer[..end]), &key) {
            return Err(bad("not a WebSocket"));
        }
        // The first messages may have come along with the answer.
        let mut inbox = Inbox::default();
        inbox.add(&answer[end..]);
        Ok(Self { stream, inbox })
    }

    fn send_frame(&mut self, op: u8, data: &[u8]) -> io::Result<()> {
        let mask = (random() as u32).to_le_bytes();
        self.stream.write_all(&frame(op, data, mask))
    }

    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.send_frame(TEXT, text.as_bytes())
    }

    /// Waits for the next message, until `until` if that is given. Pings are answered on the way.
    pub fn next(&mut self, until: Option<Instant>) -> io::Result<Event> {
        loop {
            match self.inbox.take()? {
                Some(Message::Text(text)) => return Ok(Event::Text(text)),
                Some(Message::Ping(data)) => {
                    self.send_frame(PONG, &data)?;
                    continue;
                }
                Some(Message::Close) => {
                    // The answer is a courtesy, and the other side may be gone already.
                    let _ = self.send_frame(CLOSE, &[]);
                    return Ok(Event::Closed);
                }
                None => {}
            }
            let left = until.map(|t| t.saturating_duration_since(Instant::now()));
            if left.is_some_and(|l| l < Duration::from_millis(1)) {
                return Ok(Event::Nothing);
            }
            self.stream.set_read_timeout(left)?;
            let mut piece = [0; 8192];
            match self.stream.read(&mut piece) {
                Ok(0) => return Ok(Event::Closed),
                Ok(n) => self.inbox.add(&piece[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(Event::Nothing),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// Whether the server's answer accepts the connection.
fn welcome(answer: &str, key: &str) -> bool {
    let mut lines = answer.split("\r\n");
    let agreed = lines.next().is_some_and(|l| l.starts_with("HTTP/1.1 101"));
    let accept = accept(key);
    agreed && lines.filter_map(|l| l.split_once(':')).any(|(n, v)| n.eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == accept)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame as a server sends it, without a mask.
    fn served(first: u8, data: &[u8]) -> Vec<u8> {
        let mut f = vec![first];
        match data.len() {
            n @ 0..126 => f.push(n as u8),
            n @ 126..0x10000 => f.extend([&[126][..], &(n as u16).to_be_bytes()].concat()),
            n => f.extend([&[127][..], &(n as u64).to_be_bytes()].concat()),
        }
        f.extend(data);
        f
    }

    fn all(bytes: &[u8], step: usize) -> io::Result<Vec<Message>> {
        let (mut inbox, mut seen) = (Inbox::default(), vec![]);
        for piece in bytes.chunks(step) {
            inbox.add(piece);
            while let Some(m) = inbox.take()? {
                seen.push(m);
            }
        }
        Ok(seen)
    }

    #[test]
    fn the_handshake_matches_the_examples_in_the_standards() {
        assert_eq!(accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!(sha1(b"abc")[..4], [0xa9, 0x99, 0x3e, 0x36]);
        let two_blocks = sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq");
        assert_eq!(two_blocks[..4], [0x84, 0x98, 0x3e, 0x44]);
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        let answer = "HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nSEC-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n";
        assert!(welcome(answer, "dGhlIHNhbXBsZSBub25jZQ=="));
        assert!(!welcome(answer, "another key") && !welcome("HTTP/1.1 400 Bad\r\n\r\n", "") && !welcome("", ""));
    }

    #[test]
    fn client_frames_are_masked() {
        assert_eq!(frame(TEXT, b"Hello", [0x37, 0xfa, 0x21, 0x3d]), [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]);
        assert_eq!(frame(TEXT, &[0; 126], [0; 4])[..4], [0x81, 0xfe, 0, 126]);
        assert_eq!(frame(TEXT, &[0; 65536], [0; 4])[..10], [0x81, 0xff, 0, 0, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn messages_arrive_whole_however_the_bytes_are_cut() {
        let large = "é".repeat(40_000);
        let bytes = [
            served(0x81, b"one"),
            served(0x01, b"t"),
            served(0x89, b"are you there"),
            served(0x00, b"w"),
            served(0x8a, b"a pong nobody asked for"),
            served(0x80, b"o"),
            served(0x82, b"binary"),
            served(0x81, "é".repeat(100).as_bytes()),
            served(0x81, large.as_bytes()),
            served(0x81, b""),
            served(0x88, &[3, 232]),
        ]
        .concat();
        for step in [1, 7, 4096, bytes.len()] {
            let text = |s: &str| Message::Text(s.into());
            let expected =
                vec![text("one"), Message::Ping(b"are you there".into()), text("two"), text(&"é".repeat(100)), text(&large), text(""), Message::Close];
            assert_eq!(all(&bytes, step).unwrap(), expected);
        }
    }

    #[test]
    fn frames_that_break_the_rules_end_the_connection() {
        let huge = [&[0x81, 127][..], &u64::MAX.to_be_bytes()].concat();
        let bad = [
            frame(TEXT, b"masked", [1; 4]), served(0xc1, b"reserved"), served(0x80, b"continues nothing"), served(0x09, b"ping in parts"),
            served(0x89, &[0; 126]), served(0x83, b"unknown kind"), [served(0x01, b"a"), served(0x81, b"b")].concat(), huge,
        ];
        for bytes in bad {
            assert!(all(&bytes, 3).is_err());
        }
    }
}
