# liquid-taskbar

A replacement for the Windows 11 taskbar, written in Rust, with a liquid-glass look. It is a fork of
[Glassbar](https://github.com/AGregDev/glassbar) by AGregDev.

> **Experimental and unfinished. This version has never run on real Windows 11.** It hides the
> Windows taskbar and hooks the keyboard. Use a virtual machine or a spare Windows account, and read
> [Getting the Windows taskbar back](#getting-the-windows-taskbar-back) before you start it.

Explorer keeps running and nothing is injected into it. The app hides Explorer's taskbar and draws
its own. It is meant to do what the stock taskbar does; it does not do all of that yet.

The program, its folders and its menus are still named Glassbar.

## What has been tested

All development so far was on Linux, building for Windows.

| Tested | Result |
| --- | --- |
| Cross-build from Linux for `x86_64-pc-windows-gnu` | Each piece built on its own. For the merged code, see [HANDOVER.md](HANDOVER.md) |
| Logic that needs no Windows (layout, glass maths, search and others) | Unit tests pass on Linux |
| Original Glassbar tests under Wine 10 | 34 passed, 2 ignored |
| Original Glassbar app under Wine 10 | Hid the test taskbar, showed no bar of its own, and ended within 20 seconds. Cause unknown |

Not tested:

- anything on real Windows
- this version's app, even under Wine
- how the glass looks and what it costs in CPU and GPU time
- the notification area, sign-out, multiple screens, HDR and screen readers
- a build made on Windows, with either toolchain

**`main` is still the original Glassbar code plus documents and test tools.** The new work is on the
`lt/*` branches and has not been merged. Do not run `main` as your daily taskbar.

Known gaps: the new parts are written but not connected yet. [HANDOVER.md](HANDOVER.md) (in
Vietnamese) lists them, with the known defects and the Windows 11 test checklist.

The intended look is in `docs/prototype/index.html`, which opens in a browser. It is a mock-up,
not the app.

## Build on Windows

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

**Icon and manifest.** `app/build.rs` compiles them with `zig rc`, or with `windres` if that fails.
WinLibs includes `windres`. The Visual Studio tools include neither, and the script does not try
their `rc.exe`, so for MSVC install [Zig](https://ziglang.org/download/) and put it on `PATH` (or
set `ZIG` to the full path of `zig.exe`). Without either tool the build still succeeds, with a
warning, but the program has the default icon, no version details and no manifest.

Run the tests with `cargo test --locked --workspace`.

## First run

Start with QA mode. It is designed to leave the real taskbar, keyboard and settings alone, and shows
only made-up windows:

```powershell
.\target\release\glassbar.exe --qa
```

Then follow the first-run steps in [HANDOVER.md](HANDOVER.md). Do not put "setup" in the program's
file name: a copy named that way installs itself when it is started.

## Getting the Windows taskbar back

Try these in order:

1. Press **Ctrl+Alt+Shift+R**, with the left Alt key. Only in builds that
   include the `lt/shell` branch; `main` does not have it yet.
2. Right-click the dock and choose **Quit Glassbar**.
3. Press Ctrl+Shift+Esc for Task Manager, end every Glassbar process, then choose **Run new task**
   and enter the path of the program you started, followed by `--restore`:
   - installed: `"%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe" --restore`
   - built from source: `"C:\path\to\repo\target\release\glassbar.exe" --restore`
4. Still in Task Manager, restart **Windows Explorer**.
5. If the taskbar still hides itself, open Settings with Win+I, go to **Personalization > Taskbar >
   Taskbar behaviors**, and turn off **Automatically hide the taskbar**.

These steps come from the code. They have not been tried on Windows.

## Credit and licence

Most of the code is from [Glassbar](https://github.com/AGregDev/glassbar), Copyright (c) 2026
AGregDev. Reports about this version belong here, not there.

MIT, see [LICENSE](LICENSE). Bundled icons, font and code from others are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
