<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v2.13: many fixes for AMD cards**, and a safer start for everyone.

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over. **The first start after updating translates the
shaders again, once (a few minutes).** On NVIDIA the shaders come out exactly the same as
before (all 25,533 of the game's programs checked byte for byte), so the driver has nothing new
to build. On AMD, 55 programs change.

## AMD cards

The shader translator now tells AMD's card generations apart (RDNA 2, RDNA 3, RDNA 4) and, on
AMD only, writes three forms the way AMD's driver takes them. These come from the findings of
**[VODKA-RDNA](https://github.com/VGLALALA/vodka-rdna)**, written anew in Yotikz's own code:

- **A branch on a negated condition** is written as a branch on the condition, its two ways
  swapped.
- **Ray queries never start below zero:** a ray's negative starting distance is traced from 0,
  as DirectX asks.
- **A ray query's hit is read only where it hit:** after a miss, its distance, triangle and
  barycentrics are not read (DirectX leaves them undefined).

All 55 changed programs pass DirectX's validator, with no new refusal. None of them is in the
group the AMD testers' crash reports named, so tell us how your card does.

What only AMD gets now has a key of its own in the shader cache: a later change for AMD will
never prepare the shaders again on an NVIDIA card.

## A safer start, every card

- **Room for the game's 32-bit memory.** At the start, 512 MB of address space below 4 GB is
  kept for the game; it is given back, and the request made again, the first time the game finds
  no room there (`YOTIKZ_LOW_GUARD=0`: none kept).
- **File reads asked again.** Reads Windows refuses for a moment, for want of memory, are asked
  again (up to 20 times, about a second) instead of failing.
- **After a graphics card reset,** the launcher says so, and the next start goes without frame
  generation, once. Your settings are not changed.
- **Lighter on the processor:** a draw that changes pipeline keeps it with one lock instead of
  three.

Still in this version: everything of v2.5 to v2.12 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
