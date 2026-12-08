# Yotikz

A compatibility layer that runs an Xbox Series title on a Windows PC, from a copy of the
game you own, made for average PCs: an 8 GB graphics card, 16 GB of RAM, a 6-core CPU.

**This repository contains no game files, code or assets.** You need your own copy of the
game. Yotikz is not affiliated with or endorsed by the game's developer or publisher.

## A fork of larp, itself a fork of VIctory

Yotikz is a fork of **larp** (its commit 67a25de), a modified
[VIctory](https://github.com/Marvisak/VIctory). Nearly all of the layer, the translation of the
console's shaders and the emulation of its system and graphics APIs, is their work, under the
GNU General Public License, version 3 or later. Yotikz builds on it: it keeps every feature of
larp and adds the app, the changes below for stability and memory, and its own look. See
[CREDITS.md](CREDITS.md) for everyone whose work is in it: VIctory and its contributors, XCL,
and Darner, whose mouse and keyboard support larp carries.

## What Yotikz adds to larp

**The app** (`Yotikz.exe`): one window in place of larp's scripts.

- It finds the game's folder on its own.
- It reads the graphics card and the RAM and picks the settings the PC can take.
- When you agree, it downloads DLSS, Streamline and FSR from NVIDIA's and AMD's own GitHub
  repositories, and checks each file.
- It writes the NVIDIA driver setting the layer needs, with one administrator prompt.
- A green PLAY starts the game.
- A settings page holds every option of `options.ini`, saved at once.
- The window can be resized and maximized, and takes a background picture: choose one, or
  drop it on the window.

**No freeze on first use.** larp makes every pipeline at the start but keeps only the ones
the game has drawn with, so the first draw with any other one rebuilt it on the game's own
thread, 10 to 20 ms each; arriving in the world was one such stop of 4 s. Yotikz:

- remembers the pipelines each run draws with, and makes and keeps them while the menu shows;
- carries the list of its own test runs, so the first start benefits too;
- writes a `hitch:` line in the log for each stop of 250 ms or more, saying what caused it.

**Less RAM.** A pipeline made at the start only to check that its compiled form is on disk no
longer translates its shaders: they are translated when a draw first needs them. That is
about 0.8 GB less RAM and a start held about 25 s in place of 70.

**Video memory kept under the card's budget.**

- On a card with less than 10 GB, the game's texture budget is 3000 MB (2500 MB with frame
  generation) unless you choose one. At the game's own 3977 MB an 8 GB card went past its
  budget, and Windows then moves memory to the PC's.
- Frame generation lets its memory go when you turn it off on such a card.

**The interface at the screen's size.** The game's interface is drawn at the screen's size,
and the window shows it as it is. It used to be drawn at 4K whatever the screen, then shrunk.

**And:**

- A 50 fps cap beside the game's 30, 40 and 60.
- Frame generation is never locked: the menu in the game (F10) always turns it on or off.
- The log says how busy the card is and how much video memory and RAM are in use, and
  `YOTIKZ_CARD_TIMES=1` says where the card's time goes.
- The in-game panels (F9, F10) have their own look.

## Playing

1. Download the latest zip from [Releases](https://github.com/Kosko4578/yotikz/releases/latest)
   and unpack it anywhere, on an SSD with about 10 GB free for the caches.
2. Start `Yotikz.exe`. It looks for the game, reads your PC and asks two questions: whether
   to download DLSS, Streamline and FSR, and whether to write the NVIDIA driver setting.
3. Press **PLAY**.

The first start prepares the game's shaders before the menu takes input, which can take 15
to 30 minutes; the progress shows at the top of the screen. Later starts take under a minute.

In the game: **F10** opens the settings (upscaler, frame generation, Reflex, the game's own
graphics options) and **F9** the performance panel.

Beside `Yotikz.exe`:

| | |
| --- | --- |
| `options.ini` | what the app starts the game with (the settings page writes it) |
| `bindings.ini` | the mouse and keyboard bindings |
| `logs\play.log` | the last run's log (*Open logs* in the app) |
| `data\` | your saves and the game's settings |
| `cache\` | translated shaders, compiled pipelines and decompressed game data |

## Requirements

- Windows 10 or 11, 64-bit.
- A DirectX 12 graphics card with 8 GB of memory or more; DLSS and its frame generation need
  an NVIDIA RTX card (frame generation an RTX 40 or 50), FSR works on any.
- 16 GB of RAM. Close other programs while you play: the game and the layer use 6 to 8 GB.
- Your own copy of the game.

## Building

Requirements: Windows 10/11 x64, Rust (the version `rust-toolchain.toml` pins), the MSVC C++
build tools, and `dxc` (the one `DXC` names, else the newest of the Windows Kits, else `dxc`
on the path), which compiles the replacement shaders in `shaders/replace`.

```powershell
cargo build --release -p yotikz -p yotikz-launcher
cargo test -p yotikz-launcher
```

`scripts\package.ps1 -Redist <folder> -Out <folder>` makes the package: the app, the layer,
the replacement shaders, the pipeline lists and the redistributables the script names.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
