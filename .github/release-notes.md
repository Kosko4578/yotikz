<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v4.1: a finer picture for everyone, for those who update too.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating from v2.14 or later:** open the launcher's **Update** tab and click **Update to 4.1**;
no shader changed, so nothing is prepared again. **From v2.13 or older:** unpack the new version
into a new folder and start it: it finds your earlier Yotikz and offers to bring everything over
(the shaders are translated again once, about ten minutes).

## New in v4.1: a finer picture for everyone

- **After an update too.** The better picture settings of v4.0 only reached new installs. An
  install with no upscaler mode chosen rendered at *performance* (half the output's size each
  way); it now gets *quality*, or *balanced* at 4K. Textures an old launcher had set to low go to
  high. This is done once, and what you chose yourself is kept.
- **PCs with more than 8 GB of video memory** start at *balanced* in place of *performance*.
- **Want the frames back?** A finer picture costs some where the graphics card is the limit: F10,
  Upscaler mode, *performance* is what you had before.

# From v4.0

## Faster, with no frame generation

About 10% more frames a second in town on our test PC (RTX 4060, Ryzen 5 7600X, 1080p, DLSS
quality), with the same picture:

- **Lighting in pieces.** The game's lighting lists are recorded in pieces on several threads
  instead of one, which helps most where the processor limits (in a car in town).
- **No more waiting at the descriptor heap.** The threads that record the game's lists took one
  lock for every descriptor the game wrote, some 20,000 times a frame; each 64 KiB stripe of the
  heap now has its own.
- **Fewer pauses on the card.** The texture transitions of one barrier call of the game went to
  the driver one by one, each making the card wait; they now go as one call.

## Frame generation up to 6x

F10 offers **3x, 4x and 6x** next to 2x. The launcher downloads **MFG Unlocker** (by dashdogy,
MIT licence) and sets it up for you; its own menu and its note at the start stay hidden.

## Sharper and more detailed

- The game's own texture streaming budget is used unless you choose one. A 3,000 MB cap made
  textures coarse and the town look low poly on some 8 GB cards.
- The 8 GB preset starts at DLSS quality, with high textures and no extra sharpening.

## New menus in the game

- **F10** in the launcher's look: settings in clean categories, smooth animations, rounded and
  slightly see-through, usable with the mouse. A click opens an option and a second click sets
  it; the wheel never changes a setting by itself.
- **F9** shows the build, the frame rate and its graph, the upscaler, frame generation and its
  multiplier, card use, video memory and RAM.

## Launcher

- Its own dialogs in place of Windows' message boxes, and opaque panels.

## Still in this version

- **v3.1:** steadier on 8 GB cards (issue #11), and a fix for AMD RX 9000 cards.
- **v3.0:** the Mods tab: drop a mod on the window and it is in.

Still in this version: everything of v2.5 to v4.0 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
