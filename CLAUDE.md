# Notes for coding agents

**Read [AGENTS.md](AGENTS.md) first, then [HANDOVER.md](HANDOVER.md).** This is liquid-taskbar, an
unfinished fork. The notes below come from the original Glassbar: they explain its code and rules,
and HANDOVER.md wins where they disagree. Glassbar's release steps were removed; do not publish
releases for this project unless the user asks.

## Original Glassbar notes

Read PRODUCT.md first: what Glassbar promises and what is left out on purpose. QA.md lists
the checks a release must pass.

Glassbar is one native Rust executable with no web engine, built the way Sofa is
(github.com/AGregDev/sofa): Direct2D, DirectWrite and WIC drawn into DirectComposition swap
chains. The dock draws its own glass from what is behind it (desktop duplication, `gfx::Behind`,
with Direct2D effects) or, without that, from the wallpaper (`liquid.rs`). The pop-ups draw the same
glass, live (the dock's band reaches them, `view::panel_glass`) or from the wallpaper: their window
never asks for acrylic (`glass::plain`). It is the panel plus `size::ROOM` on each side for the
shadow (`layout::popup_window`, cut to its screen and at the dock); `Popup.x/y/w/h` stay the panel
and `Popup.win` is the window, so content, thumbnails and the mouse are shifted by the inset. The
large panels (`PopupKind::panel`) have the longer tint ramp, a sheen and a rim of light. The
launcher still sits over the system's acrylic blur, which shows until its picture is there. The
dock's window is `size::ROOM` taller than the dock; that room above the dock only holds the glass's
shadow.

`glass_panels` in `config.toml` (on by default) makes the network, sound, battery and clock buttons
and Win+A and Win+N open our panels (`winkey::set_panels`, `WM_PANELS`). The one `false` that may
not be the user's, the line the first start used to write (`config::asks_for_panels`), is asked
about once with a message box on its own thread; either answer rewrites the line's comment. Never
override any other `false`; a `config.toml` with a mistake at start-up leaves the panels off.

## Commands

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;<folder with windres>;$env:Path"   # windres must be on PATH
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\glassbar-build\target"
cargo build --release                       # target\release\glassbar.exe
cargo test                                  # grouping, search, tray parsing, store, icons
cargo clippy --all-targets                  # must stay at zero warnings
powershell -NoProfile -ExecutionPolicy Bypass -File qa\qa.ps1        # automated QA, exit 0 = pass
powershell -NoProfile -ExecutionPolicy Bypass -File qa\desktop.ps1   # installed build, real desktop
```

`glassbar.exe` flags: `--log` (`%TEMP%\glassbar.log`), `--qa`, `--uninstall [--quiet]`,
`--restore` (gives Windows' taskbar back), `--signin` (a start with Windows: quiet if the dock is up), `--live-glass` (QA mode with the live glass), and the internal `--guard <pid>`, `--recover` (run by a RunOnce entry at the sign-in after a power loss), `--scan <cache>`
and `--standin <name> [--aumid <id>] [--tray] [--icon <exe>]` (a made-up program window for QA). Named
`Glassbar-Setup-*.exe` (anything containing "setup"), the same file installs itself.

Debug switches (environment variables, for finding a fault by turning one part off):
`GLASSBAR_BISECT_A` turns the live glass off; `GLASSBAR_BISECT_C` never attaches input threads in
`platform::focus`. For the README pictures (`qa\media.ps1` sets them): `GLASSBAR_WALLPAPER=<png>`
makes a QA run's glass from that picture instead of the wallpaper, and `GLASSBAR_MEDIA=1` makes
`qa.ps1` record the dock's animation frames into `shots\demo\`. Stand-ins take `--icon <exe>`.

The README pictures never show this PC: the backdrop is drawn by the script, a QA run lists only
Windows' built-in apps (`apps::only_built_in`), and its sound devices, apps and track are made up.

## Layout

| Path | What it does |
| --- | --- |
| `app/src/main.rs` | starts the library |
| `app/src/lib.rs` | the module list: plain logic (tested on any system), then what needs Windows |
| `app/src/logic.rs` | decisions free of Windows types |
| `app/src/host.rs` | windows, message loop, routing, timers, single instance, app bars, modes (setup, uninstall, guard, scan, stand-in), QA messages, log |
| `app/src/ui.rs` | `App`, settings, status, `state()` for QA; `ui/dock.rs` buttons, clicks, hiding; `ui/popup.rs` previews, panels, menus; `ui/launcher.rs` |
| `app/src/view.rs` | all drawing: dock, launcher, pop-ups, DWM thumbnails |
| `app/src/gfx.rs` | Direct2D on DirectComposition swap chains, DirectWrite (Figtree), WIC decode thread, icons |
| `app/src/glass.rs` | the launcher's acrylic blur (`SetWindowCompositionAttribute`), DWM corners, capture exclusion, screens |
| `app/src/liquid.rs` | the liquid glass of the dock and pop-ups: shape, bend map and light; the wallpaper version |
| `app/src/panels.rs` | the control center and the calendar (layout and drawing) |
| `app/src/controls.rs` | radios, network name, brightness (DDC/CI), on short threads |
| `app/src/mixer.rs` | sound outputs (policy config interface) and each app's volume and mute (audio sessions) |
| `app/src/pad.rs` | controllers: XInput (Guide via ordinal 100) and DualSense over HID on their own threads; let go while Sofa runs |
| `app/src/media.rs` | what is playing (Windows' media sessions), on the `media` thread |
| `app/src/tasks.rs` | open windows (Alt-Tab rules, cloaking, app IDs), activate, minimize, close |
| `app/src/apps.rs` | pins, Start menu entries, which window belongs to which app, launching, the `icons` thread |
| `app/src/search.rs` | the launcher's search: apps, Settings pages, tools, sums, run, files, web |
| `app/src/tray.rs` | the notification area: a `Shell_TrayWnd` window receiving `Shell_NotifyIcon`, forwarded to Explorer |
| `app/src/taskbar.rs` | hides Windows' taskbar and gives it back; the guard |
| `app/src/winkey.rs` | the low-level keyboard hook: Win alone, Win+digit, Win+S, Ctrl+Esc, Win+T, Win+B, Win+A, Win+N |
| `app/src/startwatch.rs` | Windows' own Start menu opened anyway (`IAppVisibility` events): the launcher takes its place, the hook is set again |
| `app/src/status.rs` | network, volume (set, mute), battery, clock; notifications |
| `app/src/platform.rs` | focus, shell execute, shortcuts, synthetic keys, clipboard, power |
| `app/src/install.rs` | install, start with Windows (Run key), Start menu shortcut, Installed apps entry, uninstall |
| `app/src/config.rs`, `store.rs`, `pins.rs` | `config.toml`, `state.json` and pins in `%APPDATA%\liquid-taskbar` |
| `app/src/messages.rs` | every message number |
| `app/src/rescue.rs`, `keys.rs` | the rules for giving the taskbar back, and for keys, with tests |
| `app/src/taskgroup.rs` | grouping windows into buttons, stable button ids |
| `app/src/traydata.rs`, `jumplist.rs` | tray message parser; apps' recent files |
| `app/src/badges.rs` | badges and progress per window, from `taskband/` |
| `app/src/layout.rs`, `uia.rs`, `ui/reach.rs` | dock layout and keyboard moves; UI Automation; the More menu |
| `app/src/draw.rs`, `icons.rs` | colours, shapes and line icons |
| `look/` | theme, bend maps, glass mode choice, motion; no Win32 |
| `taskband/` | receives `ITaskbarList3` messages |
| `app/src/startmenu.rs` | Start menu enumeration and icons; runs only in the `--scan` child |
| `qa/qa.ps1`, `qa/desktop.ps1` | the automated QA run and the desktop checks |
| `qa/media.ps1` | the README pictures: QA run over a drawn backdrop, shots placed on it, `docs/screenshots/*.jpg` and `docs/demo.webp` (needs ffmpeg) |
| `qa/glass-sample.ps1` | renders the dock's glass from this PC's wallpaper to `shots\` (for working on the look) |

## Rules that keep Glassbar working

- **The dock costs nothing while hidden.** The screen duplication is opened only while a dock
  is up and dropped when it slides away (it can also stop a full-screen game from going
  straight to the screen); its effects and the driver's memory are given back 4 s later
  (`Gfx::release_glass`). The dock is left out of captures (`WDA_EXCLUDEFROMCAPTURE`) so it
  never sees itself. To look at it, set `GLASSBAR_GLASS_SHOT=1`: the first picture is kept and
  the dock may then be captured.
- **QA mode (`--qa`) never touches the real world.** It uses `%TEMP%\glassbar-qa`, its own
  classes (`GlassbarQA`, `GlassbarBarQA`, …, its tray host is `GlassbarQATray`) and mutex; no
  app bar, no hiding the taskbar, no keyboard hook, no topmost tray takeover, no guard; launching,
  power, opening panels and synthetic keys only log `action …`. It lists only stand-in windows.
  Add the same guard to anything new with side effects. Check X1 compares the real settings,
  Run key, shortcut, Installed apps entry and the taskbar before and after.
- **Always give the taskbar back.** `taskbar::hide` writes the earlier state to
  `taskbar.txt` before changing anything; `restore` runs on quit, `--restore`, uninstall and
  from the guard, and at the end of the session. A RunOnce entry (`--recover`) covers power loss.
  Never hide Explorer's windows any other way.
- **Start-up order.** Keyboard hook, guard, then hiding the taskbar, then everything slow. A start
  with Windows can run Glassbar before Explorer has a taskbar: `taskbar::EarlyHide` waits for it
  on its own thread. Anything tied
  to Explorer's process is set again when `TaskbarCreated` says it restarted.
- **The tray is borrowed, not taken.** Every `Shell_NotifyIcon` message is also forwarded to
  Explorer's tray, so quitting loses nothing.
- **Draw only when something changed** (`dirty` flags, `WM_DRAW` posted once). No timers that
  redraw.
- **Win32 calls inside an action can send messages back.** `with_app` holds the app; messages
  that arrive while it is borrowed are posted again (ours) or get the default. Never hold the app
  across a call that pumps messages without that guard.
- **Synthetic input** carries `platform::GLASSBAR_MARK`, so the keyboard hook lets it through.
- **Unsafe code** only for system calls, each block with a `// SAFETY:` comment.

## Design rules

Dark glass, one accent (amber) for state only (a button asking for attention). Lucide-style
1.5 px line icons. Plain copy, no exclamation marks, no emoji, no glows, no uppercase tracked
labels. Sizes are in `ui::size` (device-independent pixels, scaled per screen).

## Toolchain (Windows, no Visual Studio)

- Rust stable, GNU host, plus `windres` on PATH (WinLibs MinGW-w64 provides it, for example in `C:\tools\winlibs\mingw64\bin`).
- Builds go to `CARGO_TARGET_DIR=%LOCALAPPDATA%\glassbar-build\target`.
