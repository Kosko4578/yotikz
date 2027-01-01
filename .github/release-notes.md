<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**v4.6.2: cleaner light around lamps at night, cleaner cables, a little less work for the graphics card. Everything of v4.6 is in it.**

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** open the launcher's **Update** tab and click **Update to 4.6.2**.

- From v4.2 or newer, the update goes into the same folder: nothing else to do.
- From v4.1.1 or older, the old launcher puts it into a new folder beside the old one: answer **Yes**
  when it offers to bring everything over. The earlier version is then deleted, once your saves have
  been read again in the new one. Make your desktop shortcut again, this once.

## New in v4.6.2

- **No more dark squares around lamps at night.** With the ray-traced shadows of lamps above low, blocks of the road had
  no light of a lamp at all where several lamps or headlights met, and lit places got a quarter of their light. Both are
  put right. The option is in the game's menu (F10), and low by default.
- **Cleaner overhead cables:** the game draws them wider than they are and thins them out with dots, which an upscaler
  took for detail, so they looked frayed. They have their own width now.
- **Less work for the graphics card, same picture:** about 200 of the game's programs do without steps that changed
  nothing in their results. On an RTX 4060 in town, old and new by turns within one game: 0.6 thousandths of a second a
  frame less, the mean of six starts (0.2 to 1.4). Small: expect about half a frame per second at 30.
- **AMD cards:** the ray-traced shadows of lamps stay at low, the level the console uses. Above it, the game's own programs
  are known to hang some of these cards.

The first start after this update prepares the changed programs again. The rest is kept (from v4.4 or newer).

# From v4.6.1


- **Less work for the processor with frame generation off (NVIDIA cards):** a thread of NVIDIA's library that times
  generated frames kept spinning with none to time. It took up to a whole logical processor in the menu and about 0.4 in
  town (Ryzen 5 7600X), and now next to nothing. A small help where the processor is the limit; where the graphics card
  is, expect the same frame rate. With frame generation on, nothing changes.
- **A simpler Mods tab:** the multiplayer card is gone, only mods are left.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.6

- **Finer textures:** posters, signs and other decorations at their full size, where they were at half, and more detail in
  the textures loaded around you, on vehicles and on weapons. These are settings the game keeps for the larger console.
- **Finer shadows** from the sun and from lamps.
- **Chosen for your card:** the launcher puts them in once, on cards from about an RTX 4060 up with 8 GB of memory or more.
  What you chose yourself stays. They take about 200 MB more of the card's memory, so an 8 GB card with frame generation on
  goes without them. Each one is in the game's menu (F10).

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.9

- **8 GB cards: memory goes back to the card sooner.** Scenery, shadow and reflection data lay in blocks of 64 MB, and a
  block goes back only when all of it is empty. On an RTX 5060 after 40 minutes, 570 MB stood empty in them while the
  card was over its limit. The blocks of scenery and of shadow and reflection data are now 8 MB. The picture is the same.
- **A limit on the disk:** the game data kept unpacked for faster loading stops at 20 GB. The limit was 256 GB. What you
  have stays in use.
- **The Ko-fi button is easier to see.**

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.8

- **Sharp roads when the processor is full:** the game runs its own threads two steps of priority above the normal one,
  and ours came after all of them, those of v4.5.7 for late textures too. In a busy town the processor is full, so
  roads stayed coarse. Four of our threads now bring what is late, at the game's own priority. Old and new by turns
  within one drive (RTX 4060, Ryzen 5 7600X): a texture waited a third less for its turn, 27 thousandths of a second in
  place of 41, with no change in the time of a frame that we could measure.
- **The same picture.** `logs\play.log` now also says how much the game itself writes to the disk. If roads are still
  coarse on your PC, send it to us.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.7

- **Roads and textures come sooner at speed:** Windows is slow at the way Yotikz read the game's files: on our disk,
  3,600 pieces of the usual size a second, against 6,000 read another way. Each thread that loads textures now has its
  own access to the files. On a fast drive through town (RTX 4060, Ryzen 5 7600X, NVMe disk; one drive each, not the
  same road), a texture waited half as long for its turn as with v4.5.6.
- **Late textures go first:** while you drive the processor is full, and the threads that load textures got what was
  left. Two of them now take care of what is late, at the game's own priority: no cost in frames that we could measure.
- **Support the project:** the launcher has a Ko-fi button, for those who would like to. Everything stays free.
- **The same picture.** A road can still arrive late when the disk itself slows down, which we saw at the end of one
  drive and cannot explain yet. `logs\play.log` now says what the disk was doing for the whole PC.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.6

- **A full graphics card gets its memory back:** when the card is full, Yotikz empties blocks of memory to give them
  back. New textures were put into those blocks at once, so hardly any was given back: up to 0.9 GB lay in holes,
  the card stayed past its limit, and a frame could hang there (seen in a log, RTX 4060 8 GB). They are now left
  alone until they are gone.
- **Fewer textures read twice:** for the same reason, Yotikz threw away textures still of use and read them again a
  moment later, thousands of times a minute while driving. It throws away far less now.
- **Textures come sooner while you drive:** Yotikz asks the disk for twice as many pieces at once. What they cost the
  processor stays held to as much at once as before.
- **The same picture.** Tell us with `logs\play.log` if roads still come late at speed, or if flames flicker.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.5


- **Textures keep their room on a full graphics card:** as soon as the card went a little past its limit, Yotikz cut
  the room of the game's textures by up to a third, gave it back, and cut it again, while it held more than 1 GB
  itself for later. Roads and other textures could then be coarse (seen in a log, RTX 4060 8 GB). What Yotikz only
  keeps for later now goes first, and the game's textures keep their room.
- **Memory really given back:** a full card gets whole blocks of memory back sooner, so that it spends less time past
  its limit, which costs frames.
- **Known, and not solved yet:** while driving fast, some textures can still arrive late. `logs\play.log` now says
  where the time of loading them goes.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.4

- **Long sessions stay smooth:** Yotikz keeps a list of the textures and shapes the game shows. In a long session it
  grew without end, and going through it held up a frame for some 45 thousandths of a second, again and again, after
  about 40 minutes of play (seen in a log of two hours, RTX 5060). It now goes only through what is in use, and
  old entries of the list are used again.
- **A full graphics card:** a clean-up added in v4.5.3 held up a frame for 15 to 30 thousandths of a second every few
  seconds while the card was full. It is now spread over many frames.
- **Room on the graphics card:** the game's geometry is kept apart from small, short-lived data, so that less of the
  card's memory is lost in holes between them.
- **The same picture.** The graphics driver also keeps more of the card's memory as you see more of the game. That part is
  not solved yet; `logs\play.log` now says more about it.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.3


- **Room on small graphics cards:** on cards of less than 10 GB, Yotikz kept large pieces of the card's memory
  empty, ready for later. It keeps less of it, and gives more back when the card is full.
- **Textures not made twice:** near a full card, Yotikz threw away textures it had just used and read them again a
  moment later. It now holds on to them while that takes nothing from the game, and uses a texture's place again in
  place of asking the driver for a new one.
- **The same picture.** We do not know yet how many frames it gives: on our RTX 4060, on a calm route, none that we could
  measure. It is made for long sessions in dense town on a card that fills up.
- **A log that says more:** `logs\play.log` now says how the card's memory is used, for the rest of this work.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.2


- **A crash fixed (`0x80000003`):** on a card whose memory is full, such as an 8 GB one with frame generation, Yotikz
  could lower the room of the game's textures and never raise it again. The game then found no room for what it needs,
  and stopped itself. It is now given room before that. Seen on an RTX 5060 after 8 minutes of play. The game can stop
  with the same number for other reasons: if it still does, use **Report an issue** in the launcher.
- **Safer reports:** the report says first when the graphics card stopped answering, and warns against the commands
  strangers post in replies as a "fix": they are malware, never run them.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.5.1

- **Full graphics cards:** on a card whose memory is full, such as an 8 GB one with frame generation, Yotikz gave the
  game's textures the last of it, went past the limit, cut them back and began again. Textures were read over and
  over, which keeps the processor busy. It now stops before the limit. On such a card some distant textures may be a
  little less fine than at the highest moments before; cards with room see no change. We do not know yet how many
  frames it gives.
- **Texture budget:** one set higher than the game's own no longer fills a small card from the start.
- **Shorter waits** between the threads that bring textures in.
- **Reports that help:** the launcher's report now holds what stopped the game, in place of lines that say nothing.

# From v4.5

- **Fits your processor:** on some PCs the processor holds the game back, not the graphics card. While you play in
  town, Yotikz now compares a few ways of sharing out the processor's work, for a few seconds each, and keeps
  another one only if your own frames come out faster, twice in a row. Where the graphics card is the limit, as on
  our RTX 4060, nothing changes. We do not know yet how much it gives on other PCs: `logs\play.log` says what was
  found, in the lines "recording threads".
- **Less housekeeping:** where the processor is the limit, Yotikz cleared away what is no longer used every few
  frames. Once a second is enough.
- **A log that says why it is slow:** every 30 seconds, `logs\play.log` now says what keeps the processor busy: the
  game's own threads, and other programs that take a good part of it. It also names the processor, a few Windows
  settings that weigh on it, and the libraries other programs put into the game (overlays). It takes about three
  thousandths of a second each time, beside the game. The log stays on your PC: nothing is sent. Look through it
  before you post it.

**Slow on your PC, though the graphics card is not at 100 %?** Play five minutes in town with this version, close the
game, and send us `logs\play.log`.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.4.3

- **Automatic settings for everyone:** players with settings from earlier versions got much better frame rates or a
  finer picture with the **Automatic settings** button, and had to find it. This update puts them in for you, once,
  picked from your graphics card and your screen. What you change after that stays.
- **What stays yours:** the frame rate, frame generation, Reflex, the upscaler, its sharpening and DLSS's model, motion
  blur, the haze's blur, the camera's focus blur, brightness and button icons. The graphics settings you had are kept
  in `data\7952987A\settings-before-automatic.ini`.

- **Sharper textures, on every card:** the game draws a smaller picture, enlarges it, and asks for finer textures to
  make up for it. Yotikz did not pass that on, so textures were read one to two steps too coarse, most of all
  away from the camera. Distance still blurred? Send us the log and a picture of the place.

Nothing is prepared again after updating from v4.4 or newer.

# From v4.4.2

- **AMD cards, the camera's focus blur:** the game's camera has a focus, like a real one, and blurs what is nearer
  or farther. A player with an RX 9060 XT saw the distance blurred all the time. That blur is now off on AMD cards.
  A new setting changes it on any card: **F10 > Display > Camera focus blur**. Distance still blurred with it off?
  Send us the log and a picture.
- **AMD cards, a freeze avoided:** changing the upscaler or its mode in the middle of the game could make the card
  stop answering some seconds later. On AMD cards, the settings that make the game rebuild its picture now wait
  for the next start; the F10 menu says so.
- **8 GB cards that other programs fill:** v4.4.1 still gave the textures too much room when other programs held
  more than about 1.3 GB. It goes by the memory that is really free now. If the game is slow, look in `logs\play.log` for
  "card memory by program": screen recording and sharing tools can hold several GB.
- **Automatic settings** keep your choice for the haze's blur and the camera's focus blur.

# From v4.4.1

- **Room for your other programs:** Windows tells a game that nearly the whole graphics card is free, and takes
  back what other programs use only once the town appears. On cards of less than 10 GB, Yotikz went by the first
  figure. A player's RTX 5060, with about 1.8 GB in use outside the game, stayed past its limit for the whole
  session, which slows the game down. Yotikz now looks at what is really in use as it starts, and begins with
  fewer textures in memory if other programs hold a lot. Distant textures can then be a little less sharp;
  they get their room back when the card has it. On a card that is free, nothing changes.
- **Nothing added while the town loads:** the room for textures used to grow just before the town arrived and
  filled the card. It now waits until the town has been there for some seconds.
- **The log says who uses the card:** `logs\play.log` now names the programs that hold 200 MB or more of the
  graphics card's memory. Look through it before you post it if you would rather not show them.

If the game is slow on an 8 GB card, close what records or shares your screen, and your browser: what they hold is
missing from the game. Still slow? Send us the log.

# From v4.4


- **Smoother in town:** about every five seconds, Yotikz made the game wait until the graphics card had
  finished everything, to clear away what was no longer used: a small jerk, again and again. It clears
  away without that wait now. The drawing also no longer waits for the threads that load textures.
- **The big jerks:** when a lot loaded at once, several threads asked the graphics driver for memory at the
  same moment and queued there, with the game behind them. One thread now gets it ready ahead of time. In
  town on our RTX 4060, frames of more than a tenth of a second came two or three times a minute with
  v4.3; a drive of five minutes had none (one drive each, the first minute in town left out). There can
  still be a short freeze as the town appears, and smaller jerks where a lot loads.
- **Less of your PC's memory:** the code of shaders not in use is read from the disk when needed, not held.
  On our 16 GB PC, 0.7 to 0.9 GB more stays free in town.
- **Calmer reflections on rough ground:** they now blend twice as many rays, against the small bright
  squares they could leave in places.
- **More frames on NVIDIA cards:** the shaders that shape cars, people, cables and shadows were rewritten
  for these cards, to draw the same thing in less time. In town on our RTX 4060, old and new by turns
  within one run: 1.1 to 1.8 ms less a frame, one to two frames a second.
- **Light that lets go:** at night, the glow of a street lamp, or a shadow, stayed on a character's
  clothes for some seconds after they had walked away. The game's soft light now forgets sooner on
  what moves; what stands still keeps its calm.
- **AMD cards put right:**
  - **The fog is back.** Since v4.2, four shaders were left out on AMD cards, two of them the game's
    fog. That was our mistake.
  - **Back to the shaders AMD players used up to v4.1.** v4.2 had moved AMD cards to a form of their
    own, with which one player's card stopped answering after half a minute in town. We do not know
    yet that this was the cause; the earlier form is the one that was played with the longest.
    `amd_compatibility = off` in `options.ini` has the other.
  - **A sharper picture and the finer options:** FSR is given more to work with where the card has the
    speed for it (an RX 9060 XT on a 1440p screen draws 1485x835, not 1120x624), and AMD cards now get
    the reflections, textures and car detail the others have. It costs a little of the frame rate.
  - Your settings change by themselves at the first start, once. Yours are kept beside them, in
    `settings-before-automatic.ini`.
  - Tell us how it runs on yours, with its card's name.
- **A word before heavy settings:** when the console, the picture's size or the upscaler's mode ask far too
  much of your PC, the launcher says so before the game starts, with about how many frames a second to
  expect, and offers the automatic settings. Say No and it does not ask about these again.
- **Updates announced:** the launcher used to look for a new version only as it opened. It now looks every
  ten minutes while it is open, says when one is out, and a click on the message leads to it. Never while
  you play: the game keeps the PC for itself, and the launcher looks once it has ended.

On an NVIDIA card, only the rewritten shaders are prepared after updating from v2.14 or later. **On an AMD
card, all of them are prepared again, once** (15 to 30 minutes).

# From v4.3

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
  little sooner, but in this game the graphics card then waits between two frames (compared by turns in one
  run, in town, on our RTX 4060). It is off now unless you turn it on (F10, NVIDIA Reflex); if you had
  chosen it yourself, it stays. DLSS frame generation needs it, and still turns it on.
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
  the list first, and the choices made in the game's own menus stay. Thank you to **Quaii** for the
  idea of the Saves tab (#18).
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
