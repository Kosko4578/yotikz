<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v2.12 is three versions in one (v2.10, v2.11 and v2.12):** a big update.

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over. **Nothing in the shader translation changed since
v2.6: updating from v2.6 or later does not prepare the shaders again** (NVIDIA and AMD alike).

## A new launcher

- **Tabs down the side:** Play, Settings, Saves, Check, Multiplayer, Report an issue, About.
  Everything the old launcher did is still there.
- **A dark and a light look** in Apple's colours, following Windows' own choice (and its
  changes), or chosen in Settings (Appearance) or with the sun and moon button.
- **14 languages:** English, French, German, Spanish, Italian, Brazilian Portuguese, Polish,
  Russian, Ukrainian, Turkish, Dutch, Japanese, Korean and Simplified Chinese. Windows' own
  language comes first; Settings, Language chooses another.
- **Animations drawn at your screen's refresh rate** (144 frames a second on a 144 Hz screen),
  and nothing drawn while nothing moves or the window is minimized.
- **Settings values open a menu** of all their values; the arrows still step through them.
- **Notes show as small cards** at the foot of the window, which close by themselves.
- **The check has its own tab** with every problem and this PC's details, and a badge on the tab
  counts what it found.
- **The check no longer says a 16 GB PC has too little RAM.** Windows keeps part of the memory
  for the hardware, so 16 GB showed as 15; the launcher now reads the memory installed.

## Report an issue

The new tab opens a GitHub issue already written: this PC, your settings and the end of the last
log, your user name taken out of the paths. The whole log is copied too: paste it into the issue.

## A mods folder

The DLLs in the `mods` folder beside `Yotikz.exe` are loaded into the game as larp loaded its
own, so larp's mods run on Yotikz too. Made for **[ReVIved-MP](https://github.com/ReVIvedMP/ReVIved-MP)**,
its team's multiplayer: put its `revived.dll` in `mods`, then set the server and your name in
its settings (the Multiplayer tab opens the folder and the settings). ReVIved-MP is its team's
work and is not part of Yotikz; report its own problems on its page.

- The mods are loaded once Yotikz's own hooks are in, before the game runs: a mod that hooks the
  same function as Yotikz finds it taken and leaves it (ReVIved-MP then keeps time on its own
  thread), so Yotikz's mouse aiming is never lost to it.
- While there are mods, the game's image is mapped under larp's name, the name larp's mods look
  for. All 681 places ReVIved-MP checks in the game's code were compared with Yotikz's: the same
  bytes, and none of them touched by Yotikz's own hooks.
- Without a `mods` folder (or with `YOTIKZ_NO_MODS=1`) nothing changes.
- Not yet played in a whole multiplayer session on Yotikz: tell us how it goes.

## The game itself

- **Steadier sound on busy processors.** The game's audio effects (its reverb) and its voice
  decoding run on threads of their own instead of the game's, which a busy processor left late,
  a cause of the crackling. `YOTIKZ_AUDIO_ASYNC=0`: as before.
- **Lighter on the processor.** The draw lists reuse the entries earlier draws built for the
  same data (`YOTIKZ_LIST_REUSE=0`: off), and the threads that record the draws follow the
  processor: six up to 12 threads, seven up to 14, eight above.
- **Steadier on 8 GB cards.** The game's streaming budgets follow the card's free video memory:
  lower when the card is full, back up when it has room (`YOTIKZ_STREAM_FOLLOW=0`: fixed).
- **FSR frame generation paced evenly:** both pictures of a frame are shown at their own share
  of it, thanks to **Skywind** (pull request #1), with the screen held by one of them at a time.
- `YOTIKZ_VIDMEM_UPLOAD=1` (testers, NVIDIA): the heap's uploads in the card's CPU-visible memory.

## A correction

v2.9 said "about +11% fps in town". Those runs did not draw the same amount; at equal draws the
direct heap gives about 4%, up to 10% depending on the scene. Sorry for the round number.

Still in this version: everything of v2.5 to v2.9 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
