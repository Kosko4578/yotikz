// The entries of `by_hash::WINDOWS`: data only, read by the code there (which says what an
// entry means); not part of the translator's identity (`crate::sources`): each program's
// cache key takes what applies to it (`crate::emit::rules_for`).
//
// Card time with the windows against without, the two alternating frame by frame over 3,307
// frames in town (2026-12-24, RTX 4060): every program that reads constants through a table
// was measured, 437 kinds of work in all; listed are those whose kinds gained together. A
// program with few constants, or drawn in many small draws, mostly loses: do not add one
// without measuring it so.
&[
    // The final picture's two programs, with the motion blur's picture over the sharp one and
    // without (0.55 ms a frame): their replacements read their constants so
    // (`shaders/replace/final_picture.hlsli`), and need them listed.
    0x6318f669e4f17d65,
    0x7c649c422f6208e4,
    // Compute, the most gained first (0.10 ms together).
    0x84cab312955c0693,
    0xf0c91b4d2578f5bf,
    0x731a39171b568298,
    0x117143a278e9a631,
    0x0c028454b58543f0,
    0x488b12f581b37bfc,
    0x5a51983c7d66607b,
    0xcb6adcc6da2613ff,
    0x53bf43a0abccda0e,
    // Draws: mesh and vertex programs with the pixel programs they gained with (0.19 ms).
    0xff2afa5e9a460ff0,
    0x3084ebdc38f9b9ec,
    0x4adfa13bea1c556a,
    0x3b408d7e675fddc5,
    0xc5d4ff74b695d1f2,
    0xfa746ce8f67dac96,
    0xcf43bdbfc75c9296,
    0xfd08d25a8c755b78,
    0x11f05e25425baf60,
    0xea1100d0f8564245,
    0xfef8be53b868d7db,
    0xea2eadde55090b27,
    0x3711fdad456538a1,
    0xc5310733d58458c8,
    0x5460ce5f3b925eee,
    0xdb875f50a166bd91,
    0x53a2a19cf91c6088,
    0x2fd87e3bf6ca992f,
    0xba8d52f4ea1a1bac,
    0xb37565055f2f7d3b,
    0x60422bd8ecd0ba6f,
    0x0ae87df57872cddb,
    0x1df91ec81a678fd0,
    0x2d0cace65bc05bb2,
    0x899bc578934bc5be,
    // Measured in a later run the same way (2026-12-25, on foot in town: 0.15 ms together, the
    // first three 0.08 of it): the gather of the lights by class, then single programs.
    0x915ed81ea580a276,
    0x8bbcbda6008eaa37,
    0xc7feccae4e01e454,
    0x1cd9bc634417a981,
    0xa9a0b814cd938ec0,
    0xa3d1a26ad0c8c2cd,
    0x48e74d16cbfa45e3,
]
