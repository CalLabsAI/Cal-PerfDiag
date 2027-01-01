# Build and test

You need Rust on Windows. Build files go in `%LOCALAPPDATA%\cal-build`.

| Command | Does |
|:--|:--|
| `.\build.ps1` | Builds `dist\Cal-PerfDiag.exe` |
| `.\build.ps1 streamdeck` | Builds `dist\Cal-PerfDiag.streamDeckPlugin` |
| `.\build.ps1 setup` | Builds the app and the plugin, and then `dist\Cal-PerfDiag-Setup.exe` with both in it |
| `.\build.ps1 setup trial` | Builds an installer that shows everything, but only changes `%TEMP%\Cal-PerfDiag-trial` and one key of the current user |
| `.\build.ps1 build --release --features boost-log` | Builds a test version that also writes what it saw of upscaling and frame generation to `Cal-PerfDiag-data\boost-log.txt` |
| `.\build.ps1 test --workspace` | Runs the tests of the app, the installer, the plugin and the DLL |
| `.\build.ps1 test --package perfdiag-setup speed -- --ignored --nocapture` | Prints how long one picture of the installer's animation takes |
| `.\build.ps1 test --workspace readme -- --ignored` | Draws the pictures in the README again. Do this after a change to the look or the version, and check the version and figures in the README text too. |
| `.\build.ps1 test shots -- --ignored` | Saves pictures of every screen to `shots` |
| `.\build.ps1 test probe -- --ignored --nocapture` | Prints what this PC reports |
| `.\build.ps1 test deck_icons -- --ignored` | Draws the plugin's icons again |
| `.\build.ps1 test names -- --ignored --nocapture` | Prints the names of the games on this PC, and where each came from |
| `.\build.ps1 test loading_table -- --ignored --nocapture` | Prints how well loading is told from stutters in made-up games |
| `.\build.ps1 build --example fake_game` | Makes a stand-in game with known stutters |
| `.\build.ps1 test inside_a_game -- --ignored --test-threads 1` | Draws the overlay inside the stand-in game, in ordinary windows. Build `fake_game` first. |
| `.\build.ps1 test --package perfdiag-hook shaders -- --ignored` | Compiles the DLL's shaders again |

## Good to know

- The project has four parts: the app, `setup` (the installer), `hook` (the DLL that draws inside games) and `streamdeck` (the plugin).
- `build.ps1` builds the DLL first and puts it in the exe. Plain `cargo build` works too, but then the app says that it can't draw inside games.
- Write `--package` in full. PowerShell takes `-p` for itself.
- With more than one copy of the source, give each its own `CARGO_TARGET_DIR`.
- To look at old reports without admin rights, run `Cal-PerfDiag.exe --view`.
- Settings, sessions and exports are kept in `Cal-PerfDiag-data` beside the exe. Deleting that folder removes all of them.
- The code is under the MIT licence, in `LICENSE`. The two built-in fonts are not part of it: they have their own licences, in `assets`.
