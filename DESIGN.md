# Cal - PerfDiag design

Design version 0.7.2, 28 December 2026. Status: approved. App version 0.1.8 has the window, the overlay, capture, recording and analysis. "Not built yet" below lists what is missing.

## What it is

One small, portable Windows program, `Cal-PerfDiag.exe`. Leave it open while you play. It finds the game, records performance, and can show an overlay. When the game closes, it explains where the game stuttered and what the likely causes were.

The version is stored in `Cargo.toml` and shown in Settings.

## Goals

- Works with fullscreen, borderless and windowed games on any Windows 10 or 11 PC.
- Needs no installer, driver, service or extra program.
- Explains stutters with evidence, and says "unclear" when the evidence is weak.
- Lets you change almost everything you see.
- Has almost no effect on the game.

## Not included

- CPU temperature. It needs a driver.
- Overclocking, fan control, FPS limiting or automatic "optimising".
- Accounts, cloud sync or telemetry.
- Anything that hides the app from anti-cheat software.

## Approaches considered

| Approach | Good | Bad | Decision |
|---|---|---|---|
| Windows frame events plus a separate overlay window | Adds nothing to the game. Fits in one exe. | Needs admin rights. The overlay may not show in exclusive fullscreen. | **Chosen** |
| Code injected into the game, as RivaTuner does | Overlay works in exclusive fullscreen. | Highest anti-cheat risk. | Rejected |
| Xbox Game Bar widget | Microsoft's own overlay system. | Must be installed as a packaged app, so it is not portable. | Rejected |

## Anti-cheat

No overlay can honestly promise that every anti-cheat will accept it. Each company decides for itself, can change its rules at any time, and rarely publishes them. The design removes the behaviours that anti-cheats look for:

- No code is injected into the game, and no graphics functions are hooked.
- The app never opens the game process or reads its memory. Process figures come from the system-wide list that Windows provides.
- No driver is used.
- No keyboard or mouse hooks, and no simulated input. Shortcuts use the normal Windows hotkey feature.
- The overlay window is only as large as the overlay itself. It does not cover the whole screen.
- The overlay is not hidden from screenshots or recordings, because hiding is typical of cheats.
- The exe keeps an honest name, icon and version. It is not packed or disguised.

Extra protection:

- The overlay starts off when Riot Vanguard or FACEIT is running. You can turn it on for each game after a clear warning.
- "Record only" mode never creates an overlay window.
- The overlay can sit on a second monitor instead of over the game.

Discord moved its overlay to the same kind of separate window, and says this avoids anti-cheat conflicts. That is good evidence, but not a guarantee for this app.

## How it works

1. **Find the game.** Look for the foreground app that draws at least 20 frames a second for 2 seconds in a window of at least 640 by 360. While it checks, the Live tab says which game it is attaching to and how far it is. Browsers, video players and common desktop apps are ignored. "Not a game" on the Live tab ignores any other app, and the Live tab says so and offers to undo it when that app is used again.
2. **Record.** Save the time of every frame. Sample system figures 4 times a second, processes twice a second, and GPU temperature, power and clock once a second.
3. **Finish.** Stop when the game closes. Leave out time spent minimised or in another window, and pauses longer than 5 seconds. Games shorter than 20 seconds are not kept.
4. **Analyse.** Find stutters, compare each with normal play, and rank the causes.
5. **Report.** Open the report for the latest game.

### Where the numbers come from

| Reading | Source |
|---|---|
| Frame times and FPS | Windows graphics events (ETW) |
| CPU, RAM, disk and process use | Windows system information |
| CPU clock speed | Windows performance counters |
| GPU use and video memory | Windows graphics statistics |
| GPU temperature, power and clock | Windows, which gets them from the installed graphics driver. No NVIDIA or AMD code is needed |

A reading that a PC does not provide shows as "not available". It is never guessed.

### What counts as a stutter

By default, a frame is a stutter when it takes at least 2.5 times the recent normal and at least 8 ms longer than it. Slow frames within a quarter of a second count as one stutter. Sensitivity can be changed, and old sessions can be analysed again with the new setting.

### Averages and lows

Average FPS is all frames divided by all play time. The 1% low is the average frame rate of the slowest 1% of frames, and the 0.1% low is the same for the slowest 0.1%.

### How causes are chosen

The app compares the second around each stutter with the smooth parts of the same session.

| Cause | Evidence needed |
|---|---|
| Background process | A process uses at least 3 times its own normal, and at least 8% of the CPU or 80 MB/s more |
| Video memory full | VRAM is nearly full and data spills into system RAM |
| RAM full | Free RAM is very low and Windows is moving memory to disk |
| CPU limit | The CPU or its busiest core is full while GPU use drops |
| GPU limit | The GPU is full and frame time rises with it |
| GPU heat | GPU temperature is high and its clock speed drops |
| CPU slowed down | CPU clock speed drops under load. The reason may be heat or a power limit |
| Slow storage | Disk wait time rises sharply |
| Unclear | None of the above |

- **Strong:** the sign appears at most of those stutters and rarely during smooth play.
- **Likely:** the sign appears often, but smooth play sometimes shows it too.
- **Unclear:** the evidence does not separate stutters from smooth play. A sign that shows up in more than a quarter of smooth play is never blamed.

These are matches in time, not proof. The report uses wording such as "lines up with".

## Screens

The app is one small window, 440 by 660 pixels at normal scaling. It can be made taller, and it remembers its position. There are four tabs. Less common options open inside the same window, with a Back button.

- **Live:** the game being attached to, then the current game, FPS, the last 30 seconds, main readings, and a filled start or stop button. The last 30 seconds are a line of frame times with a scale in milliseconds, which shows the slowest frame in each tenth of a second.
- **Report:** opens on the latest game. "All reports" at the top opens the list of past sessions. It is gathered by game, with one game open at a time and its five newest reports shown until you ask for the older ones.
- **Overlay:** on or off, a preview you can drag the overlay around in, the preset list, position, size and visibility. "Edit preset" and "New preset" open the editor.
- **Settings:** record games by default, keep running when closed, stutter sensitivity, storage, theme, shortcuts, ignored apps and settings per game.

### Report layout

1. Average FPS, with 1% low, 0.1% low and the number of stutters beside it.
2. The whole session as a dot-matrix timeline. Taller columns are slower, and stutters light up.
3. Likely causes with counts. Choosing one lights up only its stutters.
4. A short explanation of the selected stutter, with something to try.

"Details" opens the usage graphs, evidence and unusual apps. "Export" saves CSV, JSON or an image. Sessions can be compared, renamed or deleted from the session list.

## Overlay presets

| Preset | Shows | Look |
|---|---|---|
| Advanced | Every reading the PC provides | Small plain text in three columns, dark panel |
| Standard | FPS, 1% low, frame graph, GPU use and temperature, CPU, RAM | Plain text, dark panel |
| Minimal | FPS and 1% low | One short row, light panel |
| Cinema | The FPS number only | No label or panel, 18% visible, top right |

- Standard is the default.
- All four use Cal Plain. Settings from 0.1.1 and earlier move Standard, Minimal and Cinema from Cal Dots to Cal Plain once. Presets you made keep their font.
- Ctrl + Shift + P moves to the next preset while you play. The app only claims this shortcut and the move shortcut while the overlay is showing, so other programs can use them the rest of the time.
- The four built-in presets can be edited, and reset to their original.
- "New preset" starts from a copy of the current one. You can name it, change it and delete it. There is no set limit on how many you make.
- Cinema visibility can be set from 5% to 100%.
- Advanced leaves out readings that the PC does not provide.

### Preset editor

The preview stays at the top and changes as you edit. Cancel puts everything back as it was. Switching to another tab keeps the changes.

- **Moving the overlay:** drag it anywhere in the preview, or use the arrow keys. It snaps to the edges and the centre. The position menu jumps to nine set places.
- **Readings:** switch each one on or off, and drag it up or down to change its order.
- **Colours:** choose a theme (Default, which is grey and white, or Adaptive, with a colour for each group), or set frames, GPU, CPU, memory, numbers, warnings and background one by one. Each has seven quick colours and a mixer for any other colour, with sliders for hue, strength and brightness.
- **Text:** any font installed in Windows or one of the two built in, size, bold, outline, and labels on or off.
- **Layout:** 1 to 6 columns, spacing, padding, corners, background and visibility.

### Where it goes

The position is measured inside the game's picture. For a windowed game that is the window without its title bar and borders, and the overlay follows the window within a quarter of a second when it moves. If part of the window is off the screen, the overlay stays in the part you can see. For borderless and fullscreen games it is the whole screen.

### Moving it while in a game

Ctrl + Shift + M lets you drag the overlay over the game. Pressing it again locks the overlay. While unlocked, the overlay window accepts mouse clicks. The rest of the time, clicks pass through to the game. This uses normal window behaviour, with no mouse hook. Some games hold the mouse, so the preview remains the reliable way to move it.

## Customisation

| Area | Options |
|---|---|
| Overlay content | Any mix of readings, in any order, with custom labels and decimals |
| Overlay layout | Drag anywhere or pick one of nine places, exact offset, 1 to 6 columns, chosen monitor, spacing |
| Overlay style | Font, size, visibility, outline, frame graph, two themes, any colour for each group, the numbers, warnings and background |
| Overlay alerts | Change colour or appear only when a limit is passed, such as FPS under 60 |
| Profiles | One default, plus separate settings for each game |
| App window | Reorder or hide any section, choose the opening tab, keep on top |
| Appearance | Accent colour, light or dark theme, text size, reduced motion |
| Analysis | Stutter sensitivity, cause limits, sample rates |
| Shortcuts | Show overlay, change preset, move overlay, start or stop, mark a moment |

Profiles and themes can be exported and imported as files.

## Look

A small, quiet Windows utility. It keeps the graphite background of the other Cal apps, with thin dividers and the same two fonts: Tomorrow for text and Doto dot lettering for key numbers. Both fonts are built into the exe.

Controls are drawn by the app and follow the logo:

- **Sliders** are a line of dots. The handle is a small spike that moves along it.
- **Menus** are a plain line of text with a dotted arrow. A large dot marks the current choice. The position menu shows a small screen to pick a spot on.
- **Switches and checkboxes** are a small dot when off and a large dot when on.
- Every control also works with the keyboard and shows a clear focus outline.

The app window uses colour only for the selected stutter and for a recording in progress. The overlay uses whatever colours you choose.

Chosen logo: **Stutter spike**, a smooth line of dots with one tall spike. The source file is `Cal-PerfDiag.svg`.

## Portable and light

- One exe. Settings and sessions go in a `Cal-PerfDiag-data` folder beside it. If that folder cannot be written, the app asks for another place.
- Windows shows an admin prompt at each start, because reading frame events needs it. If you decline, the app still opens old reports.
- No background service, and nothing runs at startup unless you turn it on.
- Closing the window hides the app behind an icon by the clock, where it keeps recording. Click the icon or start the app again to bring the window back. Right-click the icon and choose Quit to end it. With "Keep running when closed" off in Settings, closing the window ends the app.
- The app window stops drawing when it is minimised or hidden.

Measured on 27 December 2026, at 100% scaling. The recording figures come from live runs with a DirectX 11 stand-in game at 100 FPS:

| Item | Measured | Target |
|---|---|---|
| Exe size | 706 KB | Under 1 MB |
| RAM, as Task Manager shows it | 1.8 MB while waiting for a game, 6.6 MB while recording with the overlay on | Under 10 MB while recording |
| CPU | No measurable use while waiting, about 0.2% of the total while recording with the overlay on | Under 1% of total while recording |
| One full redraw | 0.4 to 1.1 ms | Under 2 ms |
| Session size | About 2 MB an hour at 100 FPS | Under 10 MB an hour |

## Build choices

- Rust, with a small renderer of its own that draws straight to a Windows window. This replaces the first choice, egui, which draws through the graphics driver and needs far more memory.
- The only library in the exe is `windows-sys`, which holds the Windows function definitions.
- Nothing is drawn unless something changes, and the drawing buffer is freed after every redraw.
- Capture, analysis and interface are separate parts, so analysis can be tested with saved sessions.
- Frame capture runs on its own thread and never waits for the interface.

## Not built yet

- Settings for each game.
- Export as JSON or an image. CSV works.
- Renaming, comparing and deleting sessions from the list. The list shows the latest 300.
- Custom stutter limits, custom labels, overlay alerts, and exporting or importing profiles.
- A fallback when the app's folder cannot be written. The app says so in Settings and does not record.

## How it will be checked

- Automatic tests for stutter detection and every cause, using made-up sessions with known answers. These include sessions with no clear cause.
- Frame results compared with Intel PresentMon on the same run.
- Real runs in fullscreen, borderless and windowed modes.
- Measured FPS impact with recording and the overlay on and off.
- Done: two live runs with `examples/fake_game.rs`, which stutters at known times. Every stutter made while the game was in front was found, timed at 80 ms and blamed on the right program.
- No testing in online matches with your main game accounts.

## Risks

- An anti-cheat may still object to the overlay.
- No ordinary window can show over a game in exclusive fullscreen. The app detects this and says to use borderless mode. Drawing inside the game instead would need injected code, which this app never uses.
- The overlay can add slight delay or stop some games using their fastest display mode. The app will measure this, and the overlay can be turned off for any game.
- An unsigned exe can trigger a Windows SmartScreen warning. A signing certificate costs money and is optional.
- Older and unusual games may not report frames in the normal way.
- Screen readers cannot read the window yet, because the app draws its own controls. The keyboard works everywhere.
- The built-in font covers European Latin letters. Game names in other scripts will need a Windows font as a fallback.
