<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/banner-night.svg">
  <img src="docs/readme/banner-day.svg" width="100%" alt="Pixel-art banner: a wooden sign that reads Liquid Taskbar, in front of a small farm with rows of growing plants.">
</picture>

# liquid-taskbar

A replacement for the Windows 11 taskbar, written in Rust.

> [!WARNING]
> **Experimental and unfinished. On real Windows 11 this version has only run in QA mode (`--qa`),
> never in a normal run.** A normal run hides the Windows taskbar and hooks the keyboard. Use a virtual machine or a spare Windows account, and read
> [Getting the Windows taskbar back](#getting-the-windows-taskbar-back) before you start it.

Explorer keeps running and nothing is injected into it. The app hides Explorer's taskbar and draws
its own. It is meant to do what the stock taskbar does; it does not do all of that yet.

The program, its folders and its menus are still named Glassbar.

For GNOME on Linux there is a small extension and the mini player: see [Linux](#linux).

To put it on your PC, see [Install](#install).

<a id="install"></a>

## Install

Get the file for your system from the [Releases page](https://github.com/Heizdoobert/Window-Liquid-task-bar/releases)
of this repository. The releases are marked *Pre-release*. Nothing here has been installed on a real
Windows 11 PC.

### Windows 11

The file is `Glassbar-Setup-<version>.exe`. It installs for your account only, with no administrator
rights, and replaces the original Glassbar if you have it.

**Before you start, know the way back:** **Ctrl+Alt+Shift+R** with the left Alt key gives you the
Windows taskbar. More ways are in [Getting the Windows taskbar back](#getting-the-windows-taskbar-back).

1. Double-click the file.
2. It is not signed. If Windows shows "Windows protected your PC", click **More info**, then
   **Run anyway**.
3. On a first install, setup asks one question, with **No** as the default:
   - **Yes** starts the dock now. If it stays open for 10 seconds, **Start with Windows** is turned
     on too. To turn that off, see [Start with Windows](#start-with-windows).
   - **No** starts nothing. Start Glassbar from the Start menu when you want it.

Where **Smart App Control** is on, Windows blocks the file and this program cannot run there.

Running a newer setup file updates Glassbar. An update asks nothing, keeps your Start with Windows
choice and starts the dock. This is also so after you answered **No**: start Glassbar from the Start
menu, not by running setup again. Only one setup runs at a time. If setup cannot close the mini
player, it stops before it touches the old dock: quit the mini player and run setup again.

### Linux

The file is `liquid-taskbar_<version>_amd64.deb`, for a 64-bit Ubuntu PC. If you once copied these
files into your home folder, first see [Copies installed by hand](#copies-installed-by-hand).

1. Double-click the file and click **Install**. The double-click has not been tried on a real desktop;
   if it does not work, run this in the file's folder:
   ```sh
   sudo apt install ./liquid-taskbar_*_amd64.deb
   ```
2. Enter your password.
3. **Log out and in once.**

The dock needs GNOME Shell 50 (Ubuntu 26.04). **Ubuntu 24.04 gets the mini player only.** An Ubuntu
Dock at the bottom covers the strip: see [Dock extension](#dock-extension). Other distributions have
no package: use the [steps by hand](#linux).

### Uninstall

- **Windows:** Settings > Apps > Installed apps > Glassbar > Uninstall. The Windows taskbar comes
  back. Your pinned apps, settings and the mini player's sign-in are kept. If some files could not be
  removed, it says so.
- **Ubuntu:** `sudo apt remove liquid-taskbar`. The dock is gone after the next sign-in.

<a id="copies-installed-by-hand"></a>

### Copies installed by hand (Linux)

Files in `~/.local` win over the package, so the old copies would keep running and no update would
show. Stop the mini player (this stops the music), move the copies to a backup folder, install the
package, then log out and in. Your sign-in data is elsewhere and stays.

```sh
~/.local/bin/liquid-mini --quit
mkdir -p ~/liquid-taskbar-backup
mv ~/.local/bin/liquid-mini ~/.local/share/applications/liquid-mini.desktop \
    ~/.local/share/gnome-shell/extensions/liquid-dock@heizdoobert ~/liquid-taskbar-backup/
```

<img src="docs/readme/toolbar.svg" width="100%" alt="Illustration of a wooden dock. Six slots hold a magnifying glass, a calendar, a hammer, a sprout, a lantern and a letter. On the right are sound, network and battery icons and a clock.">

*An illustration, not a screenshot of the app. Each slot stands for a section below:*

1. [What has been tested](#what-has-been-tested)
2. [The road ahead](#the-road-ahead)
3. [Build on Windows](#build-on-windows)
4. [First run](#first-run)
5. [Getting the Windows taskbar back](#getting-the-windows-taskbar-back)
6. [Credit and licence](#credit-and-licence)

<a id="what-has-been-tested"></a>

## <img src="docs/readme/item-tested.svg" width="40" height="40" align="absmiddle" alt="Magnifying glass"> What has been tested

Most development was on Linux, building for Windows. One Windows 11 PC has built it and run the
automated checks in QA mode, which uses made-up windows and leaves the taskbar and keyboard alone.

| Tested | Result |
| --- | --- |
| `qa\qa.ps1` on Windows 11, QA mode | 91 of 92 checks passed, 4 focus checks skipped. The failed check counts threads: 11, limit 10 |
| Cross-build from Linux for `x86_64-pc-windows-gnu` | The merged code builds; Clippy passes |
| Logic that needs no Windows (layout, glass maths, search and others) | Unit tests pass on Linux and on Windows 11, where the tests that need Windows also run |
| Original Glassbar tests under Wine 10 | Passed, with some tests ignored |
| Original Glassbar app under Wine 10 | Hid the test taskbar, showed no bar of its own, and ended early |
| This app under Wine 10, all parts merged | Gave the test taskbar back after a failed start, a killed process and `--restore`. It cannot draw: Wine 10 lacks `DCompositionCreateDevice` |

Not tested:

- a normal run on real Windows
- the setup file on a real Windows 11: SmartScreen, Smart App Control, install, update and uninstall
- how the dock, menus and drawing look to a person on a real desktop
- how the glass looks and what it costs in CPU and GPU time
- the notification area, sign-out, multiple screens, HDR and screen readers
- a build made on Windows with MSVC

[HANDOVER.md](HANDOVER.md) has any newer results.

<a id="the-road-ahead"></a>

## <img src="docs/readme/item-plan.svg" width="40" height="40" align="absmiddle" alt="Calendar"> The road ahead

<img src="docs/readme/seasons.svg" width="100%" alt="Four parchment panels showing one field through the year: spring sprouts, summer leaves, an autumn harvest, and a snowy winter with a lit cabin.">

The seasons show the order of the work. They are not dates.

| Season | Work |
| --- | --- |
| Spring | Write the new parts, each on its own `lt/*` branch |
| Summer | Merge the parts and connect them |
| Autumn | Test on real Windows 11 and fix what breaks |
| Winter | Use it as an everyday taskbar |

`main` has all the parts of the `integrate` branch merged. It still has to be tested on Windows.

[HANDOVER.md](HANDOVER.md) (in Vietnamese) has the live status: what is done, what is still open,
the known defects and the Windows 11 test checklist.

The intended look is in [docs/prototype/index.html](docs/prototype/index.html), which opens in a
browser. It is a mock-up, not the app.

<a id="build-on-windows"></a>

## <img src="docs/readme/item-build.svg" width="40" height="40" align="absmiddle" alt="Hammer"> Build on Windows

You need Rust 1.97 or newer from [rustup](https://rustup.rs) and one of these toolchains.

**MSVC.** Install the Visual Studio Build Tools with "Desktop development with C++", which includes
the Windows SDK. Then, in PowerShell:

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build --locked --release
```

**GNU.** Install a MinGW-w64 build such as [WinLibs](https://winlibs.com) and put its `bin` folder
on `PATH`. Then:

```powershell
rustup default stable-x86_64-pc-windows-gnu
cargo build --locked --release
```

The result is `target\release\glassbar.exe`.

**The setup file.** `LIQUID_BUNDLE` names a folder with `liquid-mini.exe` and `WebView2Loader.dll`;
the build then puts them and the licence texts inside `glassbar.exe`. With the GNU toolchain:

```powershell
cargo build --locked --release -p liquid-mini
mkdir bundle
copy target\release\liquid-mini.exe bundle
copy target\release\WebView2Loader.dll bundle
$env:LIQUID_BUNDLE = "$PWD\bundle"
cargo build --locked --release -p glassbar
copy target\release\glassbar.exe Glassbar-Setup-local.exe
Remove-Item Env:LIQUID_BUNDLE
```

Without `LIQUID_BUNDLE` a copy named "setup" installs the dock alone.

**Icon and manifest.** `app/build.rs` compiles them with `zig rc`, or with `windres` if that fails.
WinLibs includes `windres`. The Visual Studio tools include neither, and the script does not try
their `rc.exe`, so for MSVC install [Zig](https://ziglang.org/download/) and put it on `PATH` (or
set `ZIG` to the full path of `zig.exe`). Without either tool the build still succeeds, with a
warning, but the program has the default icon, no version details and no manifest.

Run the tests with `cargo test --locked --workspace`.

<a id="first-run"></a>

## <img src="docs/readme/item-run.svg" width="40" height="40" align="absmiddle" alt="Sprout"> First run

Start with QA mode. It is designed to leave the real taskbar, keyboard and settings alone, and shows
only made-up windows:

```powershell
.\target\release\glassbar.exe --qa
```

Then follow the first-run steps in [HANDOVER.md](HANDOVER.md). Do not put "setup" in the program's
file name: a copy named that way installs itself when it is started.

### Start with Windows

On a first install, answering **Yes** turns **Start with Windows** on once the dock has stayed open
for 10 seconds, so the taskbar is replaced from sign-in. Answering **No** leaves it off. An update
keeps what you had. Running `glassbar.exe` without installing it registers nothing. **Not checked on
Windows.**

To turn it off, right-click the dock, choose **Dock settings** and switch **Start with Windows** off,
or disable Glassbar in Task Manager's **Startup apps**. What you disable in Task Manager stays off
through updates. Uninstalling removes the entry.

### Settings

The settings are in `%APPDATA%\liquid-taskbar\config.toml`. Saved changes apply at once; a mistake
keeps the last good settings. **These keys are wired in the code and covered by unit tests in part,
but none has been checked in a normal run.**

| Key | Values (first is the default) | What it does |
| --- | --- | --- |
| `size` | `"standard"`, `"compact"`, `"touch"` | Size of the dock and its buttons |
| `docked` | `false`, `true` | Attached to the screen edge instead of floating |
| `garden` | `true`, `false` | Pixel art standing on the dock's top edge, by season (week of the month) and time of day. Hidden under a maximized window; bottom edge only. It stands on a strip of grass, except in winter. Also a switch on the decor page |
| `wood_frame` | `true`, `false` | A wooden frame round parchment instead of glass, for the dock only, its colours following the time of day. Panels, menus and the launcher stay glass. The end art of `homestead` is left off under it, and the frame is off in high contrast |
| `shelf` | `true`, `false` | Small things standing in the dock's free space. An item shows only where it is clear of every button. Also a switch on the decor page |
| `shelf_items` | `["chest 26", "crops 138", "can 286", "pumpkin 684"]` | What stands on the shelf: a name and a place, 0 to 1000 along the dock. Names: `pot`, `cactus`, `chest`, `tank`, `crops`, `scarecrow`, `lantern`, `cat`, `hen`, `can`, `mushroom`, `pumpkin`. A click on the decor page adds or removes one; with the page open, items drag from it to the dock and along the dock. A click on the cat on the dock wakes it or puts it to sleep, and on the lantern lights it or puts it out, until the time of day changes |
| `theme` | `"default"`, `"homestead"` or a file name | `homestead` adds farm pixel art at both ends of the dock. Another name is a theme file in `%APPDATA%\liquid-taskbar\themes\` |
| `edge` | `"bottom"`, `"top"` | The screen edge of the dock |
| `glass_panels` | `true`, `false` | The app's own network, sound, quick settings and calendar panels, and Win+A and Win+N for them |
| `combine` | `"always"`, `"when-full"`, `"never"` | When an app's windows share one button |
| `windows_on` | `"all"`, `"same-monitor"` | Which windows each screen's dock lists |
| `preview.delay_ms` | `400`, from 0 to 2000 | Time over a button before its preview shows |
| `tray.show_all` | `false`, `true` | Show every tray icon, none behind the arrow |

`homestead` is built in, so your own `themes\homestead.toml` is no longer read. The theme has only
been seen at 96 dpi.

`preview.delay_ms` is the key `delay_ms` under `[preview]`, and `tray.show_all` is `show_all` under
`[tray]`.

### Panels, Win+A and Win+N

With `glass_panels = true`, the default, the network, sound, battery and clock buttons open this
app's panels instead of Windows'. **Win+A** opens the control center and **Win+N** the calendar; the
same key closes the panel. **Not checked on Windows.**

On the network page a clicked saved or open network says Connecting, then Connected or Could not
connect; click a failed one again for Windows' Wi-Fi settings. **Not checked on Windows.**

If your `config.toml` still has the `glass_panels = false` line that earlier versions wrote on the
first start, the app asks once whether to use the panels. A `false` you wrote yourself is kept and
not asked about.

**To give the keys and panels back to Windows,** set `glass_panels = false` in `config.toml`; it
applies at once. Quitting Glassbar gives them back too.

Limits:

- **Esc** closes an open panel or menu, also one opened with the mouse; the program in front does
  not get that key. While a program run as administrator is in front it does not: click outside the
  panel instead. **Not checked on Windows.**
- **Keyboard and Narrator:** the panels have no arrow-key navigation, unlike Windows' own. A panel
  opens and closes with its key, and screen readers cannot list its parts. If you need to work it
  from the keyboard or with a screen reader, use `glass_panels = false`.
- While a program run as administrator is in front, the app does not see the keys, so Windows' own
  panel opens.

### Wheel volume

The wheel over the speaker or over what is playing shows the new level in a tooltip; in a panel it
moves the slider under the pointer. Over what is playing it changes that app's volume. It has not
been tried with a real player.

### Mini player

`liquid-mini.exe` is a small YouTube Music window that keeps playing when it is closed. It is
unofficial: not made or endorsed by YouTube or Google. The setup file installs it. When it is
in the same folder as `glassbar.exe`, the dock's right-click menu has **Mini player**, which starts
it. It must ship with `WebView2Loader.dll` beside it; the build puts that file next to the program.
It is not lighter than a browser tab: about 343 MB of private memory with YouTube Music. Not
checked: Google sign-in, clicks in its tray menu, and where its window goes with the dock running
or above 100% scale.

<a id="linux"></a>

## Linux

Two parts run on Linux: a GNOME Shell extension and the mini player. The automated checks use
containers with a headless GNOME Shell 50 (Ubuntu 26.04). The extension has run on one real Ubuntu
26.04 desktop; the `.deb` has not been installed on one.

On Ubuntu use the [package](#install). The steps below are for other distributions and for work on
the code.

<a id="dock-extension"></a>

### Dock extension

A strip at the bottom of the primary screen with pixel art at both ends, your pinned and running
apps, what is playing (the wheel over it changes that app's volume) and a **Mini player** button. It
needs GNOME Shell 50 and has no settings.

Click an app to start it, switch to it, minimize it, or go through its windows. Middle-click or
Ctrl+click opens another window. Right-click has its windows, **Pin to Dash** and **Quit**.

1. Copy the folder `linux/liquid-dock@heizdoobert` to `~/.local/share/gnome-shell/extensions/`.
2. Log out and in.
3. Run `gnome-extensions enable liquid-dock@heizdoobert`.
4. A Ubuntu Dock at the bottom covers the strip. Turn it off with
   `gnome-extensions disable ubuntu-dock@ubuntu.com`; the same command with `enable` brings it back.

The art in `art.js` comes from `look/src/decor.rs`. After changing it, run
`python3 linux/tools/gen-art.py`.

### Mini player

To run it, on Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-0 gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
    gstreamer1.0-plugins-bad xdg-utils
```

To build it you also need Rust 1.97 or newer, and `build-essential pkg-config libwebkit2gtk-4.1-dev
libgtk-3-dev libsoup-3.0-dev libdbus-1-dev`:

```sh
cargo build --locked --release -p liquid-mini
```

Put `target/release/liquid-mini` on your `PATH` and copy `linux/liquid-mini.desktop` to
`~/.local/share/applications/`. The dock then shows its **Mini player** button.

<a id="getting-the-windows-taskbar-back"></a>

## <img src="docs/readme/item-rescue.svg" width="40" height="40" align="absmiddle" alt="Lantern"> Getting the Windows taskbar back

Try these in order:

1. Press **Ctrl+Alt+Shift+R**, with the left Alt key.
2. Right-click the dock and choose **Quit Glassbar**.
3. Press Ctrl+Shift+Esc for Task Manager, end every Glassbar process, then choose **Run new task**
   and enter the path of the program you started, followed by `--restore`:
   - installed: `"%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe" --restore`
   - built from source: `"C:\path\to\repo\target\release\glassbar.exe" --restore`
4. Still in Task Manager, restart **Windows Explorer**.
5. If the taskbar still hides itself, open Settings with Win+I, go to **Personalization > Taskbar >
   Taskbar behaviors**, and turn off **Automatically hide the taskbar**.

These steps come from the code. They have not been tried on Windows.

<a id="credit-and-licence"></a>

## <img src="docs/readme/item-credit.svg" width="40" height="40" align="absmiddle" alt="Letter"> Credit and licence

Most of the code is from [Glassbar](https://github.com/AGregDev/glassbar), Copyright (c) 2026
AGregDev. Reports about this version belong here, not there.

MIT, see [LICENSE](LICENSE). Bundled icons, font and code from others are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

The README art is original pixel art, drawn by [docs/readme/make.py](docs/readme/make.py). Its mood is
inspired by Stardew Valley. This project is not affiliated with that game or its makers.
