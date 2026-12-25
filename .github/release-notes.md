<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v4.3: a sharper picture, made at your screen's own size, more frames on NVIDIA cards, settings that fit
your PC, and your saves kept and loaded in a click.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** open the launcher's **Update** tab and click **Update to 4.3**.

- From v4.2, the update goes into the same folder: nothing else to do.
- From v4.1.1 or older, the old launcher puts it into a new folder beside the old one: answer **Yes**
  when it offers to bring everything over. The earlier version is then deleted, once your saves have
  been read again in the new one. Make your desktop shortcut again, this once.

## New in v4.3

- **A picture made for your screen:** DLSS and FSR now bring the picture up to the size of your own
  screen, whether 1080p, 1440p, 4K or ultrawide. On 8 GB cards it stopped at 1920x1080, and a larger
  screen stretched it, which blurred everything. Your settings change by themselves at the first start,
  once; Settings, Output size, has the other sizes.
- **Automatic settings that fit your PC:** the launcher went by the graphics card's memory alone, so an
  RTX 3060 was given the heaviest settings and an RTX 3070 the lightest, held at 30 frames a second. It
  now goes by how fast the card is, and by your screen. Every PC keeps the fine options, which cost
  next to nothing on our RTX 4060; a faster card draws a larger picture, a slower one a slightly smaller
  one, and all may go up to 60. If you never changed what an earlier launcher chose, the new settings
  replace it once; if you did, yours stay. **Settings, Automatic settings** puts them in whenever you
  like, and keeps yours in a file beside them. The other cards are placed by their known speed next to
  ours, not tried here: too heavy or too light on your PC? Tell us its card.
- **About a tenth more frames on NVIDIA cards:** NVIDIA Reflex was on by default. It answers your buttons a
  little sooner, but in this game the graphics card then waits between two frames. In town on our RTX 4060,
  both ways by turns in one run: 34.8 ms a frame with it, 30.7 without, so about 29 and 33 frames a second.
  It is off now unless you turn it on (F10, NVIDIA Reflex); if you had chosen it yourself, it stays. DLSS
  frame generation needs it, and still turns it on.
- **Textures stay sharp while you drive fast:** from about 100 km/h (63 mph) the game itself stopped
  sharpening what came into view, so cars, signs and the road stayed blurry until you slowed down.
  They now load as at any speed. F10, Textures at speed, has the game's own way back.
- **A clearer distance:** the game's haze blurs what lies behind it, by a blur made for a picture drawn
  larger than yours, so the distance looked smeared. It is back to its right width (F10, Distance haze
  blur: auto, the game's own, or off).
- **Better sharpening, for less, and for everyone:** the last step of the picture is ours now. It does
  the same work in a third of the time, and sharpens DLSS's or FSR's picture as it goes: the more your
  screen's size makes it enlarge the picture, the more it sharpens. Really dark places are left alone,
  where sharpening only brought out grain. It is on by default, where the settings earlier versions
  wrote had it off (F10, Upscaler sharpening).
- **Less grain in dark places:** the game's soft light is worked out for points several pixels apart, and
  random steps hide the pattern they would leave: grain, seen in the dark and just behind what moves. The
  steps are half as long now (F10, Grain in the light: auto, the game's own, or none).
- **Shadows that hold still:** with nothing moving, the shade under a parked car still grew darker and
  lighter, about once a second. The game draws its soft light from a few rays at a time, in a pattern
  that comes back every 32 frames, and evened it out over some 12: the pattern showed. It is evened out
  over the whole of it now, for no frame rate: on a still view the soft light moves some 60 % less, and
  so do the reflections on paint and wet ground, which show it. What moves, or changes its light,
  starts afresh as before.
- **Calmer reflections in windows:** on a still view, what the windows reflect kept stirring. The game evens a
  reflection out over time, but threw the past away wherever its few rays happened to agree, which in the
  dark is nearly everywhere. It keeps it now unless the reflection really changes: about half the
  movement, for no frame rate.
- **Faster beside smoke and fire:** the light on smoke, sparks and flames is worked out some fifteen times
  faster on NVIDIA cards, to the last bit the same. Beside a burning car on our RTX 4060 it took 2 to 4 ms of
  a frame: one to two more frames a second there.
- **Fewer freezes when something new appears:** the first burning car, for one, stopped the game twice for
  half a second and more, as its effects were loaded when first drawn. A third more effects are now loaded
  before you play.
- **The best DLSS model for your card, by itself:** on RTX 40 and 50 cards, a picture enlarged a lot is
  now rebuilt by NVIDIA's newer models: finer detail and less noise behind moving things, for about one
  frame a second on an RTX 4060. RTX 20 and 30 cards, on which they cost more, keep the light one.
  F10, DLSS model, has them all and changes as you play, so you can compare on the same view.
- **Your saves, safe:** the launcher keeps a copy of your game before each PLAY, and whenever you ask.
  The Saves tab lists them with the step of the story and the date, and loads one in a click. Every
  copy is checked against the original as it is made.
- **Several games in turn:** start a new game without losing yours. The game in use is always kept in
  the list first, and the choices made in the game's own menus stay.
- **Focus and the camera on the keyboard:** C clicks both sticks at once, for Focus, and I, J, K and L
  push the right stick, for the moments that ask to hold it (asked for in #10). Keys you have set
  yourself are left as they are: to have these too, write `LS = Ctrl, C`, `RS = Mouse3, C`,
  `LookUp = I`, `LookDown = K`, `LookLeft = J` and `LookRight = L` in `bindings.ini`.

## Fixed

- **Dark squares in the sun's shadows,** seen on some walls and grounds as the camera or the sun moved.
- **Small squares on a burning car,** and around marks such as bullet holes: the game lights these in
  tiles of 8x8 pixels, of two kinds, and we took some tiles for the wrong kind.
- **A crash at 4K as a Series S:** with the console set to Series S and the output size to 3840x2160,
  the game crashed as it started.
- **A freeze as the town appears,** rare: when two of the game's own threads prepared the same car at
  once, its list of cars closed on itself and the game stood still for good. A car now keeps the one
  place it has.
- **A crash from the F10 menu:** changing Tinted see-through shadows while playing stopped the game. The
  change now waits for the next start.
- **Key bindings:** bringing an earlier Yotikz over replaced the keys you had set here by its own. They
  stay now (thanks to the player who told us in #10).
- **A game left running unseen:** when another program closed its window (Task Manager, `taskkill`),
  the game went on without one, its memory held. It now ends as with its own close button.
- **The launcher's texts** that were cut: some buttons, a tab's name and the last line of some messages.

Nothing is prepared again after updating from v2.14 or later on an NVIDIA card, or from v4.2 on an AMD
card.

# From v4.2

- **Cleaner sun shadows:** the game drew the sun's soft shadows for half of the pixels, in a
  checkerboard, and Yotikz now has it draw them all: less grain on their edges, for no
  measurable frame rate. The settings Yotikz writes for 8 GB cards had them at low; they are at the
  game's own, medium, again.
- **Sharper roads, floors and walls:** 16x texture filtering by default (the game's own is 4x to
  8x). F10, Texture filtering.
- **Steadier, and slightly faster:** the threads that record the game's draws run at the priority of
  its workers: 28.8 frames a second instead of 27.7, on and off in turns within one play session
  (RTX 4060, 1080p). Where the processor limits, frames are shown at more even intervals (F10,
  Smooth frame pacing).
- **Safer updates:** from this version on, an update goes into the same folder: saves, options,
  shaders and mods do not move, your shortcut stays good, and an update that fails is undone.
- **PlayStation button icons** in the game's prompts, for a PlayStation controller.
- **Every F10 option explained:** point at the **?** next to it.
- **AMD cards:** the game's own quality settings, AMD's own form of the shaders and less overhead.
  Some RX 6000 cards still crash at the start; we are working on it.
- **The launcher says if a graphics card cannot run the game,** and keeps the log of a run that
  crashed (`logs\play-crash.log`) when the game is started again.

Nothing is prepared again after updating from v2.14 or later, on an NVIDIA card. On an AMD card
the shaders are translated again once.

## Measured

A play session of 12 minutes 30 (23,611 frames, no crash) on an RTX 4060 8 GB, Ryzen 5 7600X, 16 GB
of RAM, 1080p, DLSS balanced, Series S mode, ultra textures, high reflections and mirrors, no frame
generation: **31.4 frames a second on
average**, about 30 in a busy town, 1% low about 19, 7.0 GB of video memory at most.

# From v4.1.1

## The frame rate on 8 GB cards

- **The card's memory no longer overflows.** Since v4.0 the game could stay a whole gigabyte past
  what Windows gives it on the card (6.9 GB in use of 5.9 GB, on an RTX 5060), which cost up to
  half of the frames. The game's texture streaming begins lower again on cards of less than 10 GB,
  and now rises to the game's own while the card has room. The view distance is not touched.
- **A middle way for the upscaler.** Installs where none was chosen, and 8 GB cards, get
  *balanced*. v4.1 had put in *quality*, which was too heavy for some. **If you had chosen quality
  yourself and used v4.1, choose it again in F10** (Upscaler mode). It is changed once only.
- **Frame generation can be turned on again after a crash.** The start that follows a graphics card
  reset begins without it, and F10 said it was "fixed" and refused; now F10 turns it on.
- **AMD cards generate 2x at most:** AMD's own frame generation, which they use, makes one frame to
  each. 3x, 4x and 6x are NVIDIA's.
- From v4.1: textures an old launcher had set to low are at high.

# From v4.0

## Faster, with no frame generation

About 10% more frames a second in town on our test PC (RTX 4060, Ryzen 5 7600X, 1080p, DLSS
quality), with the same picture:

- **Lighting in pieces.** The game's lighting lists are recorded in pieces on several threads
  instead of one, which helps most where the processor limits (in a car in town).
- **No more waiting at the descriptor heap.** The threads that record the game's lists took one
  lock for every descriptor the game wrote, some 20,000 times a frame; each 64 KiB stripe of the
  heap now has its own.
- **Fewer pauses on the card.** The texture transitions of one barrier call of the game went to
  the driver one by one, each making the card wait; they now go as one call.

## Frame generation up to 6x

F10 offers **3x, 4x and 6x** next to 2x. The launcher downloads **MFG Unlocker** (by dashdogy,
MIT licence) and sets it up for you; its own menu and its note at the start stay hidden.

## Sharper and more detailed

- The game's own texture streaming budget where the card has room for it (see above).
- The 8 GB preset starts with high textures and no extra sharpening.

## New menus in the game

- **F10** in the launcher's look: settings in clean categories, smooth animations, rounded and
  slightly see-through, usable with the mouse. A click opens an option and a second click sets
  it; the wheel never changes a setting by itself.
- **F9** shows the build, the frame rate and its graph, the upscaler, frame generation and its
  multiplier, card use, video memory and RAM.

## Launcher

- Its own dialogs in place of Windows' message boxes, and opaque panels.

## Still in this version

- **v3.1:** steadier on 8 GB cards (issue #11), and a fix for AMD RX 9000 cards.
- **v3.0:** the Mods tab: drop a mod on the window and it is in.

Still in this version: everything of v2.5 to v4.0 (see their notes).

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
