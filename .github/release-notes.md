<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v4.2: a cleaner picture, steadier frames, and updates that keep your saves where they are.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** open the launcher's **Update** tab and click **Update to 4.2**. The old launcher puts
it into a new folder beside the old one: answer **Yes** when it offers to bring everything over. The
earlier version is then deleted, once your saves have been read again in the new one. **Make your
desktop shortcut again, this once:** from v4.2 on, updates stay in the same folder.

## New in v4.2

- **Cleaner sun shadows:** the game drew the sun's soft shadows for half of the pixels, in a
  checkerboard, and Yotikz now has it draw them all: less grain on their edges, for no
  measurable frame rate. The settings Yotikz writes for 8 GB cards had them at low; they are at the
  game's own, medium, again.
- **Sharper roads, floors and walls:** 16x texture filtering by default (the game's own is 4x to
  8x). F10, Texture filtering.
- **Steadier, and slightly faster:** the threads that record the game's draws run at the priority of
  its workers: 28.8 frames a second instead of 27.7, on and off in turns within one play session
  (RTX 4060, 1080p). Where the processor limits, frames are shown at more even intervals (F10,
  Smooth frame pacing).
- **Safer updates:** from this version on, an update goes into the same folder: saves, options,
  shaders and mods do not move, your shortcut stays good, and an update that fails is undone.
- **PlayStation button icons** in the game's prompts, for a PlayStation controller.
- **Every F10 option explained:** point at the **?** next to it.
- **AMD cards:** the game's own quality settings, AMD's own form of the shaders and less overhead.
  Some RX 6000 cards still crash at the start; we are working on it.
- **The launcher says if a graphics card cannot run the game,** and keeps the log of a run that
  crashed (`logs\play-crash.log`) when the game is started again.

Nothing is prepared again after updating from v2.14 or later, on an NVIDIA card. On an AMD card
the shaders are translated again once.

## Measured

A play session of 12 minutes 30 (23,611 frames, no crash) on an RTX 4060 8 GB, Ryzen 5 7600X, 16 GB
of RAM, 1080p, DLSS balanced, Series S mode, ultra textures, high reflections and mirrors, no frame
generation: **31.4 frames a second on
average**, about 30 in a busy town, 1% low about 19, 7.0 GB of video memory at most.

# From v4.1.1

## The frame rate on 8 GB cards

- **The card's memory no longer overflows.** Since v4.0 the game could stay a whole gigabyte past
  what Windows gives it on the card (6.9 GB in use of 5.9 GB, on an RTX 5060), which cost up to
  half of the frames. The game's texture streaming begins lower again on cards of less than 10 GB,
  and now rises to the game's own while the card has room. The view distance is not touched.
- **A middle way for the upscaler.** Installs where none was chosen, and 8 GB cards, get
  *balanced*. v4.1 had put in *quality*, which was too heavy for some. **If you had chosen quality
  yourself and used v4.1, choose it again in F10** (Upscaler mode). It is changed once only.
- **Frame generation can be turned on again after a crash.** The start that follows a graphics card
  reset begins without it, and F10 said it was "fixed" and refused; now F10 turns it on.
- **AMD cards generate 2x at most:** AMD's own frame generation, which they use, makes one frame to
  each. 3x, 4x and 6x are NVIDIA's.
- From v4.1: textures an old launcher had set to low are at high.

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

- The game's own texture streaming budget where the card has room for it (see above).
- The 8 GB preset starts with high textures and no extra sharpening.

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
