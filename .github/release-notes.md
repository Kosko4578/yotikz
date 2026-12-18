<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v2.14: faster everywhere**, and updates in one click.

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating from v2.13 or older:** unpack the new version into a new folder and start it: it finds
your earlier Yotikz and offers to bring everything over. **The first start after updating
translates the shaders again, once (about ten minutes):** the translator changed for every card.
**From v2.14 on, updating is one click:** the launcher's new **Update** tab does it for you.

## Faster

On our test PC (RTX 4060, Ryzen 5 7600X, 1440p with DLSS balanced), in the same town scene:
**29.5 frames a second before, 33.2 now**; 33 to 35 on foot while playing. Driving is smoother
too. How:

- **Fewer command lists.** The game sends about 250 command lists a frame, and each one costs the
  graphics card a start and a step from the one before, even when it only holds a few barriers or
  clears. Lists with no draw in them are now recorded at the end of the list before them, when
  the game submits them: about 200 fewer lists a frame for the card (`YOTIKZ_MERGE_LISTS=0` turns
  this off).
- **Lighter geometry.** The game's mesh shaders now tell the card how many vertices and triangles
  they really make, not always the most they may; the heaviest geometry passes take a third to a
  half less card time (`YOTIKZ_MESH_COUNTS=0`: as before).
- **Faster DLSS.** DLSS uses preset K by default: a third less card time than preset M for the
  same picture quality (`YOTIKZ_DLSS_PRESET` chooses another).
- **Faster passes.** Two dozen of the heaviest shaders read their descriptor tables through a
  constant buffer, which the card serves faster than memory (`YOTIKZ_TABLE_CBV=0`: as before).
- **In a car:** the light probes' shading, the irradiance cache and the car paint cost the card
  less.
- **Lighter on the processor:** the build is tuned on a recorded town run (profile-guided
  optimisation), buffer copies go to the copy queue ahead of the submissions that need them, and
  the work done at each submission is smaller.

All of the game's shaders pass DirectX's validator as before (no new refusal).

## Updates in one click

The launcher has an **Update** tab: it asks GitHub for the newest Yotikz at each start, and when
there is one, a click downloads it, checks it against the SHA-256 published with it, unpacks it
into a folder of its own beside this one and starts it. Its first start offers to bring
everything over: your settings, your saves and the prepared shaders (moved, not copied), so only
what changed is prepared again. The old folder stays as it is until you delete it.

## The Check tab

It now warns when Resizable BAR is off, when other programs took the graphics card's memory in
the last game, and when frame generation was on while the game made fewer than 30 frames a second
of its own.

Still in this version: everything of v2.5 to v2.13 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
