// The entries of `by_hash::TABLE_CBV`: data only, read by the code there (which says what
// an entry means); not part of the translator's identity (`crate::sources`): each
// program's cache key takes what applies to it (`crate::emit::rules_for`).
// Measured in town on an RTX 4060 (2026-12-18, YOTIKZ_CARD_TIMES, every program through the
// constant buffer against none): each of these took at least 0.05 ms a frame less; 3.65 ms
// in all. 3b8e20bfbc47af72 and 2561af9577c47289, which take the most time more when driving
// (1.8 and 0.3 ms a frame more than on foot, 2026-12-18): added untested in that scene.
// 2af15279e972b948 and 4b3d2c8f7a15e7a1: in the run with every program through it, 1.38 ->
// 0.71 and 0.31 -> 0.20 ms a frame against the list run, at more draws (2026-12-18).
&[
    0x2af15279e972b948,
    0x4b3d2c8f7a15e7a1,
    0xbe6ce5d849d51127,
    0x191ecaed66eea3b1,
    0x87df99711607dd60,
    0xd4f7cbbbf181e452,
    0x60aa3af524b8e3d4,
    0xa6e15c9b7799fbf5,
    0xd9fcb8a4425fc59b,
    0x19acd330dacc8f32,
    0x43e24028d4a1faef,
    0x43fc2af1f70920f1,
    0xfb93cb23cbe58dc0,
    0x11f05e25425baf60,
    0xa53a7977fe762268,
    0xfef8be53b868d7db,
    0x74d016634e50b80e,
    0xd42a2d8a9d2c954a,
    0xe5e9af2bbd2c006a,
    0x7bdefdfde461f6e3,
    0x2dc364df5d3278b8,
    0x8f9eb68d0c6dd5cf,
    0x2fe078146e7045ff,
    0x3b8e20bfbc47af72,
    0x2561af9577c47289,
]
