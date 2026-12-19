<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v3.1: steadier, and a fix for AMD cards.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating from v2.14, v2.15 or v3.0:** open the launcher's **Update** tab and click **Update to 3.1**;
only one replacement shader is prepared again. **From v2.13 or older:** unpack the new version
into a new folder and start it: it finds your earlier Yotikz and offers to bring everything over
(the shaders are translated again once, about ten minutes).

## Fixes

- **Steadier on 8 GB cards.** When the card's video memory runs low, Yotikz lowers the game's
  streaming budget; it now never goes under what the game's texture streaming already holds.
  Going under it stopped the game when opening the map or the pause menu (issue #11).
- **A fix for AMD cards.** A ray-traced replacement shader read the hit it found even after a
  miss, which can stop RX 9000 (RDNA 4) cards.
- **Lighter on the processor.** Each host pipeline is held once per list, and table entries that
  name bytes of the descriptor heap are taken from earlier ones instead of being made again.

## For testers

`YOTIKZ_SPLIT=1` (set before starting `Yotikz.exe`) records the game's lighting lists in pieces
on four threads: more frames a second where the processor limits (in a car in town). It is not on
by default yet: some lights and textures still change for a frame.

## v3.0: the Mods tab

The Multiplayer tab becomes **Mods**, made so adding a mod takes no steps:

- **Drop it.** Drop a mod's `.dll` or `.asi`, or the `.zip`, `.7z` or `.rar` it came in, on the
  launcher's window, whatever tab is showing, or click **Choose a mod**. It goes into the `mods`
  folder (from an archive, the folder holding the mod comes whole, with its settings files), the
  Mods tab shows, and a note says it loads at the next PLAY.
- **Browse mods** opens a site of mods.
- **A switch for each mod.** Turning one off renames its file with `.off` after it, which
  Yotikz does not load: nothing is deleted, and turning it on again puts it back. The sidebar
  counts the mods turned on.
- An empty folder shows where to drop them; **Open mods folder** is a click away.
- **ReVIved-MP** keeps its card: its page, and its settings in Notepad.
- Every new text is in the launcher's 14 languages, in dark and light.

## Still in this version

- **v2.15:** the Update tab ticks off each step of an update and shows a dot when a new version
  is out.
- **v2.14's speed:** on our test PC (RTX 4060, Ryzen 5 7600X, 1440p with DLSS balanced), in the
  same town scene, 29.5 frames a second with v2.13, 33.2 since v2.14.

Still in this version: everything of v2.5 to v2.15 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
