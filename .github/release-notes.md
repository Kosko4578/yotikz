<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over (options, saves, settings, downloads and caches).
Copying the new files over the old ones works too. **From v2.6, this update does not prepare the
shaders again** (NVIDIA and AMD alike).

## AMD graphics cards: the freeze after entering the town

With v2.6 the textures were right on AMD cards, but on an RX 9060 XT the picture froze about
half a minute after entering the town, and the game ended with "device removed": the card had
stopped answering.

- **Ray-tracing structures made safe.** The layer builds the game's ray-tracing structures on the
  graphics card from the game's own data. A position or a placement of an object that is not a
  finite number (data the game left half written) is now left out of them, as D3D12 defines,
  instead of reaching the card's traversal: NVIDIA cards step over such values, AMD cards can
  walk them without end. Nothing changes in the picture where the data is right.
- **If an AMD card still stops answering:** `ray_tracing = off` in `options.ini` plays without the
  graphics card's ray tracing (the game's ray-traced effects are not drawn). And send us
  `logs\play.log`: on AMD cards the launcher now asks Windows to note what the card was running
  when it stopped (device-removed data), so the log names it.

## Still in this version

- From v2.6: AMD textures no longer black (the same view heap as NVIDIA cards), and the advice
  for low fps with frame generation on a processor-bound PC (try it off: F10, Picture).
- From v2.5: more fps in town and fewer drops while the city loads, no more blocky shadows, the
  AMD shader compiler crash fix, `fast_math = max`, and the camera that turns freely. See the
  [v2.5 notes](https://github.com/Kosko4578/yotikz/releases/tag/v2.5).

## For testers

- `YOTIKZ_RAY_TRACING=0`: no host ray tracing (what `ray_tracing = off` passes).
- `YOTIKZ_D3D12_DRED=1`: device-removed data on any card (the launcher sets it on AMD cards).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
