# Profile-guided optimisation

The release builds the layer guided by `yotikz.profdata` here, when it is there
(`.github/workflows/release.yml`): the compiler lays out and inlines the code the way a run in
town used it, which matters most where the processor limits the frame (the recording threads'
per-draw work). The idea is Kelvaroq's (GPL-3.0), whose release is built so; the steps are ours.

## Recording the profile

1. Build the recording layer, with the release's target and the `pgo` feature (it writes the
   profile as the title ends, since the process is ended without its exit handlers):

   ```bash
   RUSTFLAGS="-C target-cpu=x86-64-v3 -Cprofile-generate=<folder>" \
     cargo build --release -p yotikz --features pgo --target-dir target-pgo
   ```

2. Put `target-pgo/release/yotikz.exe` in a whole install's `bin\` as `yotikz-pgo.exe` and play
   it about five minutes in town (it runs somewhat slower: it counts), then close the game.
   The run writes `.profraw` files into `<folder>`.

3. Merge them with the LLVM of the pinned toolchain (`rustup component add llvm-tools`):

   ```bash
   llvm-profdata merge -o pgo/yotikz.profdata <folder>/*.profraw
   ```

A function changed since the profile was recorded is built without its data, as without a
profile; record it again after large changes to the per-draw path.
