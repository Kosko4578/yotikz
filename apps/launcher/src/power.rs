//! How fast this PC's graphics card is, from its name, against an RTX 4060 (100). The memory of a
//! card says nothing of its speed: an RTX 3060 has 12 GB and an RTX 3070, half as fast again, 8. Until v4.2 the settings a PC started with followed the memory
//! alone: the first of these two was given the heaviest ones, the second the lightest.
//!
//! The numbers are the cards' general speed in games at 2560x1440, rounded, not measured here; AMD's
//! are taken down to what they do in this game ([`AMD_HERE`]). A name the table does not have is
//! placed by its number ([`by_number`]), so that a card newer than this file is not taken for a small
//! one.

/// The cards that run the game's world (mesh shaders: NVIDIA's GTX 16 and RTX, AMD's RX 6000 and
/// after), as [`words`] writes their names.
const CARDS: [(&str, u32); 78] = [
    ("GTX 1650", 36),
    ("GTX 1650 SUPER", 46),
    ("GTX 1650 TI", 40),
    ("GTX 1660", 50),
    ("GTX 1660 SUPER", 56),
    ("GTX 1660 TI", 57),
    ("RTX 2050", 38),
    ("RTX 2060", 68),
    ("RTX 2060 SUPER", 78),
    ("RTX 2070", 80),
    ("RTX 2070 SUPER", 91),
    ("RTX 2080", 96),
    ("RTX 2080 SUPER", 101),
    ("RTX 2080 TI", 117),
    ("RTX 3050", 58),
    ("RTX 3050 TI", 58),
    ("RTX 3060", 84),
    ("RTX 3060 TI", 110),
    ("RTX 3070", 127),
    ("RTX 3070 TI", 135),
    ("RTX 3080", 165),
    ("RTX 3080 TI", 183),
    ("RTX 3090", 187),
    ("RTX 3090 TI", 205),
    ("RTX 4050", 80),
    ("RTX 4060", 100),
    ("RTX 4060 TI", 124),
    ("RTX 4070", 163),
    ("RTX 4070 SUPER", 189),
    ("RTX 4070 TI", 200),
    ("RTX 4070 TI SUPER", 219),
    ("RTX 4080", 252),
    ("RTX 4080 SUPER", 256),
    ("RTX 4090", 320),
    ("RTX 5050", 85),
    ("RTX 5060", 120),
    ("RTX 5060 TI", 138),
    ("RTX 5070", 198),
    ("RTX 5070 TI", 248),
    ("RTX 5080", 285),
    ("RTX 5090", 420),
    ("RX 6300", 20),
    ("RX 6400", 30),
    ("RX 6500 XT", 40),
    ("RX 6550 XT", 42),
    ("RX 6600", 82),
    ("RX 6600 XT", 97),
    ("RX 6650 XT", 100),
    ("RX 6700", 110),
    ("RX 6700 XT", 123),
    ("RX 6750 GRE", 118),
    ("RX 6750 XT", 130),
    ("RX 6800", 152),
    ("RX 6800 XT", 178),
    ("RX 6900 XT", 192),
    ("RX 6950 XT", 205),
    ("RX 7400", 60),
    ("RX 7600", 102),
    ("RX 7600 XT", 108),
    ("RX 7650 GRE", 106),
    ("RX 7700", 140),
    ("RX 7700 XT", 152),
    ("RX 7800 XT", 176),
    ("RX 7900 GRE", 190),
    ("RX 7900 XT", 225),
    ("RX 7900 XTX", 262),
    ("RX 9060", 118),
    ("RX 9060 XT", 142),
    ("RX 9070", 220),
    ("RX 9070 GRE", 195),
    ("RX 9070 XT", 248),
    ("RTX 2000 ADA", 85),
    ("RTX 4000 ADA", 125),
    ("RTX 5000 ADA", 235),
    ("RTX 6000 ADA", 320),
    ("RTX A2000", 65),
    ("RTX A4000", 120),
    ("RTX A5000", 170),
];

/// What a notebook's card does of the desktop one of its name, in hundredths: less power, and from
/// the RTX 40 on often a smaller chip.
const NOTEBOOK: [(&str, u32); 14] = [
    ("RTX 2060", 88),
    ("RTX 2070", 86),
    ("RTX 2080", 85),
    ("RTX 3060", 86),
    ("RTX 3070", 73),
    ("RTX 3080", 66),
    ("RTX 4060", 92),
    ("RTX 4070", 65),
    ("RTX 4080", 65),
    ("RTX 4090", 58),
    ("RTX 5070", 63),
    ("RTX 5070 TI", 67),
    ("RTX 5080", 70),
    ("RTX 5090", 52),
];

/// What an AMD card does here of its general speed, in hundredths: an RX 9060 XT (142) took 22 ms a
/// frame in town as a Series X, 1120x624 drawn of 2560x1440 (its v4.3 log, 2026-12-26), what a card
/// of 125 to 150 would. (80 before, from a log with FSR's frames generated.)
const AMD_HERE: u32 = 95;

/// The words of a card's name that tell its model, and whether it is a notebook's:
/// "NVIDIA GeForce RTX 4070 Laptop GPU" is "RTX 4070", a notebook's.
fn words(card: &str) -> (String, bool) {
    const LEFT_OUT: [&str; 18] = [
        "NVIDIA", "GEFORCE", "AMD", "RADEON", "TM", "R", "GRAPHICS", "GPU", "LAPTOP", "MOBILE", "WITH", "MAX", "Q", "DESIGN", "SERIES",
        "GENERATION", "PRO", "INTEL",
    ];
    let upper = card.to_ascii_uppercase();
    let all: Vec<&str> = upper.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut notebook = all.iter().any(|w| matches!(*w, "LAPTOP" | "MOBILE" | "MAX"));
    let mut kept: Vec<String> = Vec::new();
    for w in all.into_iter().filter(|w| !LEFT_OUT.contains(w)) {
        // A size of memory ("GTX 1060 6GB") is no part of the model.
        if w.strip_suffix("GB").is_some_and(|n| n.is_empty() || n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        // AMD's notebook cards: "RX 6700M", "RX 7600S".
        match w.strip_suffix(['M', 'S']).filter(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit())) {
            Some(number) => {
                notebook = true;
                kept.push(number.to_owned());
            }
            None => kept.push(w.to_owned()),
        }
    }
    (kept.join(" "), notebook)
}

/// The place of a card the table does not have, by the number in its name: NVIDIA's and AMD's say a
/// generation and a class (RTX 6070: 6 and 70). A fifth more for each generation past the table's.
fn by_number(model: &str) -> Option<u32> {
    let mut parts = model.split(' ');
    let family = parts.next()?;
    let number: u32 = parts.next()?.parse().ok().filter(|n| (1000..10_000).contains(n))?;
    let (class, base, generation, last) = match family {
        // The class of 40's, as in the table.
        "RTX" => (number % 100, [(50, 80), (60, 100), (70, 163), (80, 252), (90, 320)], number / 1000, 4),
        "RX" => (number % 100, [(50, 100), (60, 130), (70, 225), (80, 280), (90, 330)], number / 1000, 9),
        _ => return None,
    };
    let at = base.iter().filter(|(c, _)| *c <= class).next_back()?.1;
    let more = if model.ends_with(" TI") || model.ends_with(" XT") || model.ends_with(" SUPER") { 110 } else { 100 };
    let newer = generation.checked_sub(last)?;
    Some((0..newer.min(4)).fold(at * more / 100, |p, _| p * 6 / 5))
}

/// This card's speed for the game against an RTX 4060's, 100. A card of no known name is placed by
/// its memory, on the low side.
pub fn of(card: &str, vram_mb: u64, amd: bool) -> u32 {
    let (model, notebook) = words(card);
    let known = |table: &[(&str, u32)]| table.iter().find(|(name, _)| *name == model).map(|t| t.1);
    let desktop = known(&CARDS).or_else(|| by_number(&model)).unwrap_or(match vram_mb >> 10 {
        0..7 => 55,
        7..11 => 80,
        11..15 => 100,
        _ => 130,
    });
    let here = if notebook { desktop * known(&NOTEBOOK).unwrap_or(80) / 100 } else { desktop };
    if amd { here * AMD_HERE / 100 } else { here }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_tells_the_model() {
        for (card, model, notebook) in [
            ("NVIDIA GeForce RTX 4060", "RTX 4060", false),
            ("NVIDIA GeForce RTX 4060 Ti", "RTX 4060 TI", false),
            ("NVIDIA GeForce RTX 4070 Laptop GPU", "RTX 4070", true),
            ("NVIDIA GeForce RTX 2070 with Max-Q Design", "RTX 2070", true),
            ("NVIDIA GeForce RTX 3050 6GB Laptop GPU", "RTX 3050", true),
            ("AMD Radeon RX 9060 XT", "RX 9060 XT", false),
            ("AMD Radeon(TM) RX 6700M", "RX 6700", true),
            ("AMD Radeon RX 7600M XT", "RX 7600 XT", true),
        ] {
            assert_eq!(words(card), (model.to_owned(), notebook), "{card}");
        }
    }

    /// The memory does not rank the cards.
    #[test]
    fn a_card_is_ranked_by_its_speed() {
        let speed = |card: &str, gb: u64| of(card, gb * 1000, card.starts_with("AMD"));
        assert_eq!(speed("NVIDIA GeForce RTX 4060", 8), 100);
        assert!(speed("NVIDIA GeForce RTX 3060", 12) < speed("NVIDIA GeForce RTX 3070", 8));
        assert!(speed("NVIDIA GeForce RTX 4070 Laptop GPU", 8) < speed("NVIDIA GeForce RTX 4070", 12));
        assert!(speed("AMD Radeon RX 9060 XT", 16) < speed("NVIDIA GeForce RTX 5060 Ti", 16));
        // Newer than the table, and no name at all.
        assert!(speed("NVIDIA GeForce RTX 6070", 12) > speed("NVIDIA GeForce RTX 4070", 12));
        assert!(speed("AMD Radeon RX 9080 XT", 24) > speed("AMD Radeon RX 9070 XT", 16));
        assert_eq!(speed("", 0), 55, "a card not read is taken as a small one");
        assert_eq!(speed("Some Card", 8), 80);
    }

    #[test]
    fn a_name_is_in_the_table_once() {
        for table in [&CARDS[..], &NOTEBOOK[..]] {
            let mut names: Vec<&str> = table.iter().map(|c| c.0).collect();
            names.sort_unstable();
            let all = names.len();
            names.dedup();
            assert_eq!(names.len(), all);
        }
        assert!(NOTEBOOK.iter().all(|n| CARDS.iter().any(|c| c.0 == n.0)));
    }
}
