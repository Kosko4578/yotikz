<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over. **From v2.6 this update does not prepare the shaders
again** (NVIDIA and AMD alike).

## More fps in town: the game's data goes straight to the graphics card

The game keeps the data its shaders read (views, constants, buffer descriptions) in one large
heap of its memory, and tells Yotikz which parts of it it has finished writing: thousands of small
pieces a frame. Until now each piece was copied to the graphics card through a copy queue, and
the card often waited for those copies before it could start a frame's work.

Yotikz now places that heap in graphics memory the processor can write directly (Resizable BAR)
and writes each finished piece there in place: nothing to copy, nothing for the card to wait for.
In town on an RTX 4060 with a Ryzen 5 7600X: **24.1 → 26.8 fps on average (+11%)**, the lowest
frames 19.3 → 21.9 fps, and the card's idle time between lists cut from 5.7 to 3.5 ms a frame.

This needs **Resizable BAR** (in the BIOS: "Resizable BAR" or "Re-Size BAR Support", with
"Above 4G Decoding"). Without it, Yotikz says so in `logs\play.log` and copies as before.

## No more coloured outlines at night

On 8 GB graphics cards some textures share memory with others (to stay inside the card's
memory). At night, blue, red or green outlines showed on plants along the shore and on the
docks: a texture the game marks as "contents not needed" was read before the game wrote it, and
showed what the other texture had left there. Yotikz now fills such textures with zeros where the
game reads them first, as the console's memory reads.

## AMD graphics cards: a safety net in town

An AMD player's v2.8 ran about 15 minutes in town (v2.7 stopped after one), then the card
stopped, at the same place as before: the ray-traced lighting read a texture the game had just let
go, after a change of the upscaler setting. On the console that memory stays readable for a while;
on the PC it was gone.

- **Textures the game lets go stay about 6 seconds longer** before Yotikz destroys them (cards
  other than NVIDIA's only; NVIDIA cards run as before).
- **The log names each large texture let go** (render targets, depth, writable textures), so a
  stop that still happens can be traced to its texture.

If an AMD card still stops: turn frame generation off (F10), and if that is not enough,
`ray_tracing = off` in `options.ini`. Please send `logs\play.log` either way.

## Busy processors (Ryzen 7 5800X class): crackling sound and drops

With an 8-core processor and DDR4 memory, the game itself can run short of processor time in
busy streets: frames then take over 50 ms, and the game's own sound crackles in those frames.
What helps most:

- **Frame generation off** (F10): it costs processor time and graphics memory.
- **The memory profile on** in the BIOS (DOCP, EXPO or XMP): otherwise DDR4 runs at 2133 MHz.
- **Resizable BAR on** (see above).

This version's engine also needs less processor time than v2.5 to v2.7 (the heap above, and the
earlier work on the game's threads).

## For testers

- `YOTIKZ_HEAP_DIRECT=0`: feed the game's heap by copies, as before.
- `YOTIKZ_ZERO_DISCARDS=0`: no zero fill of shared textures.
- `YOTIKZ_TEXTURE_GRACE=<frames>`: how long let-go textures stay (default 180 off NVIDIA, 0 on
  it).
- With `YOTIKZ_CARD_TIMES=1` the log also says how much of the view heap the game uses (for the
  work in progress on direct bindings).

Still in this version: everything of v2.5 to v2.8 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
