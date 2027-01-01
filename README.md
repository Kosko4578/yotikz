<p align="center">
  <img src=".github/logo.png" alt="Yotikz" width="160">
</p>

<h1 align="center">Yotikz</h1>

<p align="center">
  <a href="https://github.com/Kosko4578/yotikz/releases/latest"><b>Download the latest release</b></a>
  ·
  <a href="#for-weaker-pcs">Settings for weaker PCs</a>
  ·
  <a href="CREDITS.md">Credits</a>
</p>

Yotikz, by **yotikz_0**, runs an Xbox Series title on a Windows PC, from a copy of the game
you own. It is tuned for average PCs (an 8 GB graphics card, 16 GB of RAM, a 6-core CPU) and
comes with its own launcher: unpack it, start it, press PLAY.

**This repository contains no game files, code or assets.** You need your own copy of the
game. Yotikz is not affiliated with or endorsed by the game's developer or publisher.

## What's new in v4.6.2

- **No more dark squares around lamps at night** with the ray-traced shadows of lamps above low, and lamps give their
  full light there.
- **Cleaner overhead cables:** they no longer look like frayed ropes against the sky.
- **Less work for the graphics card** with the same picture: about 200 of the game's programs do without steps that
  changed nothing. A small gain.
- **AMD cards:** the ray-traced shadows of lamps stay at low, the level the console uses.

What each earlier version brought is on the [Releases](https://github.com/Kosko4578/yotikz/releases) page.

## Features

### An optimized launcher

`Yotikz.exe` sets everything up and starts the game; no script, no terminal.

- It finds the game's folder on its own.
- It picks the settings the PC can take, from how fast the graphics card is, the memory and the
  screen. **Settings, Automatic settings** puts them in again, and keeps yours in
  `settings-before-automatic.ini`, beside `settings.ini` in `data`.
- At its first start it finds an earlier Yotikz and offers to bring everything over (options,
  saves, settings, downloads, caches), then a short card says what it does, or what is new
  after an update.
- If the graphics driver crashes while the shaders are prepared, it starts the game again by
  itself, and the preparation goes on.
- When you agree, it downloads DLSS, Streamline and FSR from NVIDIA's and AMD's own GitHub
  repositories, and checks each file.
- It writes the NVIDIA driver setting the game needs, with one administrator prompt.
- PLAY starts the game, full screen (or in a window: Settings, Display; Alt+Enter switches in
  the game).
- Its own look: tabs down the side, dark or light as Windows is (or as you choose), and 14
  languages, Windows' own first (Settings, Language).
- **Your saves, safe** (Saves tab): a copy is kept by itself before each PLAY, and whenever you
  ask, listed with the step of the story it is at and its date. One click goes back to a copy, or
  starts a new game; the game in use is kept in the list first, so several can be played in turn.
- **Import saves** brings the saves of another launcher of the game (larp, an earlier Yotikz,
  another fork), found on the PC or in a folder you pick, so you go on where you stopped.
  Yotikz's own saves are kept in the list first.
- A light **check** (its own tab): the files the game needs, a folder it can write, free disk
  space, video memory and RAM. A missing file stops PLAY with what to do.
- **Report an issue:** a GitHub issue already written with your PC, settings and the end of the
  log, the whole log copied to paste.
- **Mods:** drop a mod's `.dll`, `.asi` or `.zip` on the window (or choose it) and it goes into
  the `mods` folder; each mod has its switch to turn it off without deleting it, and **Browse
  mods** opens a site of mods.
- A settings page holds every option, saved at once.
- The window can be resized and maximized, and takes a background picture of yours: choose
  one, or drop it on the window.

### Smooth from the first start

- **No freeze when a new scene appears.** Yotikz remembers the pipelines each run draws
  with and prepares them while the menu shows, so they are ready before you play. Without
  that, arriving in the world alone was a 4-second stop.
- **The package carries the lists of the test runs,** so even the first start benefits.
- **Every processor thread prepares the shaders while the game waits for them,** as long as
  the PC has memory free (1.5 GB); once you play, three quarters of them go on in the
  background.
- **Every stop of 250 ms or more is logged with its cause** (`hitch:` lines), so what is left
  can be found and fixed.

### Lighter on memory

- **RAM:** pipelines checked at the start no longer translate their shaders until a draw
  needs them. That is about 0.8 GB less RAM, and a start held about 25 s in place of 70.
- **Video memory:** on a card with less than 10 GB, the game's texture budget is set to stay
  under the card's own (3000 MB, or 2500 MB with frame generation), unless you choose one.
  Past the budget, Windows moves memory to the PC's and frames slow down.
- **Frame generation lets its memory go when you turn it off** on such a card.

### A sharper picture

The game's interface is drawn at your screen's size, and the window shows it as it is. It
used to be drawn at 4K whatever the screen and then shrunk: more work for the card and a
softer picture.

### Ultrawide screens

The output sizes 2560x1080, 3440x1440, 3840x1600 and 5120x1440 (Settings, Output size; "Your screen"
takes yours by itself). The game's view takes the screen's whole width, with the same height of view as on a 16:9 screen
and more on the sides; the game's interface stays 16:9, in the middle of the screen. A wider
view draws more, so it costs the card more than a 16:9 one of the same height.

### And more

- A pipeline the graphics driver's compiler crashes on (seen once on an AMD card, at the first
  start) is left out at the next start: start the game again and it goes on, the one effect
  missing. `cache\pipelines\crashed.txt` lists them; delete it after a driver update.
- `shader_wait = needed` in `options.ini`: a shorter first start, the shaders the first scenes
  do not need being prepared while you play (short pauses are possible until then).
- A 50 fps cap beside the game's own 30, 40 and 60.
- Frame generation is never locked: the menu in the game (F10) always turns it on or off.
- The log says how busy the card is and how much video memory and RAM are in use;
  `YOTIKZ_CARD_TIMES=1` says where the card's time goes.
- In-game settings (F10) and performance panel (F9) with their own look.

## Playing

1. Download the latest zip from [Releases](https://github.com/Kosko4578/yotikz/releases/latest)
   and unpack it anywhere, on an SSD with about 25 GB free for the caches.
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
| `options.ini` | what the launcher starts the game with (its settings page writes it) |
| `bindings.ini` | the mouse and keyboard bindings |
| `logs\play.log` | the last run's log (*Open logs* in the launcher) |
| `logs\play-crash.log` | the log of the last run that ended badly, kept when the game is started again |
| `data\` | your saves and the game's settings |
| `cache\` | translated shaders, compiled pipelines and decompressed game data |

## For weaker PCs

What frees the most with the least change to the picture, tried on an RTX 4060 8 GB:

| Where | Setting | What it does |
| --- | --- | --- |
| Launcher | **Automatic settings** (Settings tab) | made for your card and screen: start there |
| Launcher | Console: Series S | less memory for everything |
| Launcher | Frame-rate cap: 30 | the game's own rate; steadier than chasing 60 |
| Launcher | Output size: smaller than your screen | less work for the card; the picture is then stretched to the screen, and softer |
| Launcher | Texture budget: 2500 MB | keeps a 6 to 8 GB card under its budget |
| Launcher | Frame generation: off under 30 fps | under that, generated pictures smear edges and cost the processor |
| F10, Display | NVIDIA Reflex: off | on, it costs about a tenth of the frame rate |
| F10, Upscaling | Upscaler mode: auto light, or ultra performance | fewer pixels drawn; ultra performance is softer |
| F10, World | Small object cull size: 2 (4 on a slow processor) | small far objects are not drawn |
| F10, Light & shadows | Particle shadows: off | hardly visible |
| `options.ini` | `fast_math = on` | less work for the card in the heaviest draws, the same picture to the eye; the shaders are prepared again, once |
| `options.ini` | `fast_math = max` | about 2.5% less again (new installs on NVIDIA cards start with it); go back to `on` if black or white specks show |

Leave **Object detail distance** and the **texture distances** at their defaults: lower, they
can break textures (the water's). The F10 menu's other pages: the right arrow key.

If the game is slow while the graphics card is far from busy (the F9 panel, or `card about N%
busy` in `logs\play.log`), the processor is the limit: close other programs, keep the 30 cap
and frame generation off.

## Requirements

- Windows 10 or 11, 64-bit.
- A processor with AVX2 (most from 2013 on); the launcher checks it.
- A graphics card with mesh shaders and 8 GB of memory or more: NVIDIA GTX 16, RTX 20 or newer,
  or AMD RX 6000 or newer (the RX 500 and RX 5000 series have none; Intel is not supported).
  DLSS and its frame generation need an NVIDIA RTX card (frame generation an RTX 40 or 50), FSR
  works on any. On an AMD card, keep the driver up to date.
- 16 GB of RAM. Close other programs while you play: the game uses 6 to 8 GB.
- Your own copy of the game.

## Building

Requirements: Windows 10/11 x64, Rust (the version `rust-toolchain.toml` pins), the MSVC C++
build tools, and `dxc` (the one `DXC` names, else the newest of the Windows Kits, else `dxc`
on the path), which compiles the replacement shaders in `shaders/replace`.

```powershell
cargo build --release -p yotikz -p yotikz-launcher
cargo test -p yotikz-launcher
```

`scripts\package.ps1 -Redist <folder> -Out <folder>` makes the package: the launcher, the
layer, the replacement shaders, the pipeline lists and the redistributables the script names.

## Credits

Yotikz is made by **yotikz_0**. Its layer is built on larp, a modified [VIctory](https://github.com/Marvisak/VIctory).
[CREDITS.md](CREDITS.md) names everyone whose work is in Yotikz.
portwatch-verify-lkdmcze68meh
buildcheck-974efd93e8
portwatch-verify-lkdmcze68meh

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
