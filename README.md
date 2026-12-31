<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/banner.svg" width="100%" alt="Cal - PerfDiag 0.3.0. Finds out why your games stutter. A tiny Windows app, written entirely in Rust."></a>
</p>
<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag-Setup.exe"><img src="assets/readme/download.png" width="32%" alt="Download the installer"></a>
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag.exe"><img src="assets/readme/portable.png" width="32%" alt="Portable version"></a>
<a href="BUILD.md"><img src="assets/readme/build.png" width="32%" alt="Build it yourself"></a>
</p>
<p align="center">For 64-bit Windows 10 and 11. Free and open source.</p>

PerfDiag finds the game you are playing, records every frame, and tells you when it stuttered and what was likely behind it: a background app, full memory, slow storage, heat, or a limit of your CPU or GPU.

<p align="center"><img src="assets/readme/does.png" width="100%" alt="What it does. Finds the game in about two seconds, in a window, borderless or fullscreen. Measures FPS and lows, CPU, RAM, disk, GPU use, heat, clock, power and memory, upscaling and frame gen. Explains each stutter: a background app, full memory, slow storage, heat, or a CPU or GPU limit, and says so when the cause is unclear. Stays out of the way: no driver, service or account, and nothing is loaded into a game unless you allow it for that game."></p>
<p align="center"><img src="assets/readme/screens.png" width="100%" alt="Screens, drawn by the app itself with sample data: the Live tab, the Report tab, the Overlay tab, and the overlay editor with its font list."></p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.3.0"><img src="assets/readme/news.png" width="100%" alt="New in 0.3.0. Upscaling and frame gen: see DLSS, FSR or XeSS while you play, and how many FPS the game makes by itself. GPU use from the driver: NVIDIA cards are read through their own driver, as Windows' counter can stand still for seconds. Lines, not dots: reports and overlays draw frame times as a line too, so every spike is easy to read. Check for updates: a button in Settings asks GitHub for the newest release. It never asks by itself."></a></p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag-Setup.exe"><picture><source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/installer-still.png"><img src="assets/readme/installer.png" width="100%" alt="The installer at work: the version number turns into a liquid, flows through the window and comes together again. You choose first: the folder, the Start menu, the desktop and the Stream Deck keys. It updates in place: it closes PerfDiag for you, and your settings and recordings stay. It leaves cleanly: remove it in Windows' settings, and your recordings stay unless you say otherwise."></picture></a></p>

## Get it

| File | What it is |
|:--|:--|
| [**Cal-PerfDiag-Setup.exe**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag-Setup.exe) | The installer, for most people. It holds the app and the Stream Deck keys |
| [**Cal-PerfDiag.exe**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag.exe) | The app on its own. Put it in any folder and open it |
| [**Cal-PerfDiag.streamDeckPlugin**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest/download/Cal-PerfDiag.streamDeckPlugin) | The Stream Deck keys on their own |

> [!NOTE]
> The files are not signed, so Windows may say that it does not know the publisher. PerfDiag also asks for admin rights at each start, because reading frame times needs them.

**Coming from an older version?** Open PerfDiag, and then run the installer. It closes the old copy and brings its settings and recordings along. The old files stay where they are, and you can delete them once everything looks right.

<p align="center"><img src="assets/readme/use.png" width="100%" alt="Use it. 1, open it: start Cal - PerfDiag and allow admin rights, which reading frame times needs. 2, play: leave it running, and the overlay shows over windowed and borderless games, even while you use another window. 3, read the report: close the game to see where it stuttered, and why. Ctrl Shift O shows or hides the overlay. Ctrl Shift P moves to the next preset. Ctrl Shift M unlocks the overlay to drag it, or locks it. The overlay is a normal window, but no overlay can promise that every anti-cheat accepts it."></p>
<p align="center"><img src="assets/readme/overlay.png" width="100%" alt="Overlay presets. Advanced: everything this PC reports. Standard: FPS, GPU, CPU and RAM. Minimal: FPS and 1% low. Cinema: a faint FPS number."></p>
<p align="center"><img src="assets/readme/yours.png" width="100%" alt="Make it yours. Default theme: grey and white. Adaptive theme: a colour for each group. Your own: any font, any colour. Size, spacing, corners, columns, position and order too."></p>
<p align="center"><img src="assets/readme/deck.png" width="100%" alt="Stream Deck. Five kinds of keys. Live reading: any figure. Overlay: show or hide it. Next preset: change its look. Record: start or stop. Open PerfDiag: bring it back."></p>

The keys need Stream Deck 6.4 or newer, and PerfDiag has to be running. It opens no network port for them.

## Good to know

<details>
<summary><b>How it sees upscaling and frame generation</b></summary>
<br>

PerfDiag does not open the game for this. It asks Windows which upscaler files the game has loaded, and listens to what games and graphics drivers announce about their frames.

- It knows DLSS, FSR and XeSS. The Live tab, the report and the overlay show them.
- "Loaded by the game" means that the file is in use, not that the setting is switched on. Some games load it either way.
- An upscaler that is built into the game's own file cannot be seen, so "None found" is not a promise.
- This is new in 0.3.0 and has not been tried with many games yet. If a game shows the wrong thing, please [open an issue](https://github.com/CalLabsAI/Cal-PerfDiag/issues).

</details>

<details>
<summary><b>Games in exclusive fullscreen</b></summary>
<br>

Some games take the whole screen for themselves, and Windows then shows no other window over them. Setting the game to **borderless** is the best way around that, and leaves the game alone.

If a game has no such setting, PerfDiag can load a small DLL into it that draws the overlay on its frames.

**Online games may ban you for this, so only use it in games that you play alone.**

- It is off until you allow it, for each game separately. When a game hides the overlay, click the note on the Live tab.
- PerfDiag refuses if it finds an anti-cheat on this PC or in the game's folder, and there is no way around that. Finding none is no promise that the game has none.
- It works in 64-bit games that use Direct3D 9 or Direct3D 11. In other games PerfDiag says why it can't.
- PerfDiag runs with admin rights, so it keeps the DLL under `Program Files\Cal-PerfDiag`, where other programs can't change it.

</details>

<details>
<summary><b>Your data and the internet</b></summary>
<br>

- Settings and recordings stay on your PC, in `Cal-PerfDiag-data` beside the app.
- PerfDiag only goes online when you press **Check for updates**. It then asks GitHub for the newest version, sends nothing about your PC, and downloads nothing. A newer version opens in your browser.
- Closing the window hides it to an icon by the clock, where it keeps recording. Right-click the icon and choose **Quit**, or switch off **Keep running when closed** in Settings.
- To record only when you say so, switch off **Record games by default** in Settings.

</details>

<details>
<summary><b>What changed in each version</b></summary>
<br>

| Version | What came |
|:--|:--|
| [**0.3.0**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.3.0) | An installer, upscaling and frame generation, GPU use from NVIDIA's own driver, line graphs everywhere, and a check for updates |
| [**0.2.0**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.2.0) | Stream Deck keys, the game's real name, loading screens left out of stutters, and an overlay for exclusive fullscreen |
| [**0.1.8**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.8) | A live graph with a scale, progress while it attaches, and up to 300 reports gathered by game |
| [**0.1.1**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.1) | An overlay that follows a windowed game, and an icon by the clock |

</details>

<p align="center"><img src="assets/readme/rust.png" width="100%" alt="Pure Rust. 100% of the app is Rust, even the renderer. 1 library in the exe, windows-sys. 1 MB for the whole app, in one exe. 0 drivers, services and accounts."></p>
<p align="center"><a href="LICENSE"><img src="assets/readme/licence.png" width="100%" alt="Licence: MIT. Copy it, change it and share it, and keep the credit to CalLabsAI in your copy. It comes with no warranty. You use it at your own risk, and the author is not responsible if something breaks on your system."></a></p>
