<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/banner.png" width="100%" alt="Cal - PerfDiag 0.2.0. A tiny Windows app, written entirely in Rust. Finds your game, records how it runs and explains its stutters."></a>
</p>
<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/download.png" width="32%" alt="Download"></a>
<a href="BUILD.md"><img src="assets/readme/build.png" width="32%" alt="Build"></a>
</p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.2.0"><img src="assets/readme/news.png" width="100%" alt="New in 0.2.0. On your Stream Deck: live figures on the keys, and keys for the overlay, the next preset, recording and the window. The game's real name: it comes from Steam, Epic, GOG, Xbox or EA first, so a short file name becomes the full title. Loading is not a stutter: loading screens are found and left out of stutters, average FPS and lows. Exclusive fullscreen: if you allow it for a game, the overlay is drawn inside it. Online games may ban you for that."></a></p>

| | In 0.1.8 | In 0.2.0 |
|:--|:--|:--|
| **Overlay when you click another window** | Went away | Stays with the game, and goes away when the game is minimised |
| **Game's name** | Its window title or file name | The launcher's own name first, then the best of its other names |
| **Loading screens** | Counted as stutters | Left out, and the report says how long they took |
| **Exclusive fullscreen** | A note that the overlay is hidden | The note, and a way to draw inside the game |
| **Stream Deck** | No | A plugin with five kinds of keys |

### Stream Deck

Download `Cal-PerfDiag.streamDeckPlugin` from the [latest release](https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest) and double-click it. Then drag its keys to your Stream Deck: **Live reading**, **Overlay**, **Next preset**, **Record** and **Open PerfDiag**. It needs Stream Deck 6.4 or newer, and PerfDiag has to be running. PerfDiag opens no network port for it.

### Exclusive fullscreen

Some games take the whole screen for themselves, and Windows then shows no other window over them. Setting the game to **borderless** is the best way around that, and leaves the game alone.

If a game has no such setting, PerfDiag can load a small DLL into it that draws the overlay on its frames. **Online games may ban you for this, so only use it in games that you play alone.**

- It is off until you allow it, for each game separately. When a game hides the overlay, click the note on the Live tab.
- PerfDiag refuses if it finds an anti-cheat on this PC or in the game's folder, and there is no way around that. Finding none is no promise that the game has none.
- It works in 64-bit games that use Direct3D 9 or Direct3D 11. In other games PerfDiag says why it can't.
- PerfDiag runs with admin rights, so it keeps the DLL in `Program Files\Cal-PerfDiag`, where other programs can't change it. You can delete that folder when no game is using it.

### Good to know

- **Updating:** right-click the icon by the clock and choose **Quit**, then put the new exe in place of the old one. While the old one still runs, opening the new one only brings the old one back. Settings and recordings are in `Cal-PerfDiag-data` beside it, and carry over.
- **Older reports** keep the name they were saved with, so a game with a better name now starts a new group. Loading is left out of them too.
- **Exported frames** have a new column, `loading`, which is 1 while the game was loading.

<details>
<summary><b>What came in 0.1.8</b></summary>

| | In 0.1.1 | In 0.1.8 |
|:--|:--|:--|
| **Live graph** | Dots, in steps of 6 ms, twice a second | A line with a scale in ms, ten times a second |
| **While it finds your game** | "Waiting for a game" until it was ready | "Attaching to" your game, with its progress |
| **Past reports** | One flat menu of the latest 14 | Up to 300, gathered by game and folded away |
| **Record button** | A plain outline | Filled: white to start, coral to stop |
| **Overlay lettering** | Dots in three of the four presets | Cal Plain in all four, easier to read at a glance |

- **Record only when you say so:** switch off **Record games by default** in Settings. PerfDiag still measures your game, and records when you press **Start recording**.
- **Prefer the dots?** Pick **Cal Dots** under **Edit font, colours and layout** on the Overlay tab.

</details>

<details>
<summary><b>What came in 0.1.1</b></summary>

- The overlay sits inside the window of a windowed game, and follows it when you move it.
- Closing PerfDiag hides it to an icon by the clock, where it keeps recording. Click the icon to bring it back, or right-click it and choose **Quit**. To make closing end the app, switch off **Keep running when closed** in Settings.

</details>

<p align="center"><img src="assets/readme/does.png" width="100%" alt="What it does. Finds the game in about two seconds, in a window, borderless or fullscreen. Measures FPS, 1% and 0.1% lows, CPU, RAM, disk, and GPU use, heat, clock, power and memory. Explains each stutter: a background app, full memory, slow storage, heat, or a CPU or GPU limit, and says so when the cause is unclear. Stays out of the way: no installer, driver or account, and nothing is loaded into a game unless you allow it for that game."></p>
<p align="center"><img src="assets/readme/screens.png" width="100%" alt="Screens, drawn by the app itself with sample data: the Live tab, the Report tab, the Overlay tab, and the overlay editor with its font list."></p>
<p align="center"><img src="assets/readme/overlay.png" width="100%" alt="Overlay presets. Advanced: everything this PC reports. Standard: FPS, GPU, CPU and RAM. Minimal: FPS and 1% low. Cinema: a faint FPS number."></p>
<p align="center"><img src="assets/readme/yours.png" width="100%" alt="Make it yours. Default theme: grey and white. Adaptive theme: a colour for each group. Your own: any font, any colour. Size, spacing, corners, columns, position and order too."></p>
<p align="center"><img src="assets/readme/use.png" width="100%" alt="Use it. 1, open it: run Cal-PerfDiag.exe and allow admin rights, which reading frame times needs. 2, play: leave it running, and the overlay shows over windowed and borderless games, even while you use another window. 3, read the report: close the game to see where it stuttered, and why. Ctrl Shift O shows or hides the overlay. Ctrl Shift P moves to the next preset. Ctrl Shift M unlocks the overlay to drag it, or locks it. The overlay is a normal window, but no overlay can promise that every anti-cheat accepts it."></p>
<p align="center"><img src="assets/readme/rust.png" width="100%" alt="Pure Rust. 100% of the app is Rust, even the renderer. 1 library in the exe, windows-sys. 962 KB for one portable exe. About 7 MB of RAM and 0% of the CPU while it waits for a game."></p>
<p align="center"><a href="LICENSE"><img src="assets/readme/licence.png" width="100%" alt="Licence: MIT. Copy it, change it and share it, and keep the credit to CalLabsAI in your copy. It comes with no warranty. You use it at your own risk, and the author is not responsible if something breaks on your system."></a></p>
