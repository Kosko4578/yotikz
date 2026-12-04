<!-- Thank you for the pull request. Use "Fixes #N" for a complete fix or "Refs #N" for a partial change. -->

## What it changes

<!-- What was wrong, and what this does about it. -->

## How it was tested

- Tested revision:
- Commands and results:
- In the game, when relevant: graphics card and its video memory, RAM, CPU, settings preset
  (MEDIUM, HIGH or your own), DLSS, frame generation.
- Before and after, when relevant: the same scene, settings and hardware.
- Not tested:

## Average PCs

<!-- Yotikz is made for 8 GB graphics cards and 16 GB of RAM. Does this change the video
memory, RAM or CPU time used? By how much? Write "no change" if it does not. -->

## Checklist

- [ ] One change, on a branch from the latest `main`.
- [ ] Nothing from any game in the diff (`cargo xtask policy` passes, see `docs/asset-policy.md`).
- [ ] `cargo build --release -p yotikz -p lanceur` passes.
- [ ] New or changed switches are described in `docs/reference.md`.
- [ ] I searched the open pull requests for the same problem and files. Related: <!-- #N or "none found" -->
