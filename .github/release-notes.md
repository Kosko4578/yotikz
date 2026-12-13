<p align="center"><img src="https://raw.githubusercontent.com/Kosko4578/yotikz/main/.github/logo.png" alt="Yotikz" width="110"></p>

**Download** `yotikz-<version>-windows-x64.zip`, unpack it anywhere, start `Yotikz.exe` and
press PLAY. You need your own copy of the game. The first start prepares the game's shaders
(15 to 30 minutes, the progress at the top of the screen); later starts take under a minute.

**Updating:** unpack the new version into a new folder and start it: it finds your earlier
Yotikz and offers to bring everything over (options, saves, settings, downloads and caches).
Copying the new files over the old ones works too. **This update prepares the shaders again,
once** (the shader translation changed): plan 15 to 30 minutes at its first start.

**Version numbers:** releases are now numbered. This one is **v2.5**; the earlier ones are
v1.0 (2026-12-04), v2.0 (2026-12-08, the first on the new base), v2.1, v2.2, v2.3 and v2.4
(2026-12-11).

## At a glance

| | |
| --- | --- |
| 🏙️ **More fps in town** | about 26 fps on average in the city on the test PC (RTX 4060, Ryzen 5 7600X), up from 18 to 21 |
| 🧠 **For weaker processors** | locks split, copies on a thread of their own, loading kept out of the game's way |
| 📉 **Fewer drops while the city loads** | texture and geometry loading runs below the game's own threads |
| 🟦 **No more blocky shadows** | the sun's shadows, and shadows, muzzle flashes and textures on later starts |
| 🔴 **AMD graphics cards** | no more mostly black picture, and a shader crash fixed |
| ⚡ **`fast_math = max`** | a new step for the graphics card: about 2.5% less of its work in town |
| 🎥 **The camera turns freely** | the game's limit on how far the camera turns in a frame is lifted |

## Weaker processors

Most of this version is work on the processor's side, measured frame by frame in the city,
where the game asks the most of it.

- **Fewer waits between the game's recording threads.** The view heap's lock is split into 512
  parts, two other shared sets became lock-free bits, and the pass over the heap's buffer views
  is spread over up to four threads. On the test PC the city went from 18-21 fps to about 26.
- **The copy queue on a thread of its own.** Every copy a frame needs goes to its own thread as
  soon as its bytes are ready, while the frame is still being made, instead of all of it at the
  moment the game submits. The game's submitting thread spends 5 to 7 ms a frame there, where it
  spent 9 to 14.
- **Loading out of the game's way.** The threads that read, unpack and lay out textures and
  geometry now run below the game's own threads, and half as many of them work at once (one for
  every two processor threads, at least four). When the city loads in bursts, the game's own
  threads keep their place: on the test PC the worst moments went from about 17 to about 20 fps.
  Reads no longer queue behind one another on the same file, and unpacking is faster (libdeflate).
- **Textures made off the submitting thread.** A streamed texture's memory is made by the thread
  that just read it, not by the game's submitting thread.
- **The driver's background shader threads stay on one core** when Windows does not let them be
  turned off, so they do not take the game's cores.
- **Smaller costs:** a faster memory allocator (mimalloc), the audio decoder in Windows' Pro
  Audio class, Windows' efficiency mode (EcoQoS) turned off for the game, frame pacing that ends
  on time, and builds made for current processors (see Requirements in the README: AVX2).

## Graphics card

- **Fewer instructions in the heaviest shaders.** The translation reads several words of a buffer
  at once where it read one at a time: the city's heaviest mesh shaders are about 12% shorter.
  This is why the shaders are prepared again.
- **`fast_math = max`** in `options.ini`: on top of `on`, the card's plain product in every
  multiply. Measured in town: about 0.85 ms less work for the card a frame (2.5%). Where the game
  multiplies zero by an infinity, a pixel can turn black or white: go back to `on` if you see such
  specks. Like any change of `fast_math`, it prepares the shaders again once.
- **Texture copies without needless waits:** streamed textures' copies move to their copy state
  in one step where nothing is both read and written.
- Ray queries skip what the game never uses, and the ray-tracing counters are left out of normal
  builds.

## Picture fixes

- **Blocky shadows on later starts, fixed.** On NVIDIA cards, a pipeline kept from an earlier
  start could find its built-in samplers in other places, which made shadows blocky, a muzzle
  flash square and textures wrong for the first seconds. Yotikz now puts them in the same places
  at every start. The package carries the list of the game's samplers, so this costs no second
  preparation of the shaders.
- **Blocky sun shadows, fixed.** The sun's shadow shader read its tile lists as decimals where
  they hold whole numbers.
- **The camera turns as far as you push it** in a frame: the game's turn limit is lifted
  (`YOTIKZ_TURN_LIMIT=1` keeps it).

## AMD graphics cards

- **No more mostly black picture.** The layer made its view heap as large as the AMD driver
  allowed (over two million views), and the card drew mostly black. It now takes the size the
  card itself reports. NVIDIA cards keep exactly the heap they had.
- **A crash in AMD's shader compiler, fixed:** size queries get a handle of their own.
- The copy queue's waits are made the cautious way on cards other than NVIDIA's, where the faster
  way was not measured.
- Still from v2.4: shaders made the way NVIDIA's take them, and a driver crash while they are
  prepared restarts the game where it stopped.

## Memory

- On cards under 10 GB, the memory the game shares between short-lived textures is kept resident
  at high priority, so Windows does not move it out in the middle of a frame.

## For testers

All of these are environment variables; none is needed to play.

| Variable | What it does |
| --- | --- |
| `YOTIKZ_DSTORAGE_PRIORITY` | the loading threads' priority: `0` the game's own, `lowest` lower still |
| `YOTIKZ_DSTORAGE_WORKERS` | how many loading threads (default: half the processor's threads, at least 4) |
| `YOTIKZ_COPY_WORKER` | `0`: the copy queue's work back on the submitting thread; `attente`: the cautious waits |
| `YOTIKZ_COPY_STREAM` | `0`: copies wait for the submission instead of going as soon as they are ready |
| `YOTIKZ_LATE_PRIORITY` | `0`: the layer's relay threads at normal priority |
| `YOTIKZ_VIEW_HEAP` | a cap on the view heap's size |
| `YOTIKZ_SAMPLER_ORDER` | `0`: samplers left where the driver puts them |
| `YOTIKZ_SAMPLE` | a file: the layer's own sampling profiler writes the busiest functions there |
| `YOTIKZ_INPUT_SCRIPT` | a file of timed pad steps, for repeatable runs nobody plays |

The log now names the loading threads' count and priority, the view heap's size against the
card's reported maximum, and how many calls the copies took.

See the README for everything, and CREDITS.md for everyone whose work is in Yotikz.
