# Security

Yotikz runs a game's own program and reads files you give it, so a fault in it can matter
beyond a crash.

## Reporting a problem

**Do not open a public issue for a security problem.** Use GitHub's private reporting
instead: the *Security* tab of the repository, then *Report a vulnerability*
(https://github.com/Kosko4578/yotikz/security/advisories/new). Say what the problem is, how to
reproduce it, and which release or commit you used. You will get an answer as soon as a
maintainer can look at it; please give us time to fix it before telling others.

## What counts

- Code that a crafted file (a settings file, a cache file, a downloaded file) could make
  Yotikz run.
- Downloads that are not checked: Yotikz fetches NVIDIA's and AMD's files from their own
  GitHub and checks them before use; a way around that check is a security problem.
- Anything that sends data from your PC without saying so. Yotikz only asks GitHub for the
  newest release's name (`YOTIKZ_UPDATE_CHECK=0` turns that off) and blocks the game's own
  network access.

Crashes and wrong pictures are ordinary bugs: report them in the issues.

## Supported versions

Only the newest release gets fixes.
