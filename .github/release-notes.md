<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over. **From v2.6 this update does not prepare the shaders
again** (NVIDIA and AMD alike).

## AMD graphics cards: the crash at the world's first frames

With v2.7 an RX 9060 XT still stopped a minute after the start, as the world first drew: this
time the device-removed data named it, a page fault in one of the game's ray-traced lighting
programs. Three changes, for cards other than NVIDIA's (NVIDIA cards run as before):

- **The first frames that trace are not traced.** For the first 60 frames in which the game asks
  for ray tracing, and again after a stretch of 30 frames without (a loading screen), its
  ray-traced programs are left out: on AMD cards those frames met the world's loading and stopped
  the card. Ray-traced effects come in about two seconds after the world shows.
- **No tracing over structures nothing has built.** A ray-traced program whose structure the game
  has not built yet is left out, instead of tracing an empty one, which an AMD card could not
  finish.
- **Barriers AMD cards need.** Everything before the passes that prepare the ray-tracing
  structures' inputs now finishes first, and the mapping of streamed geometry's memory waits for
  the copies still writing it: AMD cards keep a barrier's scope strictly, and raced there.

These follow what the AMD-focused forks of the same base found on Radeon cards (VODKA-RDNA, and
the larp forks it credits), written again in Yotikz's own code.

If an AMD card still stops: `ray_tracing = off` in `options.ini`, and send `logs\play.log`.

## For testers

- `YOTIKZ_RT_HOLD_FRAMES=<n>`: frames held back at the start of tracing (default 60 off NVIDIA,
  0 on it).
- `YOTIKZ_RT_EMPTY=1`: off NVIDIA, trace an empty structure as before instead of leaving the
  program out.

Still in this version: everything of v2.5 to v2.7 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
