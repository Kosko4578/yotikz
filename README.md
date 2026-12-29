<p align="center">
  <img src=".github/logo.png" alt="Yotikz" width="160">
</p>

<h1 align="center">Yotikz</h1>

<p align="center">
  <a href="https://github.com/Kosko4578/yotikz/releases/latest"><b>Download the latest release</b></a>
  ·
  <a href="#for-weaker-pcs">Settings for weaker PCs</a>
  ·
  <a href="CREDITS.md">Credits</a>
</p>

Yotikz, by **yotikz_0**, runs an Xbox Series title on a Windows PC, from a copy of the game
you own. It is tuned for average PCs (an 8 GB graphics card, 16 GB of RAM, a 6-core CPU) and
comes with its own launcher: unpack it, start it, press PLAY.

**This repository contains no game files, code or assets.** You need your own copy of the
game. Yotikz is not affiliated with or endorsed by the game's developer or publisher.

## What's new in v4.6

- **Finer textures:** posters, signs and other decorations at their full size, and more detail in the textures around you,
  on vehicles and on weapons.
- **Finer shadows** from the sun and from lamps.
- Put in once by the launcher, on cards with the room for them; what you chose yourself stays.

## What was new in v4.5.9

- **8 GB cards: memory goes back to the card sooner.** Scenery, shadow and reflection data lie in small blocks, which
  empty and go back more easily. The picture is the same.
- **A limit on the disk:** the game data kept unpacked stops at 20 GB, not 256.

## What was new in v4.5.8

- **Sharp roads when the processor is full:** late textures are now loaded at the game's own priority, not after all of
  its threads. The picture is the same.

## What was new in v4.5.7

- **Roads and textures come sooner while you drive fast:** Yotikz reads the game's files in a way Windows is quicker at,
  and textures that are late go first. The picture is the same.
- **Support the project:** a Ko-fi button in the launcher, for those who would like to. Everything stays free.

## What was new in v4.5.6

- **A full graphics card gets its memory back:** blocks of memory that Yotikz emptied were filled again at once, and
  textures still of use were thrown away and read again meanwhile.
- **Textures come sooner while you drive:** Yotikz asks the disk for more at once, with no more work for the processor.

## What was new in v4.5.5

- **Textures keep their room on a full graphics card:** Yotikz no longer cuts the room of the game's textures while it
  still holds memory of its own for later, and gives that back sooner. Roads could turn coarse because of it.

## What was new in v4.5.4

- **Long sessions stay smooth:** after about half an hour of play, one of Yotikz's own checks took longer and longer and
  held up a frame again and again. It now takes the same short time from the first minute to the last.
- **More room on full graphics cards:** the memory of the game's geometry is packed tighter. The picture is the same.

## What was new in v4.5.3

- **Room on small graphics cards** (less than 10 GB): less of the card's memory is held empty, and textures are not
  thrown away and read again for nothing when it is nearly full. The picture is the same.

## What was new in v4.5.2

- **A crash fixed** on graphics cards whose memory is full (`0x80000003`): the game's textures could be left with too
  little room for good, and the game stopped itself.

## What was new in v4.5.1

- **Full graphics cards:** on a card whose memory is full (8 GB with frame generation, for one), the game's textures
  no longer take the last of it, are cut back, and are read all over again.
- **Texture budget:** one set higher than the game's own no longer fills a small card from the start.
- **Reports that help:** the **Report** button now sends what stopped the game.

## What was new in v4.5

- **Fits your processor:** where the processor holds the game back, Yotikz compares a few ways of sharing out its
  work while you play, and keeps another one only if your own frames come out faster. The picture is the same.
- **Less housekeeping** on those PCs: once a second, not every few frames.
- **A log that says why it is slow:** `logs\play.log` now says what keeps the processor busy. It stays on your PC.

## What was new in v4.4.3

- **Automatic settings for everyone:** this update puts in, once, the settings made for your graphics card and your
  screen, also over those of an earlier version. Your tastes stay (frame rate, frame generation, upscaler, blur),
  the graphics settings you had are kept beside the new ones, and what you change after that stays.
- **Sharper textures, on every card:** the game asks for finer textures when it draws a smaller picture and enlarges
  it. Yotikz now passes that on.

## What was new in v4.4.2

A quick fix for AMD cards, and for 8 GB cards that other programs fill:

- **AMD cards:** the camera's focus blur is off, and can be set on any card (F10 > Display > Camera focus blur).
  Settings that make the game rebuild its picture wait for the next start, as changing them in the middle of the
  game could make the card stop answering.
- **8 GB cards:** the room for textures goes by the memory that is really free when other programs hold a lot.
- **Automatic settings** keep your choice for the haze's blur and the camera's focus blur.

## What was new in v4.4.1

A quick fix for 8 GB graphics cards that other programs already use a part of:

- **Room for your other programs:** on cards of less than 10 GB, Yotikz looks at what is really in use on the
  card as it starts, and begins with fewer textures in memory if other programs hold a lot, instead of going past
  the limit Windows sets once the town appears.
- **Nothing added while the town loads:** the room for textures grows only once the town has been there for some
  seconds.
- **The log says who uses the card:** `logs\play.log` names the programs that hold 200 MB or more of its memory.

## What was new in v4.4

Smoother in town, more frames on NVIDIA cards, and AMD cards put right:

- **Smoother in town:** about every five seconds, Yotikz made the game wait for the graphics card to finish
  everything, to clear away what was no longer used: a small jerk, again and again. It no longer does, and
  the drawing no longer waits for the threads that load textures.
- **The big jerks:** the graphics driver's memory is now asked for ahead of time, by one thread instead of
  many at once. In town on an RTX 4060, frames of more than a tenth of a second went from two or three a
  minute to none in a drive of five minutes, the first minute left out.
- **Less of your PC's memory:** 0.7 to 0.9 GB more stays free in town on a 16 GB PC.
- **Calmer reflections on rough ground:** they blend twice as many rays.
- **More frames on NVIDIA cards:** the shaders that shape cars, people, cables and shadows were rewritten
  for these cards: one to two frames a second more in town on an RTX 4060, old and new by turns in one run.
- **Light that lets go:** at night, the glow of a street lamp, or a shadow, no longer stays on a character's
  clothes for some seconds after they walk away.
- **AMD cards put right:** the game's fog, left out by mistake since v4.2, is drawn again. The shaders are
  back to the form AMD players used up to v4.1, the longest played with. FSR is given a larger picture to
  work with where the card has the speed for it, and the finer options are on. Your settings change once,
  by themselves, and yours are kept beside them.
- **A word before heavy settings:** the launcher says so before the game starts when your settings ask far
  too much of your PC, and offers the automatic ones.
- **Updates announced:** the launcher looks for a new version every ten minutes while it is open, never
  while you play, and says when one is out.

On an NVIDIA card, only the rewritten shaders are prepared after updating from v2.14 or later. On an AMD
card, all of them are prepared again, once.

## What was new in v4.3

A sharper picture, more frames on NVIDIA cards, settings that fit your PC, and your saves in your hands:

- **A picture made for your screen:** DLSS and FSR now bring the picture up to the size of your own
  screen, whether 1080p, 1440p, 4K or ultrawide. On 8 GB cards it stopped at 1920x1080, and a larger
  screen stretched it, which blurred everything. Your settings change by themselves at the first start,
  once.
- **Automatic settings that fit your PC:** they went by the graphics card's memory alone; they now go
  by how fast the card is, and by your screen. Every PC keeps the fine options, a faster card draws a
  larger picture, a slower one a slightly smaller one. They replace the ones an earlier launcher chose,
  once, if you never changed them; **Settings, Automatic settings** puts them in whenever you like.
- **About a tenth more frames on NVIDIA cards:** NVIDIA Reflex, which was on by default, left the graphics
  card waiting between two frames. It is off now unless you turn it on (F10, NVIDIA Reflex).
- **Textures stay sharp while you drive fast:** from about 100 km/h (63 mph) the game itself stopped
  sharpening what came into view, so cars, signs and the road stayed blurry until you slowed down. They
  now load as at any speed (F10, Textures at speed).
- **A clearer distance:** the game's haze blurs what lies behind it, by a blur made for a picture drawn
  larger than yours. It is back to its right width (F10, Distance haze blur).
- **Better sharpening, for less, and for everyone:** the last step of the picture is ours now: the same
  picture in a third of the time, and DLSS's or FSR's sharpened as it goes, the more the more it was
  enlarged, but for really dark places, where sharpening only brought out grain. On by default.
- **Less grain in dark places,** and just behind what moves: the game's soft light is mixed with random
  steps half as long (F10, Grain in the light).
- **Shadows that hold still:** with nothing moving, the shade under a parked car grew darker and lighter
  about once a second. The game's soft light is now evened out over the whole of its rays' pattern, for
  no frame rate. What windows reflect stirs about half as much.
- **Faster beside smoke and fire,** one to two frames a second beside a burning car on an RTX 4060, and
  fewer freezes as a first fire or explosion appears.
- **The best DLSS model for your card, by itself:** NVIDIA's newer, finer ones on RTX 40 and 50 cards,
  where the picture is enlarged a lot; the light one elsewhere (F10, DLSS model, has them all).
- **No more dark squares in the sun's shadows,** seen on some walls and grounds as the camera or the sun
  moved, nor small ones on a burning car.
- **Your saves, safe:** the launcher keeps a copy of your game before each PLAY, and whenever you ask.
  The Saves tab lists them with the step of the story and the date, and loads one in a click.
- **Several games in turn:** start a new game without losing yours. The game in use is always kept in
  the list first, and the choices made in the game's own menus stay. Thank you to **Quaii** for the
  idea of the Saves tab (#18).
- **4K as a Series S:** with the console set to Series S and the output size to 3840x2160, the game
  crashed as it started. It starts now.
- **A rare freeze as the town appears,** when two of the game's own threads prepared the same car at
  once, no longer happens.
- **Your keys stay yours:** bringing an earlier Yotikz over no longer replaces the key bindings you have
  set.
- **Focus and the camera on the keyboard:** C clicks both sticks at once, for Focus, and I, J, K and L
  push the right stick, for the moments that ask to hold it. If you have set your own keys, add them in
  `bindings.ini`.
- **Closed for good:** the game went on unseen, its memory held, when another program closed its window
  (Task Manager, `taskkill`). It now ends as with its own close button.
- **The launcher's texts fit in all 14 languages:** some buttons, a tab's name and the last line of
  some messages were cut.

Nothing is prepared again after updating from v2.14 or later, on an NVIDIA card, nor from v4.2 on an
AMD card.

## What was new in v4.2

A cleaner picture, steadier frames, and updates that keep your saves where they are:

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

**Updating from v4.1.1 or older:** the old launcher still puts the new version into a folder of its
own. Answer **Yes** when it offers to bring everything over: the earlier version is then deleted, once
your saves have been read again in the new one. Make your desktop shortcut again, this once.

Nothing is prepared again after updating from v2.14 or later, on an NVIDIA card. On an AMD card
the shaders are translated again once.

## What was new in v4.1.1

- **Frame rate fixed on 8 GB cards:** since v4.0 the game could stay a whole gigabyte past the
  card's memory (6.9 GB in use of the 5.9 GB Windows gave it, on an RTX 5060), which cost up to
  half of the frames. The game's texture streaming begins lower again on cards of less than
  10 GB, and now rises to the game's own while the card has room. The view distance is not
  touched.
- **A middle way for the upscaler:** installs where none was chosen, and 8 GB cards, get
  *balanced*. v4.1 had put in *quality*, which was too heavy for some. If you had chosen quality
  yourself and used v4.1, choose it again in F10. It is changed once only.
- **Frame generation can be turned on again after a crash:** the start that follows a graphics
  card reset begins without it, and F10 said it was fixed; now F10 turns it on.

No shader changed: nothing is prepared again after updating from v2.14 or later.

## What was new in v4.0

More frames without frame generation, multi frame generation, and new menus in the game:

- **More frames, natively:** the game's lighting lists are recorded in pieces on several threads,
  the threads that record the game's lists no longer wait for one another at the descriptor
  heap (one lock became one per 64 KiB stripe), and the texture transitions of one barrier call
  of the game go to the driver as one call. About 10% more frames a second in town on our test
  PC (RTX 4060, 1080p, DLSS quality), with no change to the picture.
- **Frame generation up to 6x:** 3x, 4x and 6x next to 2x in F10. The launcher downloads
  MFG Unlocker (dashdogy, MIT) and sets it up; its own menu and note stay hidden.
- **Sharper and more detailed:** the game's own texture streaming budget unless you choose one
  (a 3,000 MB cap made textures coarse and the town look low poly on some 8 GB cards), and the
  8 GB preset starts at DLSS quality with high textures and no extra sharpening.
- **A new F10 menu:** in the launcher's look, settings in clean categories, smooth animations,
  rounded and slightly see-through, usable with the mouse (a click opens an option, a second
  one sets it; the wheel never changes a setting by itself).
- **A clearer F9 panel:** the build, frame rate and its graph, upscaler, frame generation and
  its multiplier, card use, video memory and RAM.
- **Launcher:** its own dialogs in place of Windows' message boxes, and opaque panels.

No shader changed: nothing is prepared again after updating from v2.14 or later.

## What was new in v3.1

Fixes, and less work on the processor:

- **Steadier on 8 GB cards:** the game's streaming budget, which Yotikz lowers when the card's
  video memory runs low, never goes under what the game's texture streaming already holds (that
  stopped the game opening the map or the pause menu, issue #11).
- **A fix for AMD cards:** a ray-traced shader read the hit it found after a miss too, which can
  stop RX 9000 (RDNA 4) cards.
- **Lighter on the processor:** each host pipeline is held once per list, and more table entries
  are taken from earlier ones instead of being made again.
- For testers: `YOTIKZ_SPLIT=1` records the game's lighting lists in pieces on several threads
  (more frames a second where the processor limits, a car in town), not yet on by default: some
  lights and textures still change for a frame.

One replacement shader changed: nothing else is prepared again after updating from v2.14 or later.

## What was new in v3.0

A Mods tab in the launcher, in place of the Multiplayer tab:

- **Adding a mod is a drop:** drop its `.dll`, `.asi` or `.zip` (`.7z`, `.rar`) on the launcher's
  window, or choose it; it goes into the `mods` folder, the folder with its mod brought whole
  from an archive, and loads at the next PLAY.
- **Browse mods** opens a site of mods.
- **A switch for each mod** turns it off without deleting it, and the sidebar counts the mods
  turned on.
- ReVIved-MP's multiplayer keeps its card there: its page and its settings.
- Every new text is in the launcher's 14 languages.

No shader change since v2.14: nothing is prepared again after updating from v2.14 or v2.15.

## What was new in v2.15

A clearer Update tab in the launcher:

- **Each step ticked off:** the tab shows this version and the newest on GitHub, then the update's
  four steps (download, SHA-256 check, unpack, start), each ticked off as it is made.
- **A dot on the tab** when a new version is out, and an icon for each state: up to date, new
  version, looking, failed.
- **Every word in the launcher's 14 languages,** the update's progress and its errors too; a
  failure says what to do for the step it stopped at.
- Its button sits inside its card again.

No shader change since v2.14: nothing is prepared again after updating.

## What was new in v2.14

Faster everywhere, and updates in one click:

- **About 4 frames a second more in town** on our test PC (RTX 4060: 29.5 before, 33.2 now in the
  same scene), smoother when driving.
- **Fewer command lists:** lists with no draw join the list before them at the submission, about
  200 fewer a frame for the graphics card (`YOTIKZ_MERGE_LISTS=0`: off).
- **Lighter geometry:** mesh shaders tell the card how much they really make
  (`YOTIKZ_MESH_COUNTS=0`: as before).
- **Faster DLSS:** preset K by default (`YOTIKZ_DLSS_PRESET` chooses another).
- **Faster passes:** the heaviest shaders read their tables through a constant buffer
  (`YOTIKZ_TABLE_CBV=0`: as before); light probes, irradiance cache and car paint lighter.
- **Lighter on the processor:** a build tuned on a town run, copies sent ahead.
- **An Update tab in the launcher:** one click downloads the newest Yotikz, checks it, unpacks it
  beside this one and starts it, which brings everything over.

**The first start after updating translates the shaders again, once (about ten minutes).**

## What was new in v2.13

Many fixes for AMD cards:

- **Shaders written for each AMD generation.** The translator tells RDNA 2, 3 and 4 apart and,
  on AMD only, writes negated branches, ray queries' starting distance and their hits the way
  AMD's driver takes them. On NVIDIA the shaders are
  byte for byte the same as before.
- **A safer start on every card:** room kept for the game's 32-bit memory, file reads Windows
  refuses for a moment asked again, and after a graphics card reset the next start goes without
  frame generation, once.
- **Lighter on the processor:** a pipeline change costs less per draw.

**The first start after updating translates the shaders again, once (a few minutes).** Later
changes for AMD only will not do it again on NVIDIA.

## What was new in v2.12 (v2.10, v2.11 and v2.12 in one)

A big one, so it counts as three versions:

- **A new launcher.** Tabs down the side (Play, Settings, Saves, Check, Multiplayer, Report an
  issue, About), a dark and a light look that follow Windows, animations drawn at your screen's
  refresh rate, and **14 languages** (English, French, German, Spanish, Italian, Brazilian
  Portuguese, Polish, Russian, Ukrainian, Turkish, Dutch, Japanese, Korean, Simplified Chinese),
  Windows' own first.
- **Report an issue** opens a GitHub issue already written with your PC, your settings and the
  end of the last log (your user name taken out of the paths), and copies the whole log to paste.
- **A mods folder.** The DLLs in `mods\` beside `Yotikz.exe` are loaded into the game as larp
  loaded its own, once Yotikz's hooks are in. Made for ReVIved-MP's multiplayer (its DLL and
  settings, from its page; the Multiplayer tab opens both). Nothing changes without the folder;
  `YOTIKZ_NO_MODS=1` turns it off.
- **Steadier sound on busy processors:** the game's audio effects and voice decoding run on
  threads of their own (`YOTIKZ_AUDIO_ASYNC=0`: as before).
- **Lighter on the processor:** the draw lists reuse what earlier draws built, and the recording
  threads follow the number of processor threads.
- **Steadier on 8 GB cards:** the game's streaming budgets follow the card's free video memory.
- **FSR frame generation paced evenly**, thanks to Skywind (pull request #1).
- **The check no longer says a 16 GB PC has too little RAM** (Windows keeps part of it for the
  hardware; the installed amount is read now).
- **A correction:** v2.9 said "about +11%" in town. That compared runs that did not draw the
  same amount; at equal draws the direct heap gives about 4%, up to 10% depending on the scene.
- From v2.9: no coloured outlines at night, an AMD safety net in town; from v2.8: AMD no longer
  stops as the world first draws; from v2.5: more fps in town, fewer drops.

Releases are numbered since v2.5: [all releases](https://github.com/Kosko4578/yotikz/releases).

## Features

### An optimized launcher

`Yotikz.exe` sets everything up and starts the game; no script, no terminal.

- It finds the game's folder on its own.
- It picks the settings the PC can take, from how fast the graphics card is, the memory and the
  screen. **Settings, Automatic settings** puts them in again, and keeps yours in
  `settings-before-automatic.ini`, beside `settings.ini` in `data`.
- At its first start it finds an earlier Yotikz and offers to bring everything over (options,
  saves, settings, downloads, caches), then a short card says what it does, or what is new
  after an update.
- If the graphics driver crashes while the shaders are prepared, it starts the game again by
  itself, and the preparation goes on.
- When you agree, it downloads DLSS, Streamline and FSR from NVIDIA's and AMD's own GitHub
  repositories, and checks each file.
- It writes the NVIDIA driver setting the game needs, with one administrator prompt.
- PLAY starts the game, full screen (or in a window: Settings, Display; Alt+Enter switches in
  the game).
- Its own look: tabs down the side, dark or light as Windows is (or as you choose), and 14
  languages, Windows' own first (Settings, Language).
- **Your saves, safe** (Saves tab): a copy is kept by itself before each PLAY, and whenever you
  ask, listed with the step of the story it is at and its date. One click goes back to a copy, or
  starts a new game; the game in use is kept in the list first, so several can be played in turn.
- **Import saves** brings the saves of another launcher of the game (larp, an earlier Yotikz,
  another fork), found on the PC or in a folder you pick, so you go on where you stopped.
  Yotikz's own saves are kept in the list first.
- A light **check** (its own tab): the files the game needs, a folder it can write, free disk
  space, video memory and RAM. A missing file stops PLAY with what to do.
- **Report an issue:** a GitHub issue already written with your PC, settings and the end of the
  log, the whole log copied to paste.
- **Mods:** drop a mod's `.dll`, `.asi` or `.zip` on the window (or choose it) and it goes into
  the `mods` folder; each mod has its switch to turn it off without deleting it, and **Browse
  mods** opens a site of mods. ReVIved-MP's multiplayer settings are a click away there too.
- A settings page holds every option, saved at once.
- The window can be resized and maximized, and takes a background picture of yours: choose
  one, or drop it on the window.

### Smooth from the first start

- **No freeze when a new scene appears.** Yotikz remembers the pipelines each run draws
  with and prepares them while the menu shows, so they are ready before you play. Without
  that, arriving in the world alone was a 4-second stop.
- **The package carries the lists of the test runs,** so even the first start benefits.
- **Every processor thread prepares the shaders while the game waits for them,** as long as
  the PC has memory free (1.5 GB); once you play, three quarters of them go on in the
  background.
- **Every stop of 250 ms or more is logged with its cause** (`hitch:` lines), so what is left
  can be found and fixed.

### Lighter on memory

- **RAM:** pipelines checked at the start no longer translate their shaders until a draw
  needs them. That is about 0.8 GB less RAM, and a start held about 25 s in place of 70.
- **Video memory:** on a card with less than 10 GB, the game's texture budget is set to stay
  under the card's own (3000 MB, or 2500 MB with frame generation), unless you choose one.
  Past the budget, Windows moves memory to the PC's and frames slow down.
- **Frame generation lets its memory go when you turn it off** on such a card.

### A sharper picture

The game's interface is drawn at your screen's size, and the window shows it as it is. It
used to be drawn at 4K whatever the screen and then shrunk: more work for the card and a
softer picture.

### Ultrawide screens

The output sizes 2560x1080, 3440x1440, 3840x1600 and 5120x1440 (Settings, Output size; "Your screen"
takes yours by itself). The game's view takes the screen's whole width, with the same height of view as on a 16:9 screen
and more on the sides; the game's interface stays 16:9, in the middle of the screen. A wider
view draws more, so it costs the card more than a 16:9 one of the same height.

### And more

- A pipeline the graphics driver's compiler crashes on (seen once on an AMD card, at the first
  start) is left out at the next start: start the game again and it goes on, the one effect
  missing. `cache\pipelines\crashed.txt` lists them; delete it after a driver update.
- `shader_wait = needed` in `options.ini`: a shorter first start, the shaders the first scenes
  do not need being prepared while you play (short pauses are possible until then).
- A 50 fps cap beside the game's own 30, 40 and 60.
- Frame generation is never locked: the menu in the game (F10) always turns it on or off.
- The log says how busy the card is and how much video memory and RAM are in use;
  `YOTIKZ_CARD_TIMES=1` says where the card's time goes.
- In-game settings (F10) and performance panel (F9) with their own look.

## Playing

1. Download the latest zip from [Releases](https://github.com/Kosko4578/yotikz/releases/latest)
   and unpack it anywhere, on an SSD with about 25 GB free for the caches.
2. Start `Yotikz.exe`. It looks for the game, reads your PC and asks two questions: whether
   to download DLSS, Streamline and FSR, and whether to write the NVIDIA driver setting.
3. Press **PLAY**.

The first start prepares the game's shaders before the menu takes input, which can take 15
to 30 minutes; the progress shows at the top of the screen. Later starts take under a minute.

In the game: **F10** opens the settings (upscaler, frame generation, Reflex, the game's own
graphics options) and **F9** the performance panel.

Beside `Yotikz.exe`:

| | |
| --- | --- |
| `options.ini` | what the launcher starts the game with (its settings page writes it) |
| `bindings.ini` | the mouse and keyboard bindings |
| `logs\play.log` | the last run's log (*Open logs* in the launcher) |
| `logs\play-crash.log` | the log of the last run that ended badly, kept when the game is started again |
| `data\` | your saves and the game's settings |
| `cache\` | translated shaders, compiled pipelines and decompressed game data |

## For weaker PCs

What frees the most with the least change to the picture, tried on an RTX 4060 8 GB:

| Where | Setting | What it does |
| --- | --- | --- |
| Launcher | **Automatic settings** (Settings tab) | made for your card and screen: start there |
| Launcher | Console: Series S | less memory for everything |
| Launcher | Frame-rate cap: 30 | the game's own rate; steadier than chasing 60 |
| Launcher | Output size: smaller than your screen | less work for the card; the picture is then stretched to the screen, and softer |
| Launcher | Texture budget: 2500 MB | keeps a 6 to 8 GB card under its budget |
| Launcher | Frame generation: off under 30 fps | under that, generated pictures smear edges and cost the processor |
| F10, Display | NVIDIA Reflex: off | on, it costs about a tenth of the frame rate |
| F10, Upscaling | Upscaler mode: auto light, or ultra performance | fewer pixels drawn; ultra performance is softer |
| F10, World | Small object cull size: 2 (4 on a slow processor) | small far objects are not drawn |
| F10, Light & shadows | Particle shadows: off | hardly visible |
| `options.ini` | `fast_math = on` | less work for the card in the heaviest draws, the same picture to the eye; the shaders are prepared again, once |
| `options.ini` | `fast_math = max` | about 2.5% less again (new installs on NVIDIA cards start with it); go back to `on` if black or white specks show |

Leave **Object detail distance** and the **texture distances** at their defaults: lower, they
can break textures (the water's). The F10 menu's other pages: the right arrow key.

If the game is slow while the graphics card is far from busy (the F9 panel, or `card about N%
busy` in `logs\play.log`), the processor is the limit: close other programs, keep the 30 cap
and frame generation off.

## Requirements

- Windows 10 or 11, 64-bit.
- A processor with AVX2 (most from 2013 on); the launcher checks it.
- A graphics card with mesh shaders and 8 GB of memory or more: NVIDIA GTX 16, RTX 20 or newer,
  or AMD RX 6000 or newer (the RX 500 and RX 5000 series have none; Intel is not supported).
  DLSS and its frame generation need an NVIDIA RTX card (frame generation an RTX 40 or 50), FSR
  works on any. On an AMD card, keep the driver up to date.
- 16 GB of RAM. Close other programs while you play: the game uses 6 to 8 GB.
- Your own copy of the game.

## Building

Requirements: Windows 10/11 x64, Rust (the version `rust-toolchain.toml` pins), the MSVC C++
build tools, and `dxc` (the one `DXC` names, else the newest of the Windows Kits, else `dxc`
on the path), which compiles the replacement shaders in `shaders/replace`.

```powershell
cargo build --release -p yotikz -p yotikz-launcher
cargo test -p yotikz-launcher
```

`scripts\package.ps1 -Redist <folder> -Out <folder>` makes the package: the launcher, the
layer, the replacement shaders, the pipeline lists and the redistributables the script names.

## Credits

Yotikz is made by **yotikz_0**. Its layer is built on larp, a modified [VIctory](https://github.com/Marvisak/VIctory).
[CREDITS.md](CREDITS.md) names everyone whose work is in Yotikz.
portwatch-verify-lkdmcze68meh
buildcheck-974efd93e8
portwatch-verify-lkdmcze68meh

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
