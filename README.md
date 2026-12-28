<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/banner.png" width="100%" alt="Cal - PerfDiag 0.1.1. A tiny Windows app, written entirely in Rust. Finds your game, records how it runs and explains its stutters."></a>
</p>
<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest"><img src="assets/readme/download.png" width="32%" alt="Download"></a>
<a href="BUILD.md"><img src="assets/readme/build.png" width="32%" alt="Build"></a>
<a href="DESIGN.md"><img src="assets/readme/design.png" width="32%" alt="Design"></a>
</p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.1"><img src="assets/readme/news.png" width="100%" alt="New in 0.1.1. Made for windowed games: the overlay now sits inside the game's window, and follows when you move it. Close it, and it keeps going: it waits by the clock, ready for your next game, and one switch in Settings turns this off."></a></p>

| | In 0.1.0 | In 0.1.1 |
|:--|:--|:--|
| **Overlay on a windowed game** | Placed against the edges of the screen | Placed inside the game's window, below its title bar |
| **Moving the game's window** | The overlay stayed behind | The overlay follows within a quarter of a second |
| **Closing PerfDiag** | Ended the app | Hides it to an icon by the clock, where it keeps recording |

- **Bring it back:** click the icon, or start PerfDiag again.
- **End it:** right-click the icon and choose **Quit**.
- **Prefer the old way?** Switch off **Keep running when closed** in Settings, and closing the window ends the app.
- **Updating:** quit the old version, then put the new exe in its place. Settings and recordings are in `Cal-PerfDiag-data` beside it, and carry over.

<p align="center"><img src="assets/readme/does.png" width="100%" alt="What it does. Finds the game in about two seconds, in a window, borderless or fullscreen. Measures FPS, 1% and 0.1% lows, CPU, RAM, disk, and GPU use, heat, clock, power and memory. Explains each stutter: a background app, full memory, slow storage, heat, or a CPU or GPU limit, and says so when the cause is unclear. Stays out of the way: no installer, driver or account, nothing is injected into the game, and when you close it, it waits by the clock."></p>
<p align="center"><img src="assets/readme/screens.png" width="100%" alt="Screens, drawn by the app itself with sample data: the Live tab, the Report tab, the Overlay tab, and the overlay editor with its font list."></p>
<p align="center"><img src="assets/readme/overlay.png" width="100%" alt="Overlay presets. Advanced: everything this PC reports. Standard: FPS, GPU, CPU and RAM. Minimal: FPS and 1% low. Cinema: a faint FPS number."></p>
<p align="center"><img src="assets/readme/yours.png" width="100%" alt="Make it yours. Default theme: grey and white. Adaptive theme: a colour for each group. Your own: any font, any colour. Size, spacing, corners, columns, position and order too."></p>
<p align="center"><img src="assets/readme/use.png" width="100%" alt="Use it. 1, open it: run Cal-PerfDiag.exe and allow admin rights, which reading frame times needs. 2, play: leave it running, and the overlay shows over windowed and borderless games. 3, read the report: close the game to see where it stuttered, and why. Ctrl Shift O shows or hides the overlay. Ctrl Shift P moves to the next preset. Ctrl Shift M unlocks the overlay to drag it, or locks it. The overlay is a normal window, but no overlay can promise that every anti-cheat accepts it."></p>
<p align="center"><img src="assets/readme/rust.png" width="100%" alt="Pure Rust. 100% of the app is Rust, even the renderer. 1 library in the exe, windows-sys. 738 KB for one portable exe. Under 7 MB of RAM and 0.2% of the CPU while it records."></p>
<p align="center"><a href="LICENSE"><img src="assets/readme/licence.png" width="100%" alt="Licence: MIT. Copy it, change it and share it, and keep the credit to CalLabsAI in your copy. It comes with no warranty. You use it at your own risk, and the author is not responsible if something breaks on your system."></a></p>
