**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. The first start prepares the game's shaders (15 to 30 minutes, and once more after
updating from an earlier release, since the shaders are translated anew); later starts take under
a minute. You need your own copy of the game.

In this release:

- **Faster in town, same picture:** the translated shaders' 16-bit conversions take about 19
  steps in place of 45, with the very same results (checked over every one of the 4 billion
  inputs). Measured on an RTX 4060 in town: about 24 → 27 fps on average at the same scenes.
- **Optional fast math:** `fast_math = on` in `options.ini` lets the graphics card do two kinds
  of the console's arithmetic its own way: about a tenth less work in the heaviest draws. Off by
  default: in rare cases the result differs from the console's (a pixel can turn black where the
  game multiplies zero by an infinity).
- **Lighter on memory:** the layer's own buffers in the PC's memory take about half as much.
- **For a steadier frame rate on 8 GB cards** (optional, in the in-game menu, F10): small object
  cull size 2, particle shadows off, object detail distance 0.75. Together with fast math, about
  29 fps on average in town and no dips under 25 in our runs, with hardly any visible change.
- For developers: two codes of a program can be measured side by side in one run (a
  `shader-ab` folder beside the layer; nothing happens without it).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
