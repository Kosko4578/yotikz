<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over (options, saves, settings, downloads and caches).
Copying the new files over the old ones works too. **This update does not prepare the shaders
again.**

## At a glance

| | |
| --- | --- |
| 🖥️ **Ultrawide without stretching** | the view takes the screen's whole width; the menus stay 16:9 in the middle |
| 🔴 **AMD graphics cards** | shaders made as NVIDIA's take them, and a driver crash restarts the game by itself |
| ⚡ **A faster first start** | every processor thread prepares the shaders: about 30% faster on the test PC |
| 📦 **Update in one click** | a new Yotikz brings everything from the earlier one, without preparing the shaders again |
| 👋 **Welcome and news** | a short card at the first start and after each update, until you press Continue |
| ⏩ **Play sooner, if you want** | `shader_wait = needed`: in the game sooner, the rest prepared while you play |

## Picture

- **Ultrawide without stretching.** The game sets its cameras for a 16:9 screen whatever the
  output, so on 2560x1080, 3440x1440, 3840x1600 or 5120x1440 its 16:9 view was stretched
  across the screen. Yotikz now gives its cameras the output's own shape: the same height of
  view as on a 16:9 screen, and more on the sides. The menus and the HUD keep the game's 16:9
  layout, in the middle of the screen. A wider view draws more, so it costs the graphics card
  more. Nothing changes on a 16:9 output.

## AMD graphics cards

- **Shaders made the way NVIDIA's take them.** The launcher reads the graphics card's maker.
  On an AMD card it has the layer make the game's shaders with waves of 32, as on NVIDIA, not
  AMD's own 64. The crash seen at an AMD card's first start was in AMD's shader compiler, on a
  form only AMD cards got. `amd_compatibility = off` in `options.ini` goes back to it.
- **A driver crash restarts the game.** If the graphics driver crashes while the shaders are
  prepared, the launcher sees it, starts the game again (up to 10 times) and the preparation
  goes on where it stopped, the pipeline it crashed on left out. The last crash's log is kept
  as `logs\play-driver-crash.log`.

## Shaders and the first start

- **Every processor thread prepares the shaders while the game waits for them**, in place of
  three quarters of them, as long as the PC has memory free (at least 1.5 GB, so 16 GB PCs do
  not run short). Once you play, the background work goes back to three quarters. On the test
  PC (a 6-core, 12-thread processor), pipelines are made about 30% faster.
- **Play sooner, if you want:** `shader_wait = needed` in `options.ini` lets you in once the
  shaders of the first scenes are ready, and prepares the rest while you play. A draw whose
  pipeline is not ready yet waits for it, so the picture is the same, but there can be short
  pauses until everything is made. The default, `shader_wait = all`, still prepares everything
  first, with no pause in play.
- The progress at the top of the screen says *Preparing shaders* while you wait, and *Shaders in
  background* while you play.

## The launcher

- **Update in one click.** At its first start, a new Yotikz looks for an earlier one on the PC
  and offers to bring everything over: `options.ini`, `bindings.ini`, your background picture,
  `data\` (saves and the game's settings), the downloaded DLSS, Streamline and FSR files
  (checked), and the caches, moved, not copied, so the shaders are not prepared again. The
  **Import** button on the home page does the same later, or brings the saves alone.
- **Welcome and news.** At the first start, a short animated card says what the launcher does;
  after an update, what is new in that version, once. It stays until you press **Continue**
  (or Enter), so there is time to read it.

## For testers

- With `YOTIKZ_CARD_TIMES=1`, the log now also counts how often the copy queue waits for the
  graphics queue's memory mappings, to find what holds frames back.

## Sound

- Nothing new since v2026.12.11.01, whose audio decoding runs at the highest priority. If the
  sound crackles, it follows frames slower than about 50 ms: a processor that is too busy. The
  README's settings for weaker PCs help.

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
