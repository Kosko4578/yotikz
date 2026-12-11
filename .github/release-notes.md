<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** copy the new files over the old ones; your `options.ini`, `data\` (saves and
settings) and `cache\` stay. The first start after the update translates the shaders again: a
few minutes, or as long as a first start with `fast_math = on`.

## The launcher

- **A new look:** Yotikz has its icon, on `Yotikz.exe`, its window and the taskbar.
- **Full screen from the start:** the game now opens covering the whole screen, without a
  frame. Settings → Display → Window to play in a window; Alt+Enter still switches in the game.
- **Import saves:** a button on the home page looks for the saves of another launcher of the
  game on your PC (larp, an earlier Yotikz, another fork) and offers the most recent ones, so
  you go on where you stopped. You can also pick that launcher's folder yourself. Before
  anything is copied, Yotikz's own saves are put aside in
  `data\<title>\saves-before-import-<date>`, so nothing is lost.
- **A light check of the install:** a new line on the home page's card checks the files the
  game needs, that the folder can be written (not in Program Files), the free disk space, the
  video memory and the RAM. Click it for the details. A missing file stops PLAY and says what
  to do, instead of a crash at the start.
- **Ultrawide screens (experimental):** Settings → Output size has 2560x1080, 3440x1440,
  3840x1600 and 5120x1440. The game's interface stays 16:9, in the middle of the screen, so it
  is not stretched.

## Picture and performance

- **Fast math without its specks:** with `fast_math = on` in `options.ini`, the product of
  zero and an infinity gave an invalid value, which spread into specks of colour (seen through
  foliage at night). It is now 0, as on the console; a product by a constant keeps the fast
  form. Fast math stays off by default.
- **Settings for weaker PCs:** the README has a table of the settings that free the most with
  the least change to the picture. Leave Object detail distance and the texture distances at
  their defaults: lower, they can break textures (the water's).

## Compatibility and fixes

- **AMD cards:** if the graphics driver's shader compiler crashes on one of the game's
  pipelines (seen at an AMD card's first start), Yotikz now remembers it and leaves it out at
  the next start: if the game closes while it prepares its shaders, start it again and it goes
  on, the one effect missing. `cache\pipelines\crashed.txt` lists them; delete it after a
  driver update. Keep the AMD driver up to date.
- **Frame generation with Reflex off:** DLSS frame generation does not run without Reflex (it
  only showed the game's own frames, with an error at each one). Reflex now stays on while
  DLSS frame generation is on.
- **Sound:** the game's audio decoding runs at the highest priority, so a busy processor leaves
  it behind less (fewer crackles on a loaded PC).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
