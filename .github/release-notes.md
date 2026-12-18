<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v2.15: a clearer Update tab.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating from v2.14:** open the launcher's **Update** tab and click **Update to 2.15**.
**From v2.13 or older:** unpack the new version into a new folder and start it: it finds your
earlier Yotikz and offers to bring everything over. **No shader change since v2.14:** nothing is
prepared again when you come from v2.14 (from v2.13 or older, the shaders are translated again
once, about ten minutes).

## The Update tab

- **Each step ticked off.** The tab shows this version and the newest on GitHub, then the
  update's four steps: download the package, check its SHA-256, unpack it into a folder of its
  own, start it. The step under way turns, each one done gets its green tick, a failed one is
  crossed out in red.
- **You see at once where you are:** a green check when you have the newest Yotikz, a blue icon
  when a new version is out (with a dot on the tab in the sidebar), a warning when GitHub cannot
  be reached or the update failed.
- **In your language.** The update's progress and its errors are in the launcher's 14 languages
  now, and a failure says what to do for the step it stopped at (check the connection, the free
  space on the drive, or start the new version from its folder).
- Its button sits inside its card again, wide enough for every language.

## Still in this version: v2.14's speed

On our test PC (RTX 4060, Ryzen 5 7600X, 1440p with DLSS balanced), in the same town scene:
**29.5 frames a second with v2.13, 33.2 with v2.14**: fewer command lists, lighter geometry,
DLSS preset K by default, faster passes, lighter on the processor. See v2.14's notes for how.

Still in this version: everything of v2.5 to v2.14 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
