**Experimental. The Windows version has never had a normal run on a real Windows 11 PC.**
Use a virtual machine or a spare Windows account.

## Files

| File | What it is |
| --- | --- |
| `Glassbar-Setup-@VERSION@.exe` | Windows 11: the dock (Glassbar) and the YouTube Music mini player |
| `liquid-taskbar_@VERSION@_amd64.deb` | Ubuntu, 64-bit PC: the mini player and the GNOME dock |
| `SHA256SUMS` | Checksums of the two files above |

## Windows: install

Glassbar hides the Windows taskbar and shows its own dock. **To get the taskbar back at any time,
press Ctrl+Alt+Shift+R with the left Alt key**, or right-click the dock and choose Quit Glassbar.

It **replaces the original Glassbar** if you have it.

1. Double-click `Glassbar-Setup-@VERSION@.exe`. It is not signed.
2. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**.
3. On a first install, setup asks one question. **Yes** starts the dock. If it is still open after
   10 seconds, it also starts at every sign-in from then on (Dock settings > Start with Windows
   turns that off). **No**, the default, starts nothing; Glassbar is in the Start menu.

Where **Smart App Control** is on, Windows blocks the file and this program cannot run there.

## Linux: install

1. Double-click the `.deb` and click Install, or run
   `sudo apt install ./liquid-taskbar_@VERSION@_amd64.deb` in its folder.
2. **Log out and in once.**

The dock needs GNOME Shell 50 (Ubuntu 26.04). **Ubuntu 24.04 gets the mini player only.** The mini
player, "YouTube Music" in the app list, is an unofficial window: it is not made or endorsed by
YouTube or Google.

## Uninstall

- Windows: Settings > Apps > Installed apps > Glassbar > Uninstall. The taskbar comes back. Your
  pinned apps, settings and the mini player's sign-in are kept.
- Ubuntu: `sudo apt remove liquid-taskbar`. The dock is gone after the next sign-in.

## Check your download

Download `SHA256SUMS` into the same folder.

- Ubuntu: `sha256sum -c --ignore-missing SHA256SUMS` must print `OK`.
- Windows PowerShell: `Get-FileHash .\Glassbar-Setup-@VERSION@.exe` must show the same value as the
  line for that file in `SHA256SUMS` (capital or small letters do not matter).
