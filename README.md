<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.5.5"><img src="assets/readme/banner.svg" width="100%" alt="Cal - PerfDiag 0.5.5. Finds out why your games stutter. A tiny Windows app, written entirely in Rust."></a>
</p>
<p align="center">
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag-Setup.exe"><img src="assets/readme/download.png" width="32%" alt="Download the installer"></a>
<a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag.exe"><img src="assets/readme/portable.png" width="32%" alt="Portable version"></a>
<a href="BUILD.md"><img src="assets/readme/build.png" width="32%" alt="Build it yourself"></a>
</p>
<p align="center">For 64-bit Windows 10 and 11. Free and open source.</p>
<p align="center"><b>0.5.5 is a beta</b>, tried on fewer PCs and games so far. The steadier version is <a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.3.0">0.3.0</a>.</p>

PerfDiag finds the game you are playing, records every frame, and tells you when it stuttered and what was likely behind it: a background app, full memory, slow storage, heat, or a limit of your CPU or GPU.

<p align="center"><img src="assets/readme/does.png" width="100%" alt="What it does. Finds the game in about two seconds, in a window, borderless or fullscreen. Measures FPS and lows, CPU, RAM, disk, GPU use, heat, clock, power and memory, upscaling and frame gen. Explains each stutter: a background app, full memory, slow storage, heat, or a CPU or GPU limit, and says so when the cause is unclear. Stays out of the way: no driver, service or account, and nothing is loaded into a game unless you allow it for that game."></p>
<p align="center"><img src="assets/readme/screens.png" width="100%" alt="Screens, drawn by the app itself with sample data: the Live tab, the Report tab, the Overlay tab, and the overlay editor with its font list."></p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.5.5"><img src="assets/readme/news.png" width="100%" alt="New in 0.5.5. Simpler reports: each line gives its answer at once and opens a page with the rest. Settings to try: choose performance, quality or stability, and get a few settings to try, each with what was measured. What changed: every report is set next to your last five games of the same title. Expected FPS: see how a game will probably run on this PC, also before you have played it."></a></p>
<p align="center"><a href="https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag-Setup.exe"><picture><source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/installer-still.png"><img src="assets/readme/installer.png" width="100%" alt="The installer at work: the version number turns into a liquid, flows through the window and comes together again. You choose first: the folder, the Start menu, the desktop and the Stream Deck keys. It updates in place: it closes PerfDiag for you, and your settings and recordings stay. It leaves cleanly: remove it in Windows' settings, and your recordings stay unless you say otherwise."></picture></a></p>

## Get it

| File | What it is |
|:--|:--|
| [**Cal-PerfDiag-Setup.exe**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag-Setup.exe) | The installer, for most people. It holds the app and the Stream Deck keys |
| [**Cal-PerfDiag.exe**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag.exe) | The app on its own. Put it in any folder and open it |
| [**Cal-PerfDiag.streamDeckPlugin**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag.streamDeckPlugin) | The Stream Deck keys on their own |

> [!NOTE]
> The files are not signed, so Windows may say that it does not know the publisher. PerfDiag also asks for admin rights at each start, because reading frame times needs them.

> [!IMPORTANT]
> **Microsoft Defender may call the 0.5.5 installer a trojan.** The warning is `Trojan:Win32/Wacatac.B!ml`, and it is about `Cal-PerfDiag-Setup.exe`. We believe that it is a false positive:
>
> - `!ml` means that a machine-learning model judged how the file looks. It is not a match with a known virus. New, unsigned installers that hold another program are often flagged like this.
> - Defender found nothing in `Cal-PerfDiag.exe` or in the Stream Deck plugin, which are the two programs that the installer holds.
> - All of the code is in this repository, so you can read it and [build it yourself](BUILD.md).
>
> Please leave your antivirus on. If you see the warning, use [**Cal-PerfDiag.exe**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/download/v0.5.5/Cal-PerfDiag.exe), which is the same app without installing. The SHA-256 of the real installer is `ae232a634bc4098b38d1320da8be17df32d38c3e025af631de7fa1769ee7c568`. A file with another one is not ours.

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

- It knows DLSS, FSR 2 and 3, and XeSS, when the game keeps them in files of their own, as most do. The Live tab, the report and the overlay show them.
- It does not know FSR 1 and NVIDIA Image Scaling (NIS). Those are part of the game itself or of the graphics driver, so there is no file to see.
- Games stop frame generation while a menu is open. PerfDiag then keeps the last answer and says "paused by the game". After fifteen seconds without generated frames it says "Off", also if that menu is still open, unless Windows shows the mouse pointer there.
- "DLSS 1x" means that NVIDIA's frame generation is switched on and adds no frames. Hogwarts Legacy can do this after you switched to XeSS and back.
- Frame generation hands over its frames in bursts, and the graphics card then shows them evenly. PerfDiag judges each burst as a whole, so the gaps in between are no stutters.
- Some games load several upscalers and use one. PerfDiag then asks Windows, for a second and a half at a time, which of those files the processor is working in, and names that one. Until that is clear it says "Not sure".
- "Loaded by the game" means that the file is the only one there, not that the setting is switched on. Some games load it either way.
- An upscaler that is built into the game's own file cannot be seen, so "None found" is not a promise.
- This has not been tried with many games yet. If a game shows the wrong thing, please [open an issue](https://github.com/CalLabsAI/Cal-PerfDiag/issues).

</details>

<details>
<summary><b>Finding your way in a report</b></summary>
<br>

A report opens with the FPS and a graph of the whole game. Below it, each line gives its answer at once and opens a page with the rest:

- **Stutters**: where the game stuttered, and what was likely behind it. A click on a spike in the graph opens it too. Loading screens do not count, and neither does the start of a game that you just launched, up to the end of its first load.
- **Suggestions**: settings to try.
- **Changes**: how it ran next to your earlier games of it.
- **Errors**: what went wrong by the game's own logs.
- **Details**: CPU, GPU and memory over time.

</details>

<details>
<summary><b>What it suggests after a game</b></summary>
<br>

Open **Suggestions** in a report and choose what matters most to you: performance, quality or stability. PerfDiag then names a few settings to try, each with what it measured.

- It does not read or change the settings of a game, so it says "one step lower" and not which value to pick. Not every game has every setting.
- A game needs at least a minute of play. If nothing stood out, it says so.

</details>

<details>
<summary><b>How it compares games</b></summary>
<br>

Open **Changes** in a report to see it next to your last five games of the same title: what changed, what stayed similar, and what may be behind it if the game ran worse.

- What is usual comes from your own recordings, so it fits your PC. A figure counts as changed only when it leaves the range of those games.
- Things that changed at the same time are a hint and no proof. Another place in a game can run differently too.
- Games with less than a minute of play are left out. So are recordings that were deleted.

</details>

<details>
<summary><b>How it predicts performance</b></summary>
<br>

Open **All reports** and then **Expected FPS**, or the button on the Live tab while no game runs. Type a part of a game's name to see how it will probably run.

- For a game that you have recorded, the prediction is the middle of your last five games of it, with a range that games usually stay in. It is worked out on your PC from your own recordings.
- With one recording, or very different ones, it says that it is rough.
- Press Enter to search all games on Steam. A game that you have not recorded gets a guess: PerfDiag compares your graphics card and screen with the card that its makers recommend. That is without upscaling and frame generation, and it can be far off. Games that name no graphics card get no guess.
- New settings or a new driver can change a game more than any prediction knows.

</details>

<details>
<summary><b>How it finds errors in a game's logs</b></summary>
<br>

When a game closes, PerfDiag reads the log files that the game itself wrote while you played, and keeps up to six errors with the recording. **Errors** in a report shows them.

- It only reads, and only where games usually keep logs: the game's own folder, and the folders in your user profile that have its name. It does not open the game.
- Many games keep no log. Then it says that no error was found.
- An error in a log is often harmless. A crash, a full video memory or a lost graphics card is listed first.
- A log can hold names and paths from your PC. They stay in the recording, which never leaves it.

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
- PerfDiag only goes online when you ask it to, and sends nothing about your PC:
  - **Check for updates** asks GitHub for the newest version. It downloads nothing. A newer version opens in your browser. It does not offer betas.
  - A search for a game under **Expected FPS** sends Steam what you typed and which game you picked. Typing alone sends nothing.
- Closing the window hides it to an icon by the clock, where it keeps recording. Right-click the icon and choose **Quit**, or switch off **Keep running when closed** in Settings.
- To record only when you say so, switch off **Record games by default** in Settings.

</details>

<details>
<summary><b>What changed in each version</b></summary>
<br>

| Version | What came |
|:--|:--|
| [**0.5.5**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.5.5) | Simpler reports, settings to try, what changed since earlier games, expected FPS, errors from the game's own logs, and a closer look at upscaling and frame generation |
| [**0.3.0**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.3.0) | An installer, upscaling and frame generation, GPU use from NVIDIA's own driver, line graphs everywhere, and a check for updates |
| [**0.2.0**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.2.0) | Stream Deck keys, the game's real name, loading screens left out of stutters, and an overlay for exclusive fullscreen |
| [**0.1.8**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.8) | A live graph with a scale, progress while it attaches, and up to 300 reports gathered by game |
| [**0.1.1**](https://github.com/CalLabsAI/Cal-PerfDiag/releases/tag/v0.1.1) | An overlay that follows a windowed game, and an icon by the clock |

</details>

<p align="center"><img src="assets/readme/rust.png" width="100%" alt="Pure Rust. 100% of the app is Rust, even the renderer. 1 library in the exe, windows-sys. 1 MB for the whole app, in one exe. 0 drivers, services and accounts."></p>
<p align="center"><a href="LICENSE"><img src="assets/readme/licence.png" width="100%" alt="Licence: MIT. Copy it, change it and share it, and keep the credit to CalLabsAI in your copy. It comes with no warranty. You use it at your own risk, and the author is not responsible if something breaks on your system."></a></p>
