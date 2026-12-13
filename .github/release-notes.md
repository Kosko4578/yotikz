<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over (options, saves, settings, downloads and caches).
Copying the new files over the old ones works too.
- **NVIDIA cards:** from v2.5, this update does not prepare the shaders again.
- **AMD cards:** the shaders are prepared again once (15 to 30 minutes), for the fix below.

## AMD graphics cards: textures no longer black

On AMD cards (RX 9060 XT and others) almost every texture was black, in v2.4 and still in v2.5.
The layer gave the game's views a heap of over two million slots, as large as the AMD driver
lets it make, and the card drew from it mostly black. AMD cards now get the same heap as NVIDIA
cards (one million slots), the size AMD cards draw correctly with elsewhere. The first start
after the update prepares the shaders again, once.

NVIDIA cards are not affected: their heap was already this size.

## If your fps are low with frame generation on

Frame generation (DLSS or FSR) shows two pictures for each one the game makes, but each picture
the game makes then costs the **processor** more, and DLSS frame generation turns NVIDIA Reflex
on, which makes the processor and the graphics card take turns. On a PC where the processor is
the limit (the F9 panel's card busy % well under 90, as on a Ryzen 7 5800X with DDR4 memory),
that lowers the game's own frame rate: one such run made 18 to 22 pictures a second with its
graphics card about 57% busy. There:

- turn **frame generation off** (F10, Picture) and compare: under about 30 of the game's own
  pictures a second, generated ones also smear edges;
- keep the **30 fps cap**, **Small object cull size 2** (4 on a slow processor) and close other
  programs.

## Still in this version (from v2.5)

More fps in town and fewer drops while the city loads (the processor-side work of v2.5), no
more blocky shadows, the AMD shader compiler crash fix, `fast_math = max`, and the camera that
turns freely. See the [v2.5 notes](https://github.com/Kosko4578/yotikz/releases/tag/v2.5).

## For testers

- `YOTIKZ_VIEW_HEAP=<n>` still asks for a larger view heap (up to 2,097,152) where the card
  takes it; by default every card has 1,000,000.

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
