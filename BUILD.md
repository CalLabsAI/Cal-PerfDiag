# Build and test

You need Rust on Windows. Build files go in `%LOCALAPPDATA%\cal-build`.

| Command | Does |
|:--|:--|
| `.\build.ps1` | Builds `dist\Cal-PerfDiag.exe` |
| `.\build.ps1 test` | Runs the tests |
| `.\build.ps1 test readme -- --ignored` | Draws the pictures in the README again. Do this after a change to the look or the version, and check the version and figures in the README text too. |
| `.\build.ps1 test shots -- --ignored` | Saves pictures of every screen to `shots` |
| `.\build.ps1 test probe -- --ignored --nocapture` | Prints what this PC reports |
| `.\build.ps1 build --example fake_game` | Makes a stand-in game with known stutters |

## Good to know

- To look at old reports without admin rights, run `Cal-PerfDiag.exe --view`.
- Settings, sessions and exports are kept in `Cal-PerfDiag-data` beside the exe. Deleting that folder removes all of them.
- The code is under the MIT licence, in `LICENSE`. The two built-in fonts are not part of it: they have their own licences, in `assets`.
