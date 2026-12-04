# Yotikz

**A compatibility layer that runs Xbox Series X|S game builds on Windows PCs, translating
the console's system calls, graphics commands and shaders for Windows and Direct3D 12 as
the game runs.**

> **Legally obtained games only.** This repository contains no game files, code or assets.
> You need a game you own, dumped by you from your own console. We do not say where to get
> games, and posts asking for them are removed. Yotikz is not affiliated with or endorsed
> by Microsoft, NVIDIA, AMD or any game developer or publisher.

[Download](https://github.com/Kosko4578/yotikz/releases/latest) ·
[Report a problem](https://github.com/Kosko4578/yotikz/issues/new/choose) ·
[Ideas and questions](https://github.com/Kosko4578/yotikz/discussions) ·
[Contribute](CONTRIBUTING.md) ·
[Every setting](docs/reference.md) ·
[Lire en français](README.fr.md)

## Made for average PCs

Translation layers like this one are rare, and the few that exist are tuned for high-end
PCs: 32 GB of RAM, 12 to 16 GB graphics cards, 8-core and larger CPUs. On an ordinary
gaming PC they run out of memory, stall for seconds while the world streams in, or show
untextured objects.

**Yotikz is one of the very few built for the PCs most people have**: an 8 GB graphics
card such as an RTX 4060, 16 GB of RAM and a 6-core CPU. Every default was measured on
such a PC, and the launcher sets them for you:

- **Video memory kept under the card's budget**: texture sizes chosen for 8 GB cards, the
  ones that do not fit parked in PC memory, frame generation left off where it would take
  2 GB of a small card.
- **Loading spread over the CPU**: a scene change asks for 10,000 loads at once; Yotikz
  unpacks them on two thirds of the cores, so new places do not stay low-detail for seconds.
- **Nothing compiled while playing**: every shader and pipeline is prepared before the game
  starts, instead of stalls mid-game.
- **Light on the CPU while playing**: no overlays but a small frame counter.

The result on an RTX 4060 8 GB, a Ryzen 5 7600X and 16 GB of RAM: about 30 to 35 frames a
second, with objects detailed as soon as a scene appears. On the same PC, settings tuned for
bigger PCs left textures waiting 20 to 40 seconds at scene changes and new objects
low-detail or white.

## What it does

A console game is a Windows-like program built for one fixed machine. Yotikz gives it that
machine on a PC, piece by piece:

| Part | What Yotikz does |
| --- | --- |
| **The game's own code** | Loads the game's x86-64 program and libraries and runs them natively on your CPU: no CPU emulation. Imports are bound to our own implementations. |
| **System libraries** | Re-implements the console's system calls in Windows terms: memory (the console's single memory pool mapped onto a PC's separate RAM and video memory), threads, files, DirectStorage loading, audio decoding (XMA, Opus), input (controllers, keyboard and mouse), saves. Network access is blocked. |
| **Graphics** | Translates the console's Direct3D 12 variant to the PC's Direct3D 12: command lists, descriptor heaps, memory placed by address, copies between the game's memory and the card, queues and fences. |
| **Shaders** | Translates every shader from the console GPU's machine code (RDNA 2 instructions) to DXIL, the PC's shader format, including 64-lane programs on 32-lane cards. Translations and built pipelines are cached on disk. |
| **Upscaling and frame generation** | Routes the game's upscaler calls to NVIDIA DLSS (or AMD FSR), and adds DLSS or FSR frame generation where the card supports it. |
| **Memory on small cards** | Streams textures, parks the ones that do not fit in PC memory, and keeps the card under its budget, so 8 GB cards run. |
| **The launcher** | Prepares every shader and pipeline before the game starts, so nothing is compiled while you play, and picks settings for your PC. |

## Requirements

| | Minimum | Recommended |
| --- | --- | --- |
| Windows | 10 or 11, 64-bit | 11 |
| Graphics card | NVIDIA RTX 20 series or newer with **8 GB** of video memory | RTX 40 or 50 series, 12 GB or more |
| RAM | **16 GB** | 32 GB |
| CPU | 6 cores with AVX2 | 8 cores or more |
| Storage | SSD | NVMe SSD |
| Page file | Windows-managed | Windows-managed |

The shaders need Shader Model 6.6 and mesh shaders, which NVIDIA cards have from the RTX
20 series on. Frame generation needs an RTX 40 card or newer with hardware-accelerated GPU
scheduling turned on in Windows (Settings, System, Display, Graphics).

Measured on an RTX 4060 8 GB, a Ryzen 5 7600X and 16 GB of RAM with the MEDIUM settings
the launcher picks for that PC: about **30 to 35 frames a second**, with every shader
prepared before the game.

## Quick start (no terminal)

1. Download the newest `yotikz-<version>-windows-x64.zip` from
   [Releases](https://github.com/Kosko4578/yotikz/releases/latest) and unzip it into a folder
   of its own.
2. Double-click **`lanceur.exe`** (the launcher). Windows may say the publisher is unknown:
   choose *More info*, then *Run anyway*.
3. **The first time only**, the launcher:
   - asks you to pick the game's program, `game_scarlett_master.exe`, in your own dump's folder;
   - shows the minimum requirements and asks whether your PC has more than 8 GB of video
     memory and more than 16 GB of RAM, to choose the quality (HIGH or MEDIUM);
   - downloads NVIDIA's DLSS files from NVIDIA's own GitHub, checked against their signature.
4. A **preparation window** translates every shader and builds every pipeline. The first
   time this takes a while (tens of minutes on a 6-core CPU); after that it takes seconds,
   until Yotikz or your graphics driver is updated. Let it finish: *Play now* skips it, and
   the game then stutters while it compiles.
5. The game starts. Press **F1** for the settings menu. The frame rate shows in small
   white figures at the top left (F1, *FPS AT THE TOP*, turns it off).

Your settings, logs, shader cache and saves are in `%LOCALAPPDATA%\yotikz` (paste that
into File Explorer's address bar).

## Settings

The launcher writes its choice once; change anything later in the **F1** menu, or in
`%LOCALAPPDATA%\yotikz\yotikz-settings.txt` (one `NAME=VALUE` a line).

| Preset | For | What it sets |
| --- | --- | --- |
| **MEDIUM** | 8 GB of video memory or 16 GB of RAM | Series S profile at 1280x720 with DLSS Quality, textures at LOW, no frame generation, loading on two thirds of the CPU |
| **HIGH** | More than 8 GB of video memory and more than 16 GB of RAM | Series X profile at 1080p shown at 1440p with DLSS Quality, textures at MEDIUM |

[docs/reference.md](docs/reference.md) explains every row of the F1 menu and every
`YOTIKZ_` switch, with what it costs.

## When something goes wrong

1. Read [docs/troubleshooting.md](docs/troubleshooting.md).
2. Search the [issues](https://github.com/Kosko4578/yotikz/issues?q=is%3Aissue); if yours is
   there, add your logs to it.
3. Otherwise [open an issue](https://github.com/Kosko4578/yotikz/issues/new/choose) with the
   template that fits, and attach both logs:
   - the play log: the newest `yotikz-play-*.log` in `%LOCALAPPDATA%\yotikz\logs\`;
   - the launcher's log: `%LOCALAPPDATA%\yotikz\logs\lanceur.log`.

Check logs for your Windows user name before posting them. Never attach game files or
videos.

## Building from source

You need [Rust](https://rustup.rs) (the version is pinned in `rust-toolchain.toml`) and
the Visual Studio Build Tools with *Desktop development with C++*.

```powershell
git clone https://github.com/Kosko4578/yotikz
cd yotikz
cargo build --release -p yotikz -p lanceur
```

`target\release\` then holds `yotikz.exe` (the layer) and `lanceur.exe` (the launcher);
keep them side by side. A release build takes 10 to 30 minutes from scratch.

Before a commit, `cargo xtask install-hooks` installs a check that refuses any game file
(see [docs/asset-policy.md](docs/asset-policy.md)).

| Folder | What is in it |
| --- | --- |
| `apps/yotikz` | The command line program: `play`, `preload`, `rig`, `translate` and tools |
| `apps/lanceur` | The launcher |
| `crates/yotikz-loader` | Loads and runs the game's program |
| `crates/yotikz-hle` | The console's system libraries |
| `crates/yotikz-gpu` | Direct3D 12 translation, memory, textures, upscaling, the F1 menu |
| `crates/yotikz-shader` | Shader translation to DXIL |
| `crates/yotikz-formats` | Texture, compression and audio formats |
| `crates/yotikz-core`, `yotikz-pe`, `yotikz-pipeline`, `yotikz-game`, `yotikz-simd` | Settings and paths, program images, offline conversion, per-title fixes, vector routines |
| `docs` | Reference, troubleshooting, architecture and research notes |

## Helping

Everyone can help, not only programmers:

- **Test** a release or a pull request on your PC and post what you saw in
  [Discussions](https://github.com/Kosko4578/yotikz/discussions).
- **Report** crashes, graphics faults and slow scenes in
  [Issues](https://github.com/Kosko4578/yotikz/issues/new/choose), one problem per issue.
- **Suggest** improvements in the *Ideas* category of Discussions.
- **Send code** as a pull request: read [CONTRIBUTING.md](CONTRIBUTING.md) first.

Please follow the [code of conduct](CODE_OF_CONDUCT.md). Security problems go through
[SECURITY.md](SECURITY.md), not public issues.

## Credits and licence

Yotikz is a fork of [Darner](https://git.gtahub.st/TrustNo1/Darner) by TrustNo1 and its
contributors, which grew from Marvisak's VIctory and the forks that followed it;
[CREDITS.md](CREDITS.md) names them. Their work makes up most of this program.

Yotikz is free software under the **GNU General Public License, version 3 or later**
([LICENSE](LICENSE)): you may use, study, share and change it, and what you share must
stay under the same licence with its source.

NVIDIA's DLSS files and AMD's FidelityFX files are not part of this repository and are
not redistributed: the launcher and `yotikz get-dlss` / `yotikz get-fsr` fetch them from
NVIDIA's and AMD's own GitHub, under their licences.
