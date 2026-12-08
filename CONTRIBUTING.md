# Contributing to Yotikz

Thank you for helping. Yotikz is made for average PCs (8 GB graphics cards, 16 GB of RAM,
6-core CPUs), so tests and measurements from such PCs are worth as much as code.

## Ways to help

| You want to | Go to |
| --- | --- |
| Report a crash, a graphics fault or a slow scene | [Issues](https://github.com/Kosko4578/yotikz/issues/new/choose): pick the template that fits |
| Suggest an improvement | [Discussions, *Ideas*](https://github.com/Kosko4578/yotikz/discussions/categories/ideas) |
| Say how a release runs on your PC | [Discussions, *Build feedback*](https://github.com/Kosko4578/yotikz/discussions/categories/build-feedback) |
| Change the code or the documentation | A pull request (below) |

## Never post

- **Anything from the game:** no files, code, shader dumps or disassembly.
- **Gameplay or cutscene videos.**
- **Where to get games:** don't ask for or share links or sources.
- **Private information:** check logs for your Windows user name and PC name.

## Reporting a problem

1. Try the latest release.
2. Search the open and closed issues. If yours is there, add your log and hardware to it.
3. Otherwise open one issue per problem with the template that fits, and attach
   `logs\play.log` from the Yotikz folder (*Open logs* in the app), with your graphics card
   and its video memory, your RAM, your CPU and the release.

## Sending a pull request

1. Make one change per pull request, on a branch from the latest `main`.
2. Say what you tested and what you didn't. For speed claims, give before and after numbers
   from the same scene, settings and hardware.
3. **Keep average PCs in mind.** A change that helps a 16 GB card must not make an 8 GB card
   or a 16 GB-RAM PC worse; if it costs video memory, RAM or CPU time, say how much.
4. Run the checks before you push:

   ```powershell
   cargo build --release -p yotikz -p yotikz-launcher
   cargo test -p yotikz-launcher
   ```

The `check` job of the `CI` workflow builds every pull request on Windows.

## Licence

By sending a contribution you agree that it is published under the project's licence, the
GNU General Public License, version 3 or later ([LICENSE](LICENSE)).
