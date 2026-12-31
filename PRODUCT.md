# Glassbar: what it promises

Glassbar replaces the Windows 11 taskbar with a floating dock in a wooden frame, centred at the
bottom of each screen. It does what the taskbar does, faster, and nothing else.

## Promises

- **Everything the taskbar does.** Pinned apps and open windows in one row, grouped by app;
  previews on hover with a close button; jump-list recent files, Pin/Unpin, Run as
  administrator, Open file location and Close in the right-click menu; Win+1…9; middle click or
  Shift+click for a new window; drag to reorder; flashing buttons; the notification area with
  hidden icons behind an arrow (the ones Windows hides, programs run as administrator included); network (opens the network page), volume (opens sound; wheel to change, and the wheel also moves a panel's slider), battery, a quick settings button (the control center), clock and date; one click moves between their pages;
  Show desktop (Win+D); Task Manager; the rescue key is printed beside Quit Glassbar. A Start button (the launcher;
  right click: Win+X). No Task View button: Win+Tab does that.
- **Search at once.** The launcher finds apps, Settings pages, system tools, sums and a command
  to run, or carries the search on in Windows' file search or the web. The Windows key, Win+S and
  Ctrl+Esc stay Windows' own Start and search; with `own_launcher = true` in `config.toml` they
  open the launcher, so press Win and type. Win with another key (Win+E, Win+R, Win+Shift+S,
  Win+V…) works as before.
- **Its own control center and calendar.** Windows' Quick Settings and calendar flyouts look
  broken with the taskbar hidden, so Glassbar has its own: Wi-Fi and wired networks (switch
  between them and join a saved or open Wi-Fi network without Settings), Bluetooth,
  volume and outputs, brightness, now playing, capture,
  Settings and power; the time, date and month. Everything deeper links to Windows Settings.
  Win+A opens the control center and Win+N the calendar; the same key closes it. They are on unless
  `glass_panels = false` in `config.toml`, which gives the keys and Windows' own panels back. The
  panels have no arrow-key navigation, which Windows' flyouts have.
- **Out of the way.** By default the dock stays up and its space free: maximized windows end
  above it. With Always show the dock off it hides, like the taskbar's auto-hide: the pointer at
  the bottom under the dock brings it up. A
  full-screen game or video puts it away; Windows' own invisible overlays do not. With Show
  over full-screen windows on, only games (and presentations) put it away: over a full-screen
  video or app it acts as anywhere else.
- **Liquid glass.** With `wood_frame = false` and `[glass] mode = "live"`, the dock's glass shows
  what is directly behind it (blur, bent edges, a rim of light, a colour fringe, smooth corners).
  The launcher, panels and menus are the same glass. Without the live picture, as by default, the
  dock and panels use the wallpaper and the launcher the system blur. The launcher, a panel or a
  menu always bring the dock up with them, even over a full-screen window.
- **Sofa built in.** When Sofa is installed, its button opens the couch home screen.
- **Part of Windows from the first second.** With Start with Windows on, a Run key entry starts
  Glassbar at sign-in. With `own_launcher = true`, if Windows' Start menu opens
  all the same (a program run as administrator is in front), the launcher takes its place.
- **Small and quiet.** One native executable, no web engine, no background services, no
  telemetry. Hidden: no CPU and a few MB of memory in use; the screen is looked at only while
  the dock is up.
- **Always gives the taskbar back.** On quitting, on uninstall, and if Glassbar is killed or
  keeps crashing (a guard process restores it; after a single crash it starts Glassbar again).
  Signing out and shutting down give it back too, so it can show for a moment at the next
  sign-in.

## On purpose, not in Glassbar

- CPU, memory or uptime read-outs, phone links, widgets, weather, news.
- A settings window. The few settings are on the control center's dock page (and
  Always show the dock in the dock's right-click menu): always show, all displays, start with
  Windows, web search engine. The dock page links to the decor page (also in the dock's
  right-click menu): the garden, shelf and wood frame switches, and the shelf's items. The theme is only the `theme` key in `config.toml`, a file name in
  `themes\`, not a theme picker.

## Not in 0.1 yet

- Badges and progress bars on buttons (`ITaskbarList3`): in the code (`taskband/`), but not yet
  checked with real apps on Windows, so not promised.
- Apps' own jump-list tasks (only recent files are shown).
- Dragging files onto a button to open them with that app.
