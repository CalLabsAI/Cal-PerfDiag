// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Roughly how fast graphics cards are next to each other in games, and how to find their names in
//! a text that people wrote.

/// Speed in games without ray tracing, where an RTX 3060 Ti is 100. These are rounded estimates, as
/// every game differs. They are good enough to say "about twice as fast", and no more than that.
const CARDS: &[(&str, u16)] = &[
    ("RTX 5090", 330), ("RTX 5080", 232), ("RTX 5070 Ti", 203), ("RTX 5070", 162), ("RTX 5060 Ti", 120), ("RTX 5060", 103), ("RTX 5050", 72),
    ("RTX 4090", 265), ("RTX 4080 Super", 215), ("RTX 4080", 213), ("RTX 4070 Ti Super", 185), ("RTX 4070 Ti", 170), ("RTX 4070 Super", 158),
    ("RTX 4070", 138), ("RTX 4060 Ti", 108), ("RTX 4060", 90), ("RTX 4050", 68),
    ("RTX 3090 Ti", 187), ("RTX 3090", 170), ("RTX 3080 Ti", 167), ("RTX 3080", 150), ("RTX 3070 Ti", 124), ("RTX 3070", 116),
    ("RTX 3060 Ti", 100), ("RTX 3060", 77), ("RTX 3050", 53),
    ("RTX 2080 Ti", 113), ("RTX 2080 Super", 97), ("RTX 2080", 91), ("RTX 2070 Super", 86), ("RTX 2070", 76), ("RTX 2060 Super", 74), ("RTX 2060", 64),
    ("GTX 1660 Ti", 58), ("GTX 1660 Super", 57), ("GTX 1660", 51), ("GTX 1650 Super", 47), ("GTX 1650", 35), ("GTX 1630", 22),
    ("GTX 1080 Ti", 85), ("GTX 1080", 66), ("GTX 1070 Ti", 62), ("GTX 1070", 54), ("GTX 1060", 40), ("GTX 1050 Ti", 23), ("GTX 1050", 18), ("GT 1030", 9),
    ("GTX 980 Ti", 51), ("GTX 980", 41), ("GTX 970", 34), ("GTX 960", 22), ("GTX 950", 18),
    ("GTX 780 Ti", 33), ("GTX 780", 28), ("GTX 770", 21), ("GTX 760", 17), ("GTX 750 Ti", 14), ("GTX 750", 11), ("GT 730", 3),
    ("GTX 690", 30), ("GTX 680", 20), ("GTX 670", 18), ("GTX 660 Ti", 16), ("GTX 660", 14), ("GTX 650 Ti", 10), ("GTX 650", 6), ("GT 640", 4), ("GT 630", 2),
    ("GTX 580", 13), ("GTX 570", 12), ("GTX 560 Ti", 10), ("GTX 560", 8), ("GTX 550 Ti", 5), ("GTX 480", 11), ("GTX 470", 9), ("GTX 460", 7), ("GTS 450", 4),
    ("GTX 285", 5), ("GTX 280", 5), ("GTX 260", 4), ("GeForce 9800", 2), ("GeForce 8800", 2),
    ("RX 9070 XT", 200), ("RX 9070", 177), ("RX 9060 XT", 120), ("RX 9060", 108),
    ("RX 7900 XTX", 225), ("RX 7900 XT", 192), ("RX 7900 GRE", 160), ("RX 7800 XT", 148), ("RX 7700 XT", 125), ("RX 7600 XT", 96), ("RX 7600", 90),
    ("RX 6950 XT", 170), ("RX 6900 XT", 160), ("RX 6800 XT", 152), ("RX 6800", 130), ("RX 6750 XT", 108), ("RX 6700 XT", 102), ("RX 6700", 90),
    ("RX 6650 XT", 86), ("RX 6600 XT", 82), ("RX 6600", 68), ("RX 6500 XT", 34), ("RX 6400", 25),
    ("RX 5700 XT", 83), ("RX 5700", 73), ("RX 5600 XT", 66), ("RX 5500 XT", 42), ("RX Vega 64", 65), ("RX Vega 56", 57), ("Vega 8", 6),
    ("RX 590", 47), ("RX 580", 42), ("RX 570", 36), ("RX 560", 20), ("RX 550", 12), ("RX 480", 39), ("RX 470", 33), ("RX 460", 17),
    ("R9 390X", 40), ("R9 390", 37), ("R9 380X", 25), ("R9 380", 22), ("R9 290X", 37), ("R9 290", 34), ("R9 285", 21), ("R9 280X", 22), ("R9 280", 19),
    ("R9 270X", 16), ("R9 270", 14), ("R7 370", 14), ("R7 360", 10), ("R7 265", 13), ("R7 260X", 10), ("R7 260", 9), ("R7 250", 5),
    ("Radeon 890M", 22), ("Radeon 780M", 18), ("Radeon 760M", 14), ("Radeon 680M", 15), ("Radeon 660M", 9),
    ("HD 7970", 20), ("HD 7950", 17), ("HD 7870", 14), ("HD 7850", 11), ("HD 7790", 9), ("HD 7770", 7), ("HD 7750", 5),
    ("HD 6970", 9), ("HD 6950", 8), ("HD 6870", 7), ("HD 6850", 6), ("HD 5870", 7), ("HD 5850", 6), ("HD 5770", 4), ("HD 4870", 3), ("HD 4850", 2),
    ("Arc B580", 100), ("Arc B570", 86), ("Arc A770", 82), ("Arc A750", 76), ("Arc A580", 68), ("Arc A380", 24), ("Arc A310", 16),
    ("Intel 630", 5), ("Intel 620", 4), ("Intel 530", 4), ("Intel 4600", 3), ("Intel 4000", 2),
];

/// A card in a laptop has the name of a faster one.
const LAPTOP: f32 = 0.75;

/// Numbers mean nothing without the maker: there is a GTX 580 and an RX 580.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Nvidia,
    Radeon,
    RadeonHd,
    Vega,
    Intel,
}

/// A graphics card that was found in a text.
#[derive(Clone, PartialEq, Debug)]
pub struct Card {
    pub name: String,
    pub speed: f32,
}

/// A name as it was written: the maker, the number, what follows it, such as "ti super", and
/// whether it is for laptops.
struct Named {
    kind: Kind,
    number: String,
    more: String,
    laptop: bool,
}

/// Words and numbers, where "RTX4070Ti" has three.
fn parts(text: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    let mut last = ' ';
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            match all.last_mut() {
                Some(part) if last.is_ascii_alphanumeric() && last.is_ascii_digit() == c.is_ascii_digit() => part.push(c),
                _ => all.push(c.into()),
            }
        }
        last = c;
    }
    all
}

/// Everything in the text that looks like a card.
fn named(text: &str) -> Vec<Named> {
    let (parts, mut kind, mut out) = (parts(text), None, vec![]);
    let word = |at: usize| parts.get(at).map(String::as_str);
    let mut at = 0;
    while let Some(part) = word(at) {
        let before = at.checked_sub(1).and_then(word);
        at += 1;
        kind = match part {
            "nvidia" | "geforce" | "gtx" | "rtx" | "gt" | "gts" => Some(Kind::Nvidia),
            "amd" | "ati" | "radeon" | "rx" => Some(Kind::Radeon),
            // The 9 of "R9 290" is no number of a card.
            "r" if matches!(word(at), Some("9" | "7" | "5")) => {
                at += 1;
                Some(Kind::Radeon)
            }
            "hd" if kind != Some(Kind::Intel) => Some(Kind::RadeonHd),
            "vega" => Some(Kind::Vega),
            "intel" | "arc" => Some(Kind::Intel),
            _ => kind,
        };
        if !part.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let mut more = vec![];
        while let Some(next @ ("s" | "ti" | "super" | "xt" | "xtx" | "x" | "gre" | "m")) = word(at) {
            more.push(if next == "s" { "super" } else { next });
            at += 1;
        }
        let laptop = matches!(word(at), Some("laptop" | "mobile")) || more.contains(&"m");
        // Intel has an A580 and a B580.
        let letter = match (kind, before) {
            (Some(Kind::Intel), Some(l @ ("a" | "b"))) => l,
            _ => "",
        };
        // People also write "GeForce 1080 Ti", or only "1080 Ti".
        out.push(Named { kind: kind.unwrap_or(Kind::Nvidia), number: format!("{letter}{part}"), more: more.join(" "), laptop });
        // What follows "Vega 56" is its memory.
        kind = kind.map(|k| if k == Kind::Vega { Kind::Radeon } else { k });
    }
    out
}

/// The cards that a text names, in its order. Those that are not in the list are left out.
pub fn find(text: &str) -> Vec<Card> {
    let known = |n: &Named, more: &str| {
        let same = |c: &&(&str, u16)| named(c.0).first().is_some_and(|k| (k.kind, &k.number, k.more.as_str()) == (n.kind, &n.number, more));
        CARDS.iter().find(same)
    };
    let card = |n: Named| {
        // "780M" is a card of its own, and "980M" is a slower 980.
        let exact = known(&n, &n.more);
        let slower = n.laptop && !(exact.is_some() && n.more == "m");
        let (name, speed) = *exact.or_else(|| known(&n, ""))?;
        Some(Card { name: name.into(), speed: f32::from(speed) * if slower { LAPTOP } else { 1.0 } })
    };
    named(text).into_iter().filter_map(card).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        find(text).into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn every_card_in_the_list_finds_itself() {
        for (name, speed) in CARDS {
            assert_eq!(find(name), [Card { name: name.to_string(), speed: f32::from(*speed) }]);
        }
    }

    #[test]
    fn cards_are_found_in_what_people_write() {
        for (text, cards) in [
            ("NVIDIA GeForce 1080 Ti or AMD Radeon RX 5700 XT or INTEL Arc A770", &["GTX 1080 Ti", "RX 5700 XT", "Arc A770"][..]),
            ("NVIDIA GeForce GTX 960 2GB / AMD Radeon R7 370 2GB", &["GTX 960", "R7 370"]),
            ("GeForce RTX 2060 SUPER or Radeon RX 5700 XT or Arc A770", &["RTX 2060 Super", "RX 5700 XT", "Arc A770"]),
            ("NVIDIA 9800 GT 1GB / AMD HD 4870 1GB (DX 10, 10.1, 11)", &["GeForce 9800", "HD 4870"]),
            ("NVIDIA GTX 660 2GB / AMD HD 7870 2GB", &["GTX 660", "HD 7870"]),
            ("RTX4070Ti, RTX 2070S; RX6700XT", &["RTX 4070 Ti", "RTX 2070 Super", "RX 6700 XT"]),
            ("GTX 580 or RX 580", &["GTX 580", "RX 580"]),
            ("GTX 1070 / AMD RX Vega 56 8 GB", &["GTX 1070", "RX Vega 56"]),
            ("Intel HD 4600", &["Intel 4600"]),
            ("Video card must be 1 GB or more and DirectX 11-compatible with Shader Model 5.0", &[]),
            ("AMD Radeon(TM) Graphics", &[]),
            ("", &[]),
        ] {
            assert_eq!(names(text), cards, "{text}");
        }
    }

    #[test]
    fn laptop_cards_are_slower() {
        let speed = |text: &str| find(text)[0].speed;
        assert!(speed("NVIDIA GeForce RTX 4060 Laptop GPU") < speed("NVIDIA GeForce RTX 4060"));
        assert!(speed("GeForce GTX 980M") < speed("GeForce GTX 980"));
        assert_eq!(speed("AMD Radeon 780M Graphics"), 18.0);
    }
}
