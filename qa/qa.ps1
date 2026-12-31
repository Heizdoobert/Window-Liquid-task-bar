<#
.SYNOPSIS
  Glassbar's automated QA run. Builds the release exe, starts it in QA mode (--qa: its own data
  folder in %TEMP%\glassbar-qa, its own window classes and mutex; Windows' taskbar, the Windows
  key and the real tray are left alone, and nothing is launched), opens made-up program windows
  (--standin), drives the dock, launcher, menus, previews and tray with posted messages, checks
  what the app reports in its log, saves screenshots to shots\, and measures start-up, memory
  and idle CPU. Writes shots\qa.txt. Exit code 0 = all pass, 2 = not started, because a copy of
  the exe, or another QA run, is open already (nothing is touched).
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\qa.ps1
#>
param(
  [string]$Exe = "$env:LOCALAPPDATA\glassbar-build\target\release\glassbar.exe",
  [string]$Out = (Join-Path $PSScriptRoot '..\shots'),
  [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class QaWin {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr m, ref MONITORINFO i);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct MONITORINFO { public int Size; public RECT Monitor, Work; public uint Flags; }
  // These three answer in physical pixels, as the app counts, at any display scale: the thread
  // is DPI aware for the call only, so the rest of the script (the shots) stays as it was.
  static IntPtr Aware() { return SetThreadDpiAwarenessContext((IntPtr)(-4)); }
  public static RECT Window(IntPtr h) {
    IntPtr was = Aware(); RECT r; GetWindowRect(h, out r); SetThreadDpiAwarenessContext(was); return r;
  }
  public static RECT Screen(IntPtr h) {
    IntPtr was = Aware();
    MONITORINFO i = new MONITORINFO(); i.Size = Marshal.SizeOf(typeof(MONITORINFO));
    GetMonitorInfo(MonitorFromWindow(h, 2), ref i);
    SetThreadDpiAwarenessContext(was); return i.Monitor;
  }
  // WM_NCHITTEST at a point of the screen: -1 is HTTRANSPARENT, 1 HTCLIENT.
  public static long HitTest(IntPtr h, int x, int y) {
    IntPtr was = Aware();
    long hit = SendMessage(h, 0x84, IntPtr.Zero, (IntPtr)(long)(uint)((y << 16) | (x & 0xffff))).ToInt64();
    SetThreadDpiAwarenessContext(was); return hit;
  }
}
'@

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class QaThread {
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int what, out IntPtr value, int size, IntPtr got);
  // Where a thread started (ThreadQuerySetWin32StartAddress); 0 when it is gone.
  public static long Start(int id) {
    IntPtr h = OpenThread(0x40, false, (uint)id), a = IntPtr.Zero;
    if (h == IntPtr.Zero) return 0;
    NtQueryInformationThread(h, 9, out a, IntPtr.Size, IntPtr.Zero); CloseHandle(h);
    return a.ToInt64();
  }
}
'@

# A running copy of the exe may be the user's own dock and its guard: stopping them would leave no
# taskbar, and building over them fails. Nothing is touched then.
$Exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Exe)
if (@(Get-Process glassbar -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe }).Count) {
  Write-Host 'FAIL  the exe to test is running already: quit it first (nothing was touched)'
  exit 2
}
if ([QaWin]::FindWindow('GlassbarQA', [NullString]::Value) -ne [IntPtr]::Zero) {
  Write-Host 'FAIL  a QA run of Glassbar is open already: close it first (nothing was touched)'
  exit 2
}

if (-not $NoBuild) {
  $env:Path = "$env:USERPROFILE\.cargo\bin;C:\tools\winlibs\mingw64\bin;$env:Path"
  $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\glassbar-build\target"
  Push-Location (Join-Path $PSScriptRoot '..')
  # cargo writes its progress to stderr, which Windows PowerShell treats as an error.
  $ErrorActionPreference = 'Continue'
  cmd /c "cargo build --release 2>&1" | Out-Null
  $built = $LASTEXITCODE
  $ErrorActionPreference = 'Stop'
  Pop-Location
  if ($built -ne 0) { Write-Host 'FAIL  build'; exit 1 }
}

$qaDir = Join-Path $env:TEMP 'glassbar-qa'
$log = Join-Path $qaDir 'qa.log'
$config = Join-Path $qaDir 'config.toml'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Get-ChildItem $Out -Filter '*.png' -ErrorAction SilentlyContinue | Remove-Item -Force
$results = New-Object System.Collections.Generic.List[string]
$script:fails = 0

# Bringing a window forward needs a desktop someone is using: Windows refuses focus changes to a
# background program while no window is in front (a locked or sleeping screen, a remote
# session). Those checks are skipped then; qa\desktop.ps1 covers them on the installed build.
# QA mode never taps Alt or joins input, so Windows can also refuse a single focus change on a
# desktop in use: $refused (the right request was made and the window still is not in front)
# turns that failure into a skip. A wrong action stays a failure.
$script:skips = 0
function Check-Focus([string]$name, $ok, [string]$detail = '', $refused = $false) {
  if ($script:interactive -and ($ok -or -not $refused)) { Check $name $ok $detail; return }
  $why = if ($script:interactive) { 'Windows refused the focus change' } else { 'no window in front: the desktop is not in use' }
  $line = "SKIP  $name  ($why)"
  $results.Add($line); Write-Host $line; $script:skips++
}
function Front { [QaWin]::GetForegroundWindow() }

function Check([string]$name, $ok, [string]$detail = '') {
  $ok = [bool]$ok
  $mark = if ($ok) { 'PASS' } else { 'FAIL' }
  $line = if ($detail) { "$mark  $name  ($detail)" } else { "$mark  $name" }
  $results.Add($line)
  Write-Host $line
  if (-not $ok) { $script:fails++ }
}

# The parts of config.toml the checks read. A key that is not in the file is $null, so a check
# never passes on a setting that was not written.
function Read-Config([string]$path) {
  $c = @{ autoHide = $null; overFullScreen = $null; ownLauncher = $null; webSearch = $null }
  $names = New-Object System.Collections.Generic.List[string]
  $flags = @{ autohide = 'autoHide'; over_full_screen = 'overFullScreen'; own_launcher = 'ownLauncher' }
  # '' while in the top-level keys, which all come before the first table.
  $table = ''
  foreach ($line in @(Get-Content $path -Encoding UTF8 -ErrorAction SilentlyContinue)) {
    if ($line -match '^\s*(\[\[?[^\]]+\]\]?)\s*(#.*)?$') { $table = $Matches[1]; continue }
    if ($table -eq '' -and $line -cmatch '^\s*(autohide|over_full_screen|own_launcher)\s*=\s*(true|false)\s*(#.*)?$') {
      $c[$flags[$Matches[1]]] = $Matches[2] -eq 'true'
      continue
    }
    $key = if ($table -eq '') { 'web_search' } elseif ($table -eq '[[pins]]') { 'name' } else { continue }
    if ($line -cmatch ('^\s*' + $key + '\s*=\s*(?:"((?:[^"\\]|\\.)*)"|''([^'']*)'')\s*(#.*)?$')) {
      $value = if ($null -ne $Matches[1]) { $Matches[1] -replace '\\(["\\])', '$1' } else { $Matches[2] }
      if ($key -eq 'name') { $names.Add($value) } else { $c.webSearch = $value }
    }
  }
  $c.pins = $names.ToArray()
  [pscustomobject]$c
}

# The app writes config.toml after it has handled the message: read it until $done says so, or
# give what is there after 5 s.
function Wait-Config([scriptblock]$done) {
  for ($i = 0; $i -lt 20; $i++) {
    $c = Read-Config $config
    if (& $done $c) { break }
    Start-Sleep -Milliseconds 250
  }
  $c
}

# What a QA run must never touch: the real settings (and the ones Glassbar left, which are only
# ever read), start-with-Windows, the recovery entry for the next sign-in, the Start menu
# shortcut, the Installed apps entry, and Windows' taskbar (shown or hidden, and whether
# the app holds its earlier setting).
function Fingerprint {
  $parts = [ordered]@{}
  foreach ($file in 'liquid-taskbar\config.toml', 'liquid-taskbar\state.json', 'glassbar\glassbar.json') {
    $real = Join-Path $env:APPDATA $file
    $parts[$file] = if (Test-Path $real) { (Get-FileHash $real).Hash } else { 'none' }
  }
  foreach ($file in 'liquid-taskbar\taskbar.txt', 'glassbar\taskbar.txt') {
    $parts[$file] = [string](Test-Path (Join-Path $env:APPDATA $file))
  }
  foreach ($key in 'Run', 'RunOnce') {
    $values = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\$key" -ErrorAction SilentlyContinue
    if ($values) { $parts[$key] = (($values.PSObject.Properties | Where-Object { $_.Name -notlike 'PS*' } | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ';') }
  }
  $parts['task'] = [string][bool](Get-ScheduledTask -TaskName "Glassbar ($env:USERNAME)" -ErrorAction SilentlyContinue)
  $parts['link'] = [string](Test-Path (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Glassbar.lnk'))
  $parts['uninstall'] = [string](Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glassbar')
  $tray = [QaWin]::FindWindow('Shell_TrayWnd', [NullString]::Value)
  $parts['taskbar'] = [string]($tray -ne [IntPtr]::Zero -and [QaWin]::IsWindowVisible($tray))
  $parts
}

# Messages (WM_APP + n, as messages.rs numbers them) and the dock's spot codes (ui::Spot).
$M = @{ Win = 0x8000 + 60; Click = 0x8000 + 61; Hover = 0x8000 + 62; Cmd = 0x8000 + 63; Drag = 0x8000 + 64;
        Popup = 0x8000 + 65; State = 0x8000 + 66; Wheel = 0x8000 + 67; Row = 0x8000 + 68; WinNum = 0x8000 + 69;
        Desktop = 0x8000 + 70; Point = 0x8000 + 71; Flash = 0x8000 + 81; Panels = 0x8000 + 46 }
$Spot = @{ Launcher = 1000; TaskView = 1001; Chevron = 1002; Net = 1003; Volume = 1004; Battery = 1005; Clock = 1006; Media = 1007; MediaPlay = 1008; Sofa = 1009; Control = 1010; Search = 1011; Tray = 2000 }
# The control center's and calendar's buttons (ui::tile), and how a QA message names them.
$Tile = @{ Wifi = 0; Bluetooth = 1; Mute = 2; Capture = 3; Settings = 4; Power = 5; Previous = 7; Play = 8; Next = 9; Notifications = 10; Today = 11; Sound = 13; Back = 14; Dock = 16; MoreNetwork = 21; MoreTaskbar = 22; WifiSwitch = 23 }
$PopupAs = @{ Tile = 3; Slider = 4; Month = 5; Output = 6; AppMute = 7; Power = 8; Menu = 9; Wired = 10; Wlan = 11; Setting = 12; Engine = 13; LastLook = 15; Refuse = 16 }
$Press = @{ Left = 0; Middle = 1; Right = 2; Shift = 3; Double = 4; CtrlShift = 5 }
$Cmd = @{ OpenNew = 1; Pin = 2; Close = 3; AutoHide = 22; AllDisplays = 23; Autostart = 24; Google = 26; Bing = 25; Quit = 29; DockSettings = 30 }

function Post([IntPtr]$h, [int]$msg, [int64]$w = 0, [int64]$l = 0) {
  [QaWin]::PostMessage($h, [uint32]$msg, [IntPtr]$w, [IntPtr]$l) | Out-Null
}
function Main-Post([int]$msg, [int64]$w = 0, [int64]$l = 0, [int]$wait = 300) {
  Post $script:main $msg $w $l
  Start-Sleep -Milliseconds $wait
}

function Log-Lines { @(Get-Content $log -ErrorAction SilentlyContinue) }
function Mark { $script:mark = (Log-Lines).Count }
# Log lines written since the last Mark.
function Since { @(Log-Lines | Select-Object -Skip $script:mark) }
function Logged([string]$pattern) { [bool](Since | Where-Object { $_ -match $pattern }) }

function State {
  Post $script:main $M.State
  Start-Sleep -Milliseconds 250
  $line = Log-Lines | Where-Object { $_ -match '^\s*\d+ state ' } | Select-Object -Last 1
  if ($line) { ($line -replace '^\s*\d+ state ', '') | ConvertFrom-Json } else { $null }
}
function Item-Index($s, [string]$name) {
  for ($i = 0; $i -lt $s.items.Count; $i++) { if ($s.items[$i].name -eq $name) { return $i } }
  -1
}
function Item($s, [string]$name) { $s.items | Where-Object { $_.name -eq $name } | Select-Object -First 1 }
# A left click in the pop-up at (x, y) of its panel, as the mouse would make it: in window pixels,
# so the app has to take the shadow's margin off.
function Panel-Click($s, [double]$x, [double]$y) {
  $at = Lparam ($x + $s.popup.panel[0] - $s.popup.window[0]) ($y + $s.popup.panel[1] - $s.popup.window[1])
  Post $script:popup 0x0201 1 $at
  Post $script:popup 0x0202 0 $at
  Start-Sleep -Milliseconds 700
}
function Lparam([int]$x, [int]$y) { [int64](($y -band 0xffff) * 65536 + ($x -band 0xffff)) }

$VK = @{ Enter = 0x0D; Esc = 0x1B; Back = 0x08; Down = 0x28; Up = 0x26 }
function Key([string]$k) {
  Post $script:launcher 0x0100 $VK[$k] 0
  Start-Sleep -Milliseconds 250
}
function Type-Text([string]$s) {
  foreach ($c in $s.ToCharArray()) { Post $script:launcher 0x0102 ([int]$c) 0; Start-Sleep -Milliseconds 40 }
  Start-Sleep -Milliseconds 250
}

function Shot([IntPtr]$win, [string]$name, [int]$settle = 400, [string]$dir = $Out) {
  Start-Sleep -Milliseconds $settle
  $r = New-Object QaWin+RECT
  [QaWin]::GetWindowRect($win, [ref]$r) | Out-Null
  if ($r.R - $r.L -le 0 -or $r.B - $r.T -le 0) { return }
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  # PrintWindow has no desktop behind the glass: a mid-tone wallpaper stands in for it.
  $g.Clear([System.Drawing.Color]::FromArgb(255, 58, 74, 96))
  $hdc = $g.GetHdc()
  [QaWin]::PrintWindow($win, $hdc, 2) | Out-Null
  $g.ReleaseHdc($hdc); $g.Dispose()
  $bmp.Save((Join-Path $dir "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  # Where it was on the screen, for qa\media.ps1 (it places each shot on a backdrop).
  Set-Content (Join-Path $dir "$name.rect") "$($r.L),$($r.T),$($r.R),$($r.B)"
}

$standins = New-Object System.Collections.Generic.List[System.Diagnostics.Process]
$launched = New-Object System.Collections.Generic.List[System.Diagnostics.Process]
function Standin([string]$name, [string[]]$more = @()) {
  # Start-Process joins its arguments with spaces and quotes nothing.
  $p = Start-Process $Exe -ArgumentList (@('--standin', "`"$name`"") + $more) -PassThru
  $standins.Add($p)
  for ($i = 0; $i -lt 30; $i++) {
    $h = [QaWin]::FindWindow('GlassbarStandin', $name)
    if ($h -ne [IntPtr]::Zero) { Start-Sleep -Milliseconds 300; return $h }
    Start-Sleep -Milliseconds 100
  }
  [IntPtr]::Zero
}
function Standin-Log([string]$name) { @(Get-Content (Join-Path $qaDir "standin-$name.log") -ErrorAction SilentlyContinue) }

function Start-Qa {
  $p = Start-Process $Exe -ArgumentList '--qa' -PassThru
  $launched.Add($p)
  for ($i = 0; $i -lt 50; $i++) {
    $script:main = [QaWin]::FindWindow('GlassbarQA', [NullString]::Value)
    # The dock is the last window made, a moment after the main one.
    if ($script:main -ne [IntPtr]::Zero -and [QaWin]::FindWindow('GlassbarBarQA', [NullString]::Value) -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 100
  }
  $script:bar = [QaWin]::FindWindow('GlassbarBarQA', [NullString]::Value)
  $script:launcher = [QaWin]::FindWindow('GlassbarLauncherQA', [NullString]::Value)
  $script:popup = [QaWin]::FindWindow('GlassbarPopupQA', [NullString]::Value)
  $p
}

# Only what this run started.
function Stop-All {
  foreach ($s in @($standins) + @($launched)) { if (-not $s.HasExited) { $s.Kill() } }
  $standins.Clear()
  $launched.Clear()
}

# ---------------------------------------------------------------- start
$before = Fingerprint
$script:interactive = [QaWin]::GetForegroundWindow() -ne [IntPtr]::Zero
Remove-Item -Recurse -Force $qaDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $qaDir | Out-Null
# The settings the checks start from: auto-hide on (not the default; O2 and C2 turn it off), and
# the app's own panels (the default; with them off, the status buttons and the clock press
# Windows' keys instead of opening the pages checked here. C29 turns them off for a moment).
Set-Content $config -Encoding ascii -Value 'autohide = true', 'glass_panels = true'
# A crash in a check must not leave the app running (the body is not indented, to keep it as it was).
try {
$app = Start-Qa
Start-Sleep -Milliseconds 1500
$first = Log-Lines | Where-Object { $_ -match 'first frame (\d+) ms' } | Select-Object -First 1
$ms = if ($first -match 'first frame (\d+) ms') { [int]$Matches[1] } else { 99999 }
Check 'S1 starts, first frame under 1 s' ($ms -lt 1000) "$ms ms"
Check 'S2 the dock is up' ($script:bar -ne [IntPtr]::Zero -and [QaWin]::IsWindowVisible($script:bar))
# A cold Start-menu scan has taken 35 s.
for ($i = 0; $i -lt 480 -and -not (Log-Lines | Where-Object { $_ -match 'start menu: \d+ apps' }); $i++) { Start-Sleep -Milliseconds 250 }
$apps = (Log-Lines | Where-Object { $_ -match 'start menu: (\d+) apps' } | Select-Object -Last 1) -replace '.*start menu: (\d+) apps.*', '$1'
Check 'S3 the Start menu is read' ([int]"$apps" -gt 0) "$apps apps"

# ---------------------------------------------------------------- dock
$notes = Standin 'Notes' @('--tray', '--icon', "$env:windir\System32\notepad.exe")
$mail = Standin 'Mail' @('--aumid', 'Glassbar.QA.Mail', '--icon', '"C:\Program Files\Windows Mail\wab.exe"')
Start-Sleep -Milliseconds 500
$s = State
Check 'D1 open windows get buttons' ((Item $s 'Notes') -and (Item $s 'Mail')) (($s.items | ForEach-Object { $_.name }) -join ', ')
$notes2 = Standin 'Notes 2' @('--icon', "$env:windir\System32\notepad.exe")
$s = State
Check 'D2 windows of one program share a button; an app ID keeps its own' ((Item $s 'Notes').windows -eq 2 -and (Item $s 'Mail').windows -eq 1 -and -not (Item $s 'Notes 2')) "Notes $((Item $s 'Notes').windows), Mail $((Item $s 'Mail').windows)"
Check 'D3 buttons have icons' (@($s.items | Where-Object { -not $_.icon }).Count -eq 0)
Shot $script:bar 'dock'

$ni = Item-Index $s 'Notes'
$was = Front
Mark; Main-Post $M.Click $ni $Press.Left 700
$s = State
$front = Front
Check-Focus 'D4 a click brings the window forward' ((Logged 'action activate Notes') -and (Item $s 'Notes').active) '' ((Logged 'action activate Notes') -and $front -notin $notes, $notes2)
$firstWin = (Since | Where-Object { $_ -match 'action activate Notes (\d)' } | Select-Object -Last 1) -replace '.*Notes (\d).*', '$1'
$tapped = Logged 'action focus-tap'
Mark; Main-Post $M.Click $ni $Press.Left 700
$nextWin = (Since | Where-Object { $_ -match 'action activate Notes (\d)' } | Select-Object -Last 1) -replace '.*Notes (\d).*', '$1'
Check-Focus 'D5 a click on the window in front goes to its next window' ($firstWin -ne $nextWin -and $nextWin -ne '') "window $firstWin, then $nextWin" ((Logged 'action activate Notes') -and ($front -notin $notes, $notes2 -or ($tapped -and $front -eq $was)))

$mi = Item-Index (State) 'Mail'
Mark; Main-Post $M.Click $mi $Press.Left 700
$asked = Logged 'action activate Mail'
$front = Front
Mark; Main-Post $M.Click $mi $Press.Left 700
Check-Focus 'D6 a click on a single window in front minimizes it' ((Logged 'action minimize Mail') -and ((Standin-Log 'Mail') -contains 'minimized')) '' ($asked -and $front -ne $mail -and (Logged 'action activate Mail'))

Post $mail $M.Flash
Start-Sleep -Milliseconds 700
$s = State
Check 'D7 a window asking for attention flashes its button' ((Item $s 'Mail').flashing)
Mark; Main-Post $M.WinNum ($mi + 1) 0 700
$s = State
Check-Focus 'D8 Win+number opens that button' ((Logged 'action activate Mail') -and -not (Item $s 'Mail').flashing) '' ((Logged 'action activate Mail') -and (Front) -ne $mail)

Mark; Main-Post $M.Click $mi $Press.Middle
Check 'D9 middle click opens a new window' (Logged 'action launch')
Mark; Main-Post $M.Click $mi $Press.CtrlShift
Check 'D10 Ctrl+Shift+click runs as administrator' (Logged 'action launch-admin')
$s = State
Mark; Main-Post $M.Click $Spot.Sofa $Press.Left
Check 'D11 the Sofa button opens Sofa' ($s.sofa.shown -and (Logged 'action launch.*Sofa\.exe'))

# Previews: hover, then close one window from its preview.
Main-Post $M.Hover $ni 0 600
$s = State
Check 'P-1 hovering shows each window''s preview' ($s.popup.previews.Count -eq 2) (($s.popup.previews) -join ', ')
Shot $script:popup 'previews'
$at = [array]::IndexOf(@($s.popup.previews), 'Notes 2')
Mark; Main-Post $M.Popup $at 1 900
$s = State
Check 'P-2 a preview''s close button closes that window' ((Standin-Log 'Notes 2') -contains 'close' -and (Item $s 'Notes').windows -eq 1)
Main-Post $M.Hover 9999 0
Main-Post $M.Hover $Spot.Launcher 0 600
Shot $script:popup 'label'
Main-Post $M.Hover 9999 0

# Menu, pinning, reordering.
$s = State; $ni = Item-Index $s 'Notes'
Main-Post $M.Click $ni $Press.Right
$s = State
$texts = @($s.menu | ForEach-Object { $_.text })
Check 'M1 a button''s menu: new window, pin, close' (($texts -contains 'Notes') -and ($texts -contains 'Pin to dock') -and ($texts -contains 'Close window')) ($texts -join ' / ')
Check 'M5 menus are Glassbar''s own glass, not Windows'' menus' (@($s.popup.menu).Count -ge 3) "$($s.popup | ConvertTo-Json -Compress)"
Shot $script:popup 'menu'
Main-Post $M.Cmd $Cmd.Pin
$s = State
$pins = @((Read-Config $config).pins)
Check 'M2 pinning saves the pin' ((Item $s 'Notes').pinned -and $pins.Count -eq 1)
$mi = Item-Index $s 'Mail'
Main-Post $M.Click $mi $Press.Right
Main-Post $M.Cmd $Cmd.Pin
$s = State
Check 'M3 pinned buttons come first, in pin order' ($s.items[0].name -eq 'Notes' -and $s.items[1].name -eq 'Mail' -and $s.items[1].pinned)
Main-Post $M.Drag 0 1
$s = State
$pins = @((Read-Config $config).pins)
Check 'M4 dragging reorders pins, and the order is saved' ($s.items[0].name -eq 'Mail' -and $pins[0] -eq 'Mail') ($pins -join ', ')

# The first and last row of a preview strip and of a menu, clicked near their far edges: a click
# that forgot the window's margin would land on the next row, or on nothing. A button of its own
# with two windows, closed by the menu's last row.
$rowsA = Standin 'Rows A' @('--aumid', 'Glassbar.QA.Rows')
$rowsB = Standin 'Rows B' @('--aumid', 'Glassbar.QA.Rows')
Start-Sleep -Milliseconds 500
$s = State
$ri = $s.items.Count - 1
$k = [QaWin]::GetDpiForWindow($script:popup) / 96.0
$picked = @()
# A card is 236 DIP wide, 4 DIP in from the panel's edge.
foreach ($right in 237, 473) {
  Main-Post $M.Hover 9999 0
  Main-Post $M.Hover $ri 0 600
  $s = State
  Mark; Panel-Click $s ($right * $k) ($s.popup.panel[3] - 7 * $k)
  $picked += (Since | Where-Object { $_ -match 'popup click Window\((\d+)\)' } | Select-Object -First 1) -replace '.*popup click Window\((\d+)\).*', '$1'
}
$want = @("$([int64]$rowsA)", "$([int64]$rowsB)")
Check 'M7 a preview''s first and last card take their click' ($picked.Count -eq 2 -and $picked[0] -ne $picked[1] -and $picked[0] -in $want -and $picked[1] -in $want) "clicked $($picked -join ', '), windows $($want -join ', ')"
Main-Post $M.Hover 9999 0
# A menu's rows are 34 DIP high, 6 DIP in from the panel's top and bottom.
Main-Post $M.Click $ri $Press.Right
$s = State
Mark; Panel-Click $s ($s.popup.panel[2] / 2) ((6 + 34 - 3) * $k)
$firstRow = Logged 'popup click Menu\(0\)'
Main-Post $M.Click $ri $Press.Right
$s = State
$last = @($s.menu).Count - 1
Mark; Panel-Click $s ($s.popup.panel[2] / 2) ($s.popup.panel[3] - (6 + 3) * $k)
Check 'M7 a menu''s first and last row take their click' ($firstRow -and (Logged "popup click Menu\($last\)") -and (Standin-Log 'Rows A') -contains 'close') "last row $last"

# ---------------------------------------------------------------- tray
$s = State
$tip = @($s.tray | Where-Object { $_.tip -eq 'Notes tray' })
Check 'T1 a program''s tray icon appears on the dock' ($tip.Count -eq 1)
$shown = @($s.tray | Where-Object { $_.shown })
$ti = [array]::IndexOf(@($shown | ForEach-Object { $_.tip }), 'Notes tray')
if ($ti -ge 0) {
  Mark; Main-Post $M.Click ($Spot.Tray + $ti) $Press.Left 700
  Check 'T2 clicking a tray icon tells its program' (@(Standin-Log 'Notes' | Where-Object { $_ -match '^tray message' }).Count -gt 0) ((Standin-Log 'Notes') -join '; ')
} else {
  Main-Post $M.Click $Spot.Chevron $Press.Left 500
  $s = State
  Check 'T3 hidden tray icons are behind the arrow' ($s.popup.overflow -ge 1)
  Shot $script:popup 'overflow'
  Main-Post $M.Click $Spot.Chevron $Press.Left 300
}

# ---------------------------------------------------------------- status and system buttons
Mark; Main-Post $M.Click $Spot.Control $Press.Left 600
$s = State
$cc = $s.popup.control
Check 'B1 the quick settings button opens the control center' ($cc -and $cc.network -eq 'Home' -and @($cc.tiles).Count -ge 8) "tiles $(@($cc.tiles) -join ',')"
Check 'B5 the control center has no small tiles (microphone, stay awake, dark mode, project)' (-not (@($cc.tiles) | Where-Object { $_ -ge 17 -and $_ -le 20 })) "tiles $(@($cc.tiles) -join ',')"
Shot $script:popup 'control'
# The network and speaker icons open their own pages; from one page another button turns to its
# page in one click, and only that button shows as on.
Main-Post $M.Click $Spot.Control $Press.Left 400
Main-Post $M.Click $Spot.Net $Press.Left 600
$s = State
Check 'B7 the network icon opens the network page' ($null -ne $s.popup.network -and $s.pageSpot -eq $Spot.Net) "$($s.popup | ConvertTo-Json -Compress -Depth 3) on $($s.pageSpot)"
Main-Post $M.Click $Spot.Volume $Press.Left 600
$s = State
Check 'B8 from the network page, one click on the speaker turns to the sound page' ($null -ne $s.popup.sound -and $s.pageSpot -eq $Spot.Volume) "$($s.popup | ConvertTo-Json -Compress -Depth 3) on $($s.pageSpot)"
Main-Post $M.Click $Spot.Control $Press.Left 600
$s = State
Check 'B9 the quick settings button turns it to the quick settings, no Back needed' ($null -ne $s.popup.control -and $s.pageSpot -eq $Spot.Control) "$($s.popup.Keys) on $($s.pageSpot)"
Main-Post $M.Click $Spot.Control $Press.Left 400
$s = State
Check 'B10 a second click on the same button closes it' ($null -eq $s.popup)
Main-Post $M.Click $Spot.Control $Press.Left 600
Mark; Main-Post $M.Popup $Tile.Bluetooth $PopupAs.Tile 400
$s = State
Check 'C4 the Bluetooth tile switches the radio' ((Logged 'action radio Bluetooth on') -and $s.popup.control.bluetooth -eq $true)
Mark; Main-Post $M.Popup 25 $PopupAs.Slider 300
$s = State
Check 'C5 the volume slider sets the volume' ((Logged 'action set-volume 25') -and $s.popup.control.volume -eq 25)
Mark; Main-Post $M.Popup (1000 + 40) $PopupAs.Slider 300
Check 'C6 the brightness slider sets the brightness' (Logged 'action brightness 40')
Mark; Main-Post $M.Popup $Tile.Mute $PopupAs.Tile 300
$s = State
Check 'C7 mute' ((Logged 'action mute') -and $s.popup.control.muted -eq $true)
Main-Post $M.Popup $Tile.Mute $PopupAs.Tile 300
$s = State
Check 'C7 a second click unmutes' ($s.popup.control.muted -eq $false -and $s.popup.control.volume -eq 25)
Mark; Main-Post $M.Popup $Tile.Play $PopupAs.Tile 300
$s = State
Check 'C8 play and pause what is playing' ((Logged 'action media toggle') -and $s.playing.playing -eq $false)
Mark; Main-Post $M.Click $Spot.Volume $Press.Left 500
$s = State
$snd = $s.popup.sound
Check 'C13 the speaker opens the sound panel' ($snd -and @($snd.outputs).Count -eq 3 -and $snd.default -eq 'Speakers' -and @($snd.apps).Count -eq 3 -and $snd.apps[0].name -eq 'System sounds') "outputs $(@($snd.outputs) -join ','); apps $(@($snd.apps | ForEach-Object { $_.name }) -join ',')"
Shot $script:popup 'sound'
Mark; Main-Post $M.Popup 1 $PopupAs.Output 300
$s = State
Check 'C14 picking an output makes it the default' ((Logged 'action output Headphones') -and $s.popup.sound.default -eq 'Headphones') "$($s.popup.sound.default)"
Mark; Main-Post $M.Popup (17 * 1000 + 30) $PopupAs.Slider 300
$s = State
Check 'C15 an app''s slider sets its volume' ((Logged 'action app-volume Music 30') -and $s.popup.sound.apps[1].volume -eq 30)
Mark; Main-Post $M.Popup 1 $PopupAs.AppMute 300
$s = State
Check 'C16 an app''s mute button' ((Logged 'action app-mute Music on') -and $s.popup.sound.apps[1].muted -eq $true)
$s = State
Check 'C17 the sound panel stands alone: no back arrow' ($null -ne $s.popup.sound -and -not $s.popupBack)
Mark; Main-Post $M.Popup 60 $PopupAs.Slider 300
$s = State
Check 'C24 the sound panel has the volume slider too' ((Logged 'action set-volume 60') -and $s.popup.sound.volume -eq 60) "$($s.popup.sound.volume)"
Mark; Main-Post $M.Wheel 100000 120
$s = State
Check 'C25 the wheel over a panel''s slider moves it' ((Logged 'action set-volume 62') -and $s.popup.sound.volume -eq 62) "$($s.popup.sound.volume)"
Main-Post $M.Popup $Tile.Mute $PopupAs.Tile 300
Mark; Main-Post $M.Wheel 100000 -120
Main-Post $M.Wheel $Spot.Volume -120
Main-Post $M.Wheel 100018 -120
$s = State
Check 'C26b turning down while muted changes nothing' ($s.popup.sound.muted -and $s.popup.sound.volume -eq 62 -and $s.popup.sound.apps[2].muted -and -not (Logged 'action (set-volume|app-volume Browser)')) "$($s.popup | ConvertTo-Json -Compress -Depth 4)"
Main-Post $M.Popup $Tile.Mute $PopupAs.Tile 300
# The network panel: wired adapters and Wi-Fi networks, switched here.
Main-Post $M.Click $Spot.Net $Press.Left 500
$s = State
$net = $s.popup.network
Check 'N1 the network icon opens the network panel: wired and Wi-Fi, no back arrow' ((-not $s.popupBack) -and $net -and @($net.wired).Count -eq 1 -and @($net.wlans).Count -eq 4 -and $net.wlans[0].connected) "$($net | ConvertTo-Json -Compress -Depth 4)"
Shot $script:popup 'network'
Mark; Main-Post $M.Popup 0 $PopupAs.Wired 300
$s = State
Check 'N2 the wired switch turns the adapter off' ((Logged 'action wired Ethernet off') -and $s.popup.network.wired[0].enabled -eq $false)
Main-Post $M.Popup 0 $PopupAs.Wired 300
Mark; Main-Post $M.Popup 1 $PopupAs.Wlan 400
$s = State
Check 'N3 a saved Wi-Fi network is joined from the page' ((Logged 'action wifi-join Studio') -and $s.popup.network.wlans[1].connected)
# The made-up "Cafe" stays joining until its last look is sent.
$cafe = [array]::IndexOf(@($s.popup.network.wlans.ssid), 'Cafe')
Main-Post $M.Popup $cafe $PopupAs.Wlan 300
$s = State
Check 'N5 a clicked network says it is being joined' ($s.popup.network.join.ssid -eq 'Cafe' -and -not $s.popup.network.join.failed)
Shot $script:popup 'network-connecting'
Main-Post $M.Hover 9999 0
Main-Post $M.Click $Spot.Net $Press.Left 500
$s = State
Check 'N5b a page opened again still says it is being joined' ($s.popup.network.join.ssid -eq 'Cafe' -and -not $s.popup.network.join.failed)
Main-Post $M.Popup 0 $PopupAs.LastLook 300
$s = State
Check 'N6 at the last look it could not connect' ($s.popup.network.join.failed)
Shot $script:popup 'network-failed'
Mark; Main-Post $M.Popup $cafe $PopupAs.Wlan 400
Check 'N7 a second click opens Windows'' Wi-Fi settings' (Logged 'action open ms-settings:network-wifi$')
Main-Post $M.Click $Spot.Net $Press.Left 500
Main-Post $M.Popup 0 $PopupAs.Wired 300
Main-Post $M.Popup 0 $PopupAs.Refuse 300
$s = State
Check 'N8 a refused wired switch says so; a page opened again had forgotten the failure' ($s.popup.network.refused -eq 'Ethernet' -and $null -eq $s.popup.network.join)
Shot $script:popup 'network-refused'
Mark; Main-Post $M.Popup $Tile.WifiSwitch $PopupAs.Tile 300
Check 'N4 the page''s Wi-Fi switch turns the radio' (Logged 'action radio Wifi off')
Main-Post $M.Popup $Tile.WifiSwitch $PopupAs.Tile 300
Main-Post $M.Click $Spot.Control $Press.Left 500
$s = State
Check 'C23 the control center''s Wi-Fi and Bluetooth tiles are plain switches (no arrows into other panels)' ($null -ne $s.popup.control -and -not (@($s.popup.control.tiles) | Where-Object { $_ -in 6, 12, 13 })) "tiles $(@($s.popup.control.tiles) -join ',')"
# The dock page, from the dock's menu (Dock settings).
Main-Post $M.Cmd $Cmd.DockSettings 0 400
$s = State
Check 'O1 Dock settings opens the dock page' ($s.popup.dock.switches -eq 4 -and $s.popup.dock.engines -eq 4) "$($s.popup | ConvertTo-Json -Compress)"
Shot $script:popup 'dock-settings'
Main-Post $M.Popup 0 $PopupAs.Setting 400
$set = Read-Config $config
$s = State
Check 'O2 Always show the dock is a switch on the page, saved' ($set.autoHide -eq $false -and $null -ne $s.popup.dock)
Main-Post $M.Popup 0 $PopupAs.Setting 400
Main-Post $M.Popup 2 $PopupAs.Engine 300
$set = Read-Config $config
Check 'O3 the web search engine is picked on the page' ($set.autoHide -eq $true -and $set.webSearch -match 'duckduckgo') "$($set | ConvertTo-Json -Compress)"
Main-Post $M.Popup 0 $PopupAs.Engine 300
Main-Post $M.Popup 3 $PopupAs.Setting 300
$set = Read-Config $config
Check 'O4 Show over full-screen windows is a switch on the page, saved' ($set.overFullScreen -eq $true -and $null -ne $s.popup.dock)
Main-Post $M.Popup 3 $PopupAs.Setting 300
# Always show rebuilds the docks (WM_SCREENS): the dock's window is a new one now.
$script:bar = [QaWin]::FindWindow('GlassbarBarQA', [NullString]::Value)
Main-Post $M.Popup $Tile.Back $PopupAs.Tile 300
Main-Post $M.Popup $Tile.Power $PopupAs.Tile 300
$s = State
Check 'C19 power opens a page of five' ($s.popup.power.back -eq $true -and $s.popup.power.rows -eq 5) "$($s.popup.power | ConvertTo-Json -Compress)"
Shot $script:popup 'power'
Mark; Main-Post $M.Popup 2 $PopupAs.Power 300
$s = State
Check 'C20 a power row does it and everything goes away' ((Logged 'action power Sleep') -and $null -eq $s.popup)
Main-Post $M.Click $Spot.Control $Press.Left 400
Mark; Main-Post $M.Click $Spot.Control $Press.Left 400
$s = State
Check 'C9 a second click closes the control center' ($null -eq $s.popup)
Main-Post $M.Click $Spot.Control $Press.Left 400
Main-Post $M.Win 0 0 400
$s = State
Check 'C18 Start with the control center open closes it, without opening the search' ($null -eq $s.popup -and -not $s.launcher.open)
# ---------------------------------------------------------------- Win+A, Win+N and the window
# The hook is not set in a QA run: the message it would post is posted here.
Main-Post $M.Panels 0 0 800
$s = State
$opened = $null -ne $s.popup.control
if ($opened) {
  $p = @($s.popup.panel); $w = @($s.popup.window)
  $k = [QaWin]::GetDpiForWindow($script:popup) / 96.0
  $room = [math]::Round(20 * $k)
  $screen = [QaWin]::Screen($script:popup)
  $real = [QaWin]::Window($script:popup)
  # The dock's window is `room` taller than the dock, on its inner side (the dock is at the
  # bottom here).
  $dockTop = [QaWin]::Window($script:bar).T + $room
  # Left, top, right, bottom.
  $sides = @(($p[0] - $w[0]), ($p[1] - $w[1]), ($w[0] + $w[2] - $p[0] - $p[2]), ($w[1] + $w[3] - $p[1] - $p[3]))
  $inside = $p[0] -ge $screen.L -and $p[1] -ge $screen.T -and ($p[0] + $p[2]) -le $screen.R -and ($p[1] + $p[3]) -le $screen.B
  $margins = -not ($sides | Where-Object { $_ -lt 0 -or $_ -gt $room }) -and $w[2] -gt $p[2] -and $w[3] -gt $p[3]
  $same = $real.L -eq $w[0] -and $real.T -eq $w[1] -and ($real.R - $real.L) -eq $w[2] -and ($real.B - $real.T) -eq $w[3]
  Check 'C27 the panel stays on its screen; its window adds at most 20 DIP a side and stops at the dock' ($inside -and $margins -and $same -and ($w[1] + $w[3]) -le $dockTop) "panel $($p -join ','); window $($w -join ','); dock from $dockTop; scale $k"
  # A click in the margin above the panel: not the panel's to take (the hit test), and a mouse
  # message there all the same presses nothing.
  $x = [int]($p[0] + $p[2] / 2)
  $above = [QaWin]::HitTest($script:popup, $x, [int](($p[1] + $w[1]) / 2))
  $within = [QaWin]::HitTest($script:popup, $x, [int]($p[1] + $p[3] / 2))
  Mark; Panel-Click $s ($p[2] / 2) (-$sides[1] / 2)
  $s = State
  Check 'C28 a click in the margin presses nothing' ($sides[1] -gt 0 -and $above -eq -1 -and $within -eq 1 -and -not (Logged 'popup click') -and $null -ne $s.popup.control) "hit test $above in the margin, $within in the panel"
} else {
  Check 'C27 the panel stays on its screen; its window adds at most 20 DIP a side and stops at the dock' $false 'no panel'
  Check 'C28 a click in the margin presses nothing' $false 'no panel'
}
Main-Post $M.Panels 0 0 600
$s = State
Check 'C25 Win+A''s message opens the control center, again closes it' ($opened -and $null -eq $s.popup)
Main-Post $M.Panels 1 0 800
$s = State
$opened = $null -ne $s.popup.calendar
Main-Post $M.Panels 1 0 600
$s = State
Check 'C26 Win+N''s message opens the calendar, again closes it' ($opened -and $null -eq $s.popup)
# ---------------------------------------------------------------- controller (pad::WM_PAD)
$Pad = @{ Msg = 0x8000 + 32; Guide = 1; A = 2; B = 4; Left = 8; Right = 16; Up = 32; Down = 64; Menu = 128 }
Main-Post $Pad.Msg $Pad.Guide 0 300
$s = State
Check 'G1 the PS button puts a focus ring on the dock' ($null -ne $s.pad) "$($s.pad)"
Shot $script:bar 'dock-controller'
$first = $s.pad
Main-Post $Pad.Msg $Pad.Right 0 200
$s = State
Check 'G2 the d-pad moves the ring' ($null -ne $s.pad -and $s.pad -ne $first) "$first -> $($s.pad)"
for ($k = 0; $k -lt 8 -and $s.pad -ge 1000; $k++) { Main-Post $Pad.Msg $Pad.Right 0 150; $s = State }
Mark; Main-Post $Pad.Msg $Pad.A 0 400
$s = State
Check 'G3 cross presses the app the ring is on and the ring goes' ((Logged 'click Item\(\d+\) Left') -and $null -eq $s.pad)
Main-Post $Pad.Msg $Pad.Guide 0 300
Main-Post $Pad.Msg $Pad.B 0 300
$s = State
Check 'G4 circle puts the dock away' ($null -eq $s.pad)
Main-Post $Pad.Msg $Pad.Menu 0 400
Main-Post $Pad.Msg $Pad.Down 0 200
$s = State
$sel = $s.launcher.sel
Main-Post $Pad.Msg $Pad.B 0 300
$s2 = State
Check 'G5 options opens the launcher, the d-pad moves in it, circle closes it' ($sel -eq 1 -and -not $s2.launcher.open) "sel $sel"
Mark; Main-Post $M.Click $Spot.Clock $Press.Left 600
$s = State
Check 'B2 the clock opens the calendar' ($s.popup.calendar -and $s.popup.calendar.title -eq 'December 2026') "$($s.popup.calendar.title)"
Shot $script:popup 'calendar'
Main-Post $M.Popup 2 $PopupAs.Month 300
$s = State
Check 'C10 the calendar moves to the next month' ($s.popup.calendar.month -eq 1 -and $s.popup.calendar.title -eq 'January 2027') "$($s.popup.calendar.title)"
Mark; Main-Post $M.Popup $Tile.Notifications $PopupAs.Tile 300
Check 'C11 notifications are one click away' (Logged 'action open ms-actioncenter:$')
Mark; Main-Post $M.Click $Spot.MediaPlay $Press.Left 300
Check 'C12 the dock''s play button plays and pauses' (Logged 'action media toggle')
Mark; Main-Post $M.Wheel $Spot.Volume 120
Check 'B3 the wheel over volume changes it' (Logged 'action volume \+')
$s = State
Check 'B17 the tooltip then says the new volume' ($s.popup.label -match 'Volume \d+%') "$($s.popup.label)"
Mark; Main-Post $M.Wheel $Spot.Media 120
Check 'B15 the wheel up over what is playing turns that app up' ((Logged 'action app-volume Spotify \+2$') -and -not (Logged 'action volume '))
Mark; Main-Post $M.Wheel $Spot.Media -120
Check 'B16 the wheel down over what is playing turns that app down' ((Logged 'action app-volume Spotify -2$') -and -not (Logged 'action volume '))
$s = State
Check 'B18 the tooltip then names the app and its level' ($s.popup.label -match '^Spotify .+ Volume 50%$') "$($s.popup.label)"
Mark; Main-Post $M.Wheel $Spot.Volume 60
$half = Logged 'action volume '
Main-Post $M.Wheel $Spot.Volume 60
Check 'B19 two half notches make one' ((-not $half) -and (Logged 'action volume \+2$'))
$s = State
Check 'B4 the dock begins with Start, Search and Task View' ((@($s.spots | Select-Object -First 3) -join ',') -eq "$($Spot.Launcher),$($Spot.Search),$($Spot.TaskView)") "$(@($s.spots) -join ',')"
Main-Post $M.Click $Spot.Launcher $Press.Left 600
$s = State
Main-Post $M.Click $Spot.Launcher $Press.Left 400
$s2 = State
Check 'B11 a click on Start opens the launcher, a second click closes it' ($s.launcher.open -and -not $s2.launcher.open)
Mark; Main-Post $M.Click $Spot.Launcher $Press.Right
Check 'B12 a right click on Start opens Windows'' quick link menu (Win+X)' (Logged 'action keys \[91, 88\]')
Mark; Main-Post $M.Desktop
Check 'B6 show desktop' (Logged 'action keys \[91, 68\]')

# A maximized window in front: the always-shown dock stays up.
[void][QaWin]::ShowWindow($notes, 3)
Start-Sleep -Milliseconds 900
$s = State
Check-Focus 'B13 a maximized window in front leaves the dock up' ([QaWin]::IsZoomed($notes) -and (Front) -eq $notes -and $s.docks[0].shown) "$($s.docks | ConvertTo-Json -Compress)" ([QaWin]::IsZoomed($notes) -and (Front) -ne $notes -and $s.docks[0].shown)
[void][QaWin]::ShowWindow($notes, 9)
Start-Sleep -Milliseconds 900

# ---------------------------------------------------------------- launcher
Mark; Main-Post $M.Win 0 0 600
$s = State
Check 'L1 the Windows key opens the launcher with every app' ($s.launcher.open -and ($s.launcher.sections -contains 'All apps') -and $s.launcher.rows.Count -gt 0)
$fg = [QaWin]::GetForegroundWindow()
Check-Focus 'L2 the search box has the keyboard' ($fg -eq $script:launcher) '' ($s.launcher.open -and (Logged 'action focus-tap'))
Shot $script:launcher 'launcher'
Type-Text 'calc'
$s = State
Check 'L3 typing finds an app' ($s.launcher.rows[0].name -match 'Calculator' -and $s.launcher.rows[0].kind -eq 'App') "$($s.launcher.rows[0].name)"
Shot $script:launcher 'launcher-search'
Mark; Key Enter
$s = State
Check 'L4 Enter opens the top result and closes the launcher' ((Logged 'launcher run Calculator') -and (Logged 'action launch') -and -not $s.launcher.open)
Main-Post $M.Win
$s = State
Check 'L5 apps opened lately come first' ($s.launcher.sections -contains 'Recent' -and $s.launcher.rows[0].name -match 'Calculator')
Type-Text 'bluetooth'
$s = State
Check 'L6 Settings pages are found' (@($s.launcher.rows | Where-Object { $_.kind -eq 'Settings' }).Count -gt 0) "$($s.launcher.rows[0].name)"
Key Back; Key Back
Check 'L7 Backspace edits the search' ((State).launcher.query -eq 'bluetoo')
Main-Post $M.Win; Main-Post $M.Win
Type-Text '2+3*4'
$s = State
Check 'L8 sums are worked out' ($s.launcher.rows[0].kind -eq 'Copy result' -and $s.launcher.rows[0].name -match '14') "$($s.launcher.rows[0].name)"
Mark; Key Enter
Check 'L9 Enter copies the result' (Logged 'action copy 14')
Main-Post $M.Win
Type-Text 'zqxv report'
$s = State
$kinds = @($s.launcher.rows | ForEach-Object { $_.kind })
Check 'L10 search can go on in Windows'' file search and the web' (($kinds -contains 'Files') -and ($kinds -contains 'Web')) ($kinds -join ', ')
Main-Post $M.Win; Main-Post $M.Win
Type-Text 'notepad'
Main-Post $M.Row 0 1
$s = State
$texts = @($s.menu | ForEach-Object { $_.text })
Check 'L11 an app''s menu offers pinning and administrator' (($texts -contains 'Pin to dock') -and ($texts -contains 'Run as administrator')) ($texts -join ' / ')
Main-Post $M.Cmd $Cmd.Pin
Key Esc
$s = State
Check 'L12 Esc closes the launcher; the pinned app is on the dock' (-not $s.launcher.open -and @($s.items | Where-Object { $_.pinned -and $_.name -match 'Notepad' }).Count -eq 1)

# ---------------------------------------------------------------- settings
# A right click on Task View is the dock's menu alone, not Task View too.
Mark; Main-Post $M.Click $Spot.TaskView $Press.Right
$s = State
Check 'M6 a right click on the dock''s free space shows only its menu' ((@($s.menu).Count -ge 3) -and -not (Logged 'action keys')) "$(@($s.menu).Count) rows"
Main-Post $M.Click $Spot.Clock $Press.Right
$s = State
$texts = @($s.menu | ForEach-Object { $_.text })
Check 'C1 the dock''s menu: Task Manager, Dock settings, Quit, no Taskbar settings' (($texts -contains 'Task Manager') -and -not ($texts -contains 'Taskbar settings') -and ($texts -contains 'Quit Glassbar')) ($texts -join ' / ')
Check 'C21 the dock''s menu: Always show the dock and Dock settings' (($texts -contains 'Always show the dock') -and ($texts -contains 'Dock settings')) ($texts -join ' / ')
Shot $script:popup 'menu-dock'
Main-Post $M.Cmd $Cmd.DockSettings 400
$s = State
Check 'C22 Dock settings opens the dock page' ($null -ne $s.popup.dock)
Main-Post $M.Click $Spot.Clock $Press.Left 300
Main-Post $M.Click $Spot.Clock $Press.Left 300
Main-Post $M.Click $Spot.Clock $Press.Right
Main-Post $M.Cmd $Cmd.AutoHide
Main-Post $M.Click $Spot.Clock $Press.Right
Main-Post $M.Cmd $Cmd.Google
$set = Wait-Config { param($c) $c.autoHide -eq $false -and $c.webSearch -match 'google' }
# Auto-hide is on here (seeded, and toggled twice by O2 and O3): this toggle turns it off.
Check 'C2 settings are saved' ($set.autoHide -eq $false -and $set.webSearch -match 'google')
Main-Post $M.Click $Spot.Clock $Press.Right
Main-Post $M.Cmd $Cmd.AutoHide
Check 'C3 a setting turns back on' ((Wait-Config { param($c) $c.autoHide -eq $true }).autoHide -eq $true)

# The panels off, as a person turns them off: in the QA folder's config.toml, read again at once.
function Set-Panels([string]$value) {
  $text = [IO.File]::ReadAllText($config) -replace '(?m)^glass_panels\s*=\s*(true|false)', "glass_panels = $value"
  [IO.File]::WriteAllText($config, $text)
  for ($i = 0; $i -lt 20; $i++) {
    if ("$((State).settings.glassPanels)" -eq $value) { return $true }
    Start-Sleep -Milliseconds 250
  }
  $false
}
$off = Set-Panels 'false'
Mark; Main-Post $M.Click $Spot.Clock $Press.Left 600
$keys = Logged 'action keys \[91, 78\]'
Main-Post $M.Panels 0 0 600
$s = State
Main-Post $M.Panels 1 0 600
$s2 = State
Check 'C29 with glass_panels = false the clock presses Windows'' keys and Win+A, Win+N messages do nothing' ($off -and $keys -and $null -eq $s.popup -and $null -eq $s2.popup)
Set-Panels 'true' | Out-Null

# ---------------------------------------------------------------- closing windows
$s = State; $ni = Item-Index $s 'Notes'
Main-Post $M.Click $ni $Press.Right
Main-Post $M.Cmd $Cmd.Close 900
$s = State
Check 'W1 Close window closes it; the pin stays' ((Standin-Log 'Notes') -contains 'close' -and (Item $s 'Notes').windows -eq 0 -and (Item $s 'Notes').pinned)
Main-Post $M.Click (Item-Index $s 'Notes') $Press.Right
Main-Post $M.Cmd $Cmd.Pin
$s = State
Check 'W2 unpinning a closed app removes its button' (-not (Item $s 'Notes'))

# ---------------------------------------------------------------- performance
Start-Sleep -Seconds 2
$app.Refresh()
$cpu0 = $app.TotalProcessorTime.TotalMilliseconds
Start-Sleep -Seconds 5
$app.Refresh()
$idle = ($app.TotalProcessorTime.TotalMilliseconds - $cpu0) / 5000 * 100 / [Environment]::ProcessorCount
$mb = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
# The dock is always shown in a QA run: about 75 MB then, 54 MB hidden (QA.md).
Check 'F1 private memory under 90 MB, dock shown' ($mb -lt 90) "$mb MB"
Check 'F2 idle CPU under 0.5 %' ($idle -lt 0.5) ("{0:N2} %" -f $idle)
# The graphics driver keeps a pool of threads in every program that draws, as many as it likes:
# they are told apart by the module they started in, and not counted.
$drivers = @($app.Modules | Where-Object { $_.FileName -like '*\DriverStore\*' } | ForEach-Object { , @($_.BaseAddress.ToInt64(), ($_.BaseAddress.ToInt64() + $_.ModuleMemorySize)) })
$own = @($app.Threads | Where-Object { $a = [QaThread]::Start($_.Id); -not ($drivers | Where-Object { $a -ge $_[0] -and $a -lt $_[1] }) }).Count
Check 'F3 threads, without the graphics driver''s' ($own -le 10) "$own, $($app.Threads.Count) with them"

# ---------------------------------------------------------------- quitting
Mark; Main-Post $M.Click $Spot.Clock $Press.Right
Main-Post $M.Cmd $Cmd.Quit 0
$quitOk = $app.WaitForExit(3000)
Copy-Item $log (Join-Path $Out 'qa-run.log') -ErrorAction SilentlyContinue
Check 'Q1 Quit closes Glassbar' $quitOk
$clean = 0
for ($i = 0; $i -lt 10; $i++) {
  $p = Start-Qa
  Start-Sleep -Milliseconds 600
  Post $script:main 0x0010
  if ($p.WaitForExit(3000) -and $p.ExitCode -eq 0) { $clean++ } elseif (-not $p.HasExited) { $p.Kill() }
}
Check 'Q2 starts and quits cleanly ten times' ($clean -eq 10) "$clean of 10"

Stop-All
Start-Sleep -Milliseconds 500
$after = Fingerprint
# Only the parts' names are printed: their values hold the user's own settings and paths.
$changed = @(@($before.Keys) + @($after.Keys) | Sort-Object -Unique | Where-Object { $before[$_] -ne $after[$_] })
Check 'X1 nothing outside the QA folder changed' ($changed.Count -eq 0) $(if ($changed.Count) { 'changed: ' + ($changed -join ', ') } else { '' })
} finally { Stop-All }

$checked = $results.Count - $script:skips
$summary = "$($checked - $script:fails) of $checked passed" + $(if ($script:skips) { ", $($script:skips) skipped" } else { '' })
$results.Add($summary)
$results | Set-Content (Join-Path $Out 'qa.txt')
Write-Host $summary
exit $(if ($script:fails -eq 0) { 0 } else { 1 })
