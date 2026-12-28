<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/banner.png" width="100%" alt="Cal - PerfDiag 0.1.8. A tiny Windows app, written entirely in Rust. Finds your game, records how it runs and explains its stutters."></a>
</p>
<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/download.png" width="32%" alt="Download"></a>
<a href="BUILD.md"><img src="assets/readme/build.png" width="32%" alt="Build"></a>
<a href="DESIGN.md"><img src="assets/readme/design.png" width="32%" alt="Design"></a>
</p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.8"><img src="assets/readme/news.png" width="100%" alt="New in 0.1.8. A graph you can read: live frame times are a line now, with ten points a second and a scale in milliseconds. See it attach: the Live tab names the game it is attaching to and shows how far it is. Reports, folded by game: open a game to see its five newest reports, then the older ones. Record your way: choose in Settings if games are recorded by default, and the button is filled, so you can't miss it."></a></p>

| | In 0.1.1 | In 0.1.8 |
|:--|:--|:--|
| **Live graph** | Dots, in steps of 6 ms, twice a second | A line with a scale in ms, ten times a second |
| **While it finds your game** | "Waiting for a game" until it was ready | "Attaching to" your game, with its progress |
| **Past reports** | One flat menu of the latest 14 | Up to 300, gathered by game and folded away |
| **Record button** | A plain outline | Filled: white to start, coral to stop |
| **Overlay lettering** | Dots in three of the four presets | Cal Plain in all four, easier to read at a glance |

- **Record only when you say so:** switch off **Record games by default** in Settings. PerfDiag still measures your game, and records when you press **Start recording**.
- **Prefer the dots?** Pick **Cal Dots** under **Edit font, colours and layout** on the Overlay tab.
- **Updating:** right-click the icon by the clock and choose **Quit**, then put the new exe in place of the old one. Settings and recordings are in `Cal-PerfDiag-data` beside it, and carry over.

<details>
<summary><b>What came in 0.1.1</b></summary>

- The overlay sits inside the window of a windowed game, and follows it when you move it.
- Closing PerfDiag hides it to an icon by the clock, where it keeps recording. Click the icon to bring it back, or right-click it and choose **Quit**. To make closing end the app, switch off **Keep running when closed** in Settings.

</details>

<p align="center"><img src="assets/readme/does.png" width="100%" alt="What it does. Finds the game in about two seconds, in a window, borderless or fullscreen. Measures FPS, 1% and 0.1% lows, CPU, RAM, disk, and GPU use, heat, clock, power and memory. Explains each stutter: a background app, full memory, slow storage, heat, or a CPU or GPU limit, and says so when the cause is unclear. Stays out of the way: no installer, driver or account, nothing is injected into the game, and when you close it, it waits by the clock."></p>
<p align="center"><img src="assets/readme/screens.png" width="100%" alt="Screens, drawn by the app itself with sample data: the Live tab, the Report tab, the Overlay tab, and the overlay editor with its font list."></p>
<p align="center"><img src="assets/readme/overlay.png" width="100%" alt="Overlay presets. Advanced: everything this PC reports. Standard: FPS, GPU, CPU and RAM. Minimal: FPS and 1% low. Cinema: a faint FPS number."></p>
<p align="center"><img src="assets/readme/yours.png" width="100%" alt="Make it yours. Default theme: grey and white. Adaptive theme: a colour for each group. Your own: any font, any colour. Size, spacing, corners, columns, position and order too."></p>
<p align="center"><img src="assets/readme/use.png" width="100%" alt="Use it. 1, open it: run Cal-PerfDiag.exe and allow admin rights, which reading frame times needs. 2, play: leave it running, and the overlay shows over windowed and borderless games. 3, read the report: close the game to see where it stuttered, and why. Ctrl Shift O shows or hides the overlay. Ctrl Shift P moves to the next preset. Ctrl Shift M unlocks the overlay to drag it, or locks it. The overlay is a normal window, but no overlay can promise that every anti-cheat accepts it."></p>
<p align="center"><img src="assets/readme/rust.png" width="100%" alt="Pure Rust. 100% of the app is Rust, even the renderer. 1 library in the exe, windows-sys. 748 KB for one portable exe. Under 7 MB of RAM and 0.2% of the CPU while it records."></p>
<p align="center"><a href="LICENSE"><img src="assets/readme/licence.png" width="100%" alt="Licence: MIT. Copy it, change it and share it, and keep the credit to CalLabsAI in your copy. It comes with no warranty. You use it at your own risk, and the author is not responsible if something breaks on your system."></a></p>
