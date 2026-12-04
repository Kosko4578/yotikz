# Contributing to Yotikz

Thank you for helping. Yotikz is made for average PCs (8 GB graphics cards, 16 GB of RAM,
6-core CPUs), so tests and measurements from such PCs are worth as much as code.

**Using a coding agent?** It must follow [AGENTS.md](AGENTS.md). You are responsible for
what it posts: read the change and the description before they go up.

## Ways to help

| You want to | Go to |
| --- | --- |
| Report a crash, a graphics fault or a slow scene | [Issues](https://github.com/Kosko4578/yotikz/issues/new/choose): pick the template that fits |
| Suggest an improvement | [Discussions, *Ideas*](https://github.com/Kosko4578/yotikz/discussions/categories/ideas) |
| Say how a release runs on your PC | [Discussions, *Build feedback*](https://github.com/Kosko4578/yotikz/discussions/categories/build-feedback) |
| Ask a question | [Discussions, *Q&A*](https://github.com/Kosko4578/yotikz/discussions/categories/q-a) |
| Test someone's change | Open pull requests: build the branch, post what you saw |
| Change the code or the documentation | A pull request (below) |

## Never post

- **Anything from the game:** no files, code, shader dumps or disassembly
  ([docs/asset-policy.md](docs/asset-policy.md)). Screenshots must not be committed.
- **Gameplay or cutscene videos:** don't attach them to issues, pull requests or
  discussions.
- **Screenshots:** describe the problem in words and attach the log first. Add a screenshot
  only when the fault is visual and hard to describe (corruption, wrong colours, missing
  surfaces), cropped to the fault, with the time it happened so it can be matched to the log.
- **Where to get games:** don't ask for or share links or sources.
- **Private information:** check logs for your Windows user name and PC name.

## Reporting a problem

1. Read [docs/troubleshooting.md](docs/troubleshooting.md), then try the latest release.
2. Search the open and closed issues. If yours is there, add your logs and hardware to it
   instead of opening another.
3. Otherwise, open one issue per problem with the template that fits, and attach both logs
   (`%LOCALAPPDATA%\yotikz\logs\`: the newest `yotikz-play-*.log`, and `lanceur.log`), your
   graphics card and its video memory, your RAM, your CPU and the release.

## Sending a pull request

1. Search the open pull requests for the same problem and the same files. If one already
   covers it, **test that one and post your results there**.
2. Say on the issue that you are working on it, or open a draft pull request early, so that
   two people do not do the same work.
3. Make one change per pull request, on a branch from the latest `main`.
4. Fill in the template. If it fixes an issue, write `Fixes #123`.
5. Say what you tested and what you didn't. For speed claims, give before and after
   numbers from the same scene, settings and hardware, and say what the PC is.
6. **Keep average PCs in mind.** A change that helps a 16 GB card must not make an 8 GB card
   or a 16 GB-RAM PC worse; if it costs video memory, RAM or CPU time, say how much.
7. Run the checks before you push:

   ```powershell
   cargo build --release -p yotikz -p lanceur
   cargo test -p lanceur -p yotikz-core
   cargo xtask policy
   ```

8. Before opening another, update or close any of yours that conflict with `main`.

The `check` job of the `CI` workflow builds every pull request on Windows; a pull request
is merged only once it passes.

## Settings and switches

Switches are environment-style names (`YOTIKZ_...`) read from
`%LOCALAPPDATA%\yotikz\yotikz-settings.txt` or `yotikz play --set NAME=VALUE`. Variables
set in a terminal are cleared by `yotikz play`. A new switch goes into
[docs/reference.md](docs/reference.md) with what it does, its default and what it costs.

## Licence

By sending a contribution you agree that it is published under the project's licence, the
GNU General Public License, version 3 or later ([LICENSE](LICENSE)).
