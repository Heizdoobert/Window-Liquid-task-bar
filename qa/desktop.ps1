<#
.SYNOPSIS
  Checks the installed Glassbar on the real, unlocked desktop: what the QA run (qa.ps1) must
  leave alone. Windows' taskbar is hidden while Glassbar runs and given back when it quits or
  is killed, and Glassbar comes back by itself after a crash; maximized windows stop above the dock
  (or get the whole screen with auto-hide); the notification area is Glassbar's; the Windows key
  opens Windows' Start, or, with own_launcher = true in config.toml, the launcher, also when
  Windows' Start opened; Win+E still opens File Explorer; Win+A and Win+N open Glassbar's panels
  (Windows' own with glass_panels = false); the taskbar stays hidden after a display change
  message; start with Windows is the Run entry.
  Reads %APPDATA%\liquid-taskbar\config.toml and changes no setting: run it once with each value
  of own_launcher, and of glass_panels, to cover both. Glassbar is running again at the end. Writes shots\desktop.txt.
  Stops at once, touching nothing, if the Glassbar that is running is not -Exe.
  Exit code 0 = all pass.
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\desktop.ps1
#>
param(
  [string]$Exe = "$env:LOCALAPPDATA\Programs\Glassbar\Glassbar.exe",
  [string]$Out = (Join-Path $PSScriptRoot '..\shots')
)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class DeskWin {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint p, ref RECT r, uint f);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] public static extern bool TerminateProcess(IntPtr h, uint code);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
'@
New-Item -ItemType Directory -Force $Out | Out-Null
$results = New-Object System.Collections.Generic.List[string]
$script:fails = 0
function Check([string]$name, $ok, [string]$detail = '') {
  $ok = [bool]$ok
  $mark = if ($ok) { 'PASS' } else { 'FAIL' }
  $line = if ($detail) { "$mark  $name  ($detail)" } else { "$mark  $name" }
  $results.Add($line); Write-Host $line
  if (-not $ok) { $script:fails++ }
}
$null_ = [NullString]::Value
# Whether Windows' own Start menu is on screen.
Add-Type @'
using System; using System.Runtime.InteropServices;
[ComImport, Guid("2246EA2D-CAEA-4444-A3C4-6DE827E44313"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAppVis { int GetAppVisibilityOnMonitor(IntPtr m, out int mode); [PreserveSig] int IsLauncherVisible(out bool v); }
[ComImport, Guid("7E5FE3D9-985F-4908-91F9-EE19F9FD1514")] public class AppVis {}
public static class StartMenu { static IAppVis a = (IAppVis)new AppVis(); public static bool Shown() { bool v; a.IsLauncherVisible(out v); return v; } }
'@
# The parts of config.toml the checks read. A key that is not in the file is $null, so a check
# never passes on a setting that was not written.
function Read-Config([string]$path) {
  $c = @{ autoHide = $null; overFullScreen = $null; ownLauncher = $null; glassPanels = $null; webSearch = $null }
  $names = New-Object System.Collections.Generic.List[string]
  $flags = @{ autohide = 'autoHide'; over_full_screen = 'overFullScreen'; own_launcher = 'ownLauncher'; glass_panels = 'glassPanels' }
  # '' while in the top-level keys, which all come before the first table.
  $table = ''
  foreach ($line in @(Get-Content $path -Encoding UTF8 -ErrorAction SilentlyContinue)) {
    if ($line -match '^\s*(\[\[?[^\]]+\]\]?)\s*(#.*)?$') { $table = $Matches[1]; continue }
    if ($table -eq '' -and $line -cmatch '^\s*(autohide|over_full_screen|own_launcher|glass_panels)\s*=\s*(true|false)\s*(#.*)?$') {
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
function Win([string]$class) { [DeskWin]::FindWindow($class, $null_) }
function Owner([IntPtr]$h) { $p = 0; [DeskWin]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null; $p }
function Glassbar { Get-Process Glassbar -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe } }
# Explorer's taskbar, not Glassbar's own tray window of the same class.
Add-Type -Namespace E -Name W -MemberDefinition '[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string cls, string title);'
function Explorer-Taskbar {
  $ex = @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
  $after = [IntPtr]::Zero
  while ($true) {
    $after = [E.W]::FindWindowEx([IntPtr]::Zero, $after, 'Shell_TrayWnd', $null_)
    if ($after -eq [IntPtr]::Zero) { return [IntPtr]::Zero }
    if ($ex -contains (Owner $after)) { return $after }
  }
}
function Wait-Until([scriptblock]$cond, [int]$ms = 4000) {
  $t = [Diagnostics.Stopwatch]::StartNew()
  while ($t.ElapsedMilliseconds -lt $ms) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 100 }
  [bool](& $cond)
}
function Start-Glassbar {
  # The dock's window, not any Glassbar process: a guard (the same exe) outlives a killed dock
  # by a moment.
  if ((Win 'Glassbar') -eq [IntPtr]::Zero) { Start-Process $Exe | Out-Null }
  Wait-Until { (Win 'GlassbarBar') -ne [IntPtr]::Zero } 6000 | Out-Null
  Start-Sleep -Milliseconds 800
}
function Press([byte[]]$keys, [UIntPtr]$mark = [UIntPtr]::Zero) {
  foreach ($k in $keys) { [DeskWin]::keybd_event($k, 0, 0, $mark); Start-Sleep -Milliseconds 30 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [DeskWin]::keybd_event($k, 0, 2, $mark); Start-Sleep -Milliseconds 30 }
}

$Exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Exe)
if (-not (Test-Path $Exe)) { Write-Host 'FAIL  Glassbar is not installed (see -Exe)'; exit 1 }
if ([DeskWin]::GetForegroundWindow() -eq [IntPtr]::Zero) { Write-Host 'FAIL  nothing is in front: unlock the PC and run this from a window'; exit 1 }

# The checks quit and kill the running dock: one from another program is not theirs to stop.
$running = Win 'Glassbar'
if ($running -ne [IntPtr]::Zero -and (Get-Process -Id (Owner $running) -ErrorAction SilentlyContinue).Path -ne $Exe) {
  Write-Host 'FAIL  the Glassbar that is running is not the one to test (see -Exe): quit it first (nothing was touched)'
  exit 1
}

# Whatever fails, the dock is started again (the body is not indented, to keep it as it was).
try {
Start-Glassbar
$tb = Explorer-Taskbar
Check 'K1 Windows'' taskbar is hidden while Glassbar runs' ($tb -ne [IntPtr]::Zero -and -not [DeskWin]::IsWindowVisible($tb))
$wa = New-Object DeskWin+RECT
[DeskWin]::SystemParametersInfo(0x30, 0, [ref]$wa, 0) | Out-Null
$screenH = [DeskWin]::GetSystemMetrics(1)
# With auto-hide maximized windows use the whole screen and the dock slides over them; without it
# (the default) the dock keeps its strip free.
$settings = Read-Config (Join-Path $env:APPDATA 'liquid-taskbar\config.toml')
$auto = [bool]$settings.autoHide
$own = [bool]$settings.ownLauncher
# On unless the file says false (the default).
$panels = $settings.glassPanels -ne $false
if ($auto) {
  Check 'K2 auto-hide: maximized windows use the whole screen' ($screenH - $wa.B -le 2) "work area ends $($screenH - $wa.B) px above the bottom"
} else {
  Check 'K2 maximized windows stop above the dock' ($screenH - $wa.B -ge 56) "work area ends $($screenH - $wa.B) px above the bottom"
}
# Glassbar's tray window comes in front of Explorer's a moment after start.
Check 'K3 programs'' tray icons come to Glassbar' (Wait-Until { @(Glassbar | ForEach-Object { $_.Id }) -contains (Owner (Win 'Shell_TrayWnd')) } 4000)

function Launcher-Shown { [DeskWin]::IsWindowVisible((Win 'GlassbarLauncher')) }
function Launcher-Ready { (Launcher-Shown) -and [DeskWin]::GetForegroundWindow() -eq (Win 'GlassbarLauncher') }
# The Windows key, as a person presses it (not marked as Glassbar's own input).
Press @(0x5B)
if ($own) {
  $open = Wait-Until { Launcher-Shown } 1500
  Check 'K4 the Windows key opens the launcher, ready to type' ($open -and (Launcher-Ready))
} else {
  $open = Wait-Until { [StartMenu]::Shown() } 1500
  Start-Sleep -Milliseconds 700   # the launcher would have taken its place by now
  Check 'K4 the Windows key opens Windows'' Start, not the launcher' ($open -and [StartMenu]::Shown() -and -not (Launcher-Shown))
  Press @(0x1B)
  Wait-Until { -not [StartMenu]::Shown() } 1500 | Out-Null
  # The launcher is still there: a second start of the program opens it.
  Start-Process $Exe | Out-Null
  Check 'K4b a second start opens the launcher, ready to type' (Wait-Until { Launcher-Ready } 3000)
}
Press @(0x1B)
Check 'K5 Esc closes it' (Wait-Until { -not (Launcher-Shown) } 1500)
Press @(0x5B, 0x53)
if ($own) {
  $open = Wait-Until { Launcher-Shown } 1500
  Start-Sleep -Milliseconds 700   # Windows' search would be up by now
  Check 'K17 Win+S opens the launcher, not Windows'' search' ($open -and (Launcher-Ready))
} else {
  # Search is not Start (IAppVisibility does not report it): go by the program in front.
  $search = { (Get-Process -Id (Owner ([DeskWin]::GetForegroundWindow())) -ErrorAction SilentlyContinue).ProcessName -match '^Search(Host|App)$' }
  $open = Wait-Until $search 2500
  Check 'K17 Win+S opens Windows'' search, not the launcher' ($open -and -not (Launcher-Shown))
}
Press @(0x1B)
Start-Sleep -Milliseconds 400
$before = @((New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.HWND })
$cab = $before.Count
Press @(0x5B, 0x45)
$more = Wait-Until { @((New-Object -ComObject Shell.Application).Windows()).Count -gt $cab } 5000
Check 'K6 Win+E still opens File Explorer' $more
# Only a window that was not there before: the others are the user's.
@((New-Object -ComObject Shell.Application).Windows()) | Where-Object { $_ -and $before -notcontains $_.HWND } | ForEach-Object { $_.Quit() }

# A Windows key the hook lets by (marked as Glassbar's own), as when a program run as
# administrator is in front: Windows opens Start. With its own launcher that takes Start's place;
# otherwise Start is left alone.
Start-Sleep -Milliseconds 1200
$app = [DeskWin]::GetForegroundWindow()
Press @(0x5B) ([UIntPtr]::new([uint32]0x6C617373))
if ($own) {
  $swapped = Wait-Until { (Launcher-Shown) -and -not [StartMenu]::Shown() } 2500
  Start-Sleep -Milliseconds 500
  Check 'K12 Windows'' Start menu opened anyway: the launcher takes its place' ($swapped -and -not [StartMenu]::Shown() -and (Launcher-Ready))
} else {
  $open = Wait-Until { [StartMenu]::Shown() } 2500
  Start-Sleep -Milliseconds 700
  Check 'K12 Windows'' Start menu is left alone' ($open -and [StartMenu]::Shown() -and -not (Launcher-Shown))
}
Press @(0x1B)
Check 'K16 Esc then goes back to the program that was in front' (Wait-Until { [DeskWin]::GetForegroundWindow() -eq $app } 1500)

# Win+A and Win+N. Our panel is the pop-up window, which takes no focus; Windows' own flyouts
# come to the front.
function Panel-Shown { [DeskWin]::IsWindowVisible((Win 'GlassbarPopup')) }
function Flyout-Front { (Get-Process -Id (Owner ([DeskWin]::GetForegroundWindow())) -ErrorAction SilentlyContinue).ProcessName -match '^(ShellExperienceHost|ShellHost)$' }
foreach ($k in @(@('K18', 'A', 0x41), @('K19', 'N', 0x4E))) {
  $id, $letter, $vk = $k
  # A name left by the pointer on the dock would pass for a panel.
  Wait-Until { -not (Panel-Shown) } 1500 | Out-Null
  try {
    Press @(0x5B, $vk)
    if ($panels) {
      $open = Wait-Until { Panel-Shown } 2000
      Start-Sleep -Milliseconds 700   # Windows' flyout would be up by now
      $ok = $open -and (Panel-Shown) -and -not (Flyout-Front)
      Press @(0x5B, $vk)
      $closed = Wait-Until { -not (Panel-Shown) } 2000
      Check "$id Win+$letter opens Glassbar's panel, again closes it" ($ok -and $closed)
    } else {
      $open = Wait-Until { Flyout-Front } 2500
      Check "$id Win+$letter opens Windows' own flyout" ($open -and -not (Panel-Shown))
    }
  } finally {
    # A failure leaves no panel or flyout open.
    if (Panel-Shown) { Press @(0x5B, $vk) }
    if (Flyout-Front) { Press @(0x1B) }
    Start-Sleep -Milliseconds 400
  }
}

# Only the message a display change sends (WM_DISPLAYCHANGE): the screens are left as they are.
[DeskWin]::PostMessage((Win 'Glassbar'), 0x007E, [IntPtr]32, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 4000   # it looks again after 0.3, 1 and 3 s
Check 'K20 the taskbar is still hidden after a display change message' ((Glassbar) -and -not [DeskWin]::IsWindowVisible((Explorer-Taskbar)))

# Start with Windows is the Run entry itself (no setting beside it), unless Windows' own startup
# switch (StartupApproved, an odd first byte) turned it off. The sign-in task older versions made
# is removed when the switch or the installer sets it.
$task = Get-ScheduledTask -TaskName "Glassbar ($env:USERNAME)" -ErrorAction SilentlyContinue
$run = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).Glassbar
$approved = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -ErrorAction SilentlyContinue).Glassbar
$off = $approved -and ($approved[0] -band 1)
$command = "`"$Exe`" --signin"
if (-not $run) {
  Check 'K13 Start with Windows is off: no sign-in task either' (-not $task)
} elseif ($off) {
  Check 'K13 Start with Windows is switched off in Windows'' startup apps; the Run entry is right, no sign-in task' ($run -eq $command -and -not $task)
} else {
  Check 'K13 the Run entry starts the installed app at sign-in, and no sign-in task is left' ($run -eq $command -and -not $task)
}
Start-Process $Exe -ArgumentList '--signin'
Start-Sleep -Milliseconds 1000
Check 'K14 a second start at sign-in ends quietly' (@(Glassbar).Count -eq 2 -and -not [DeskWin]::IsWindowVisible((Win 'GlassbarLauncher')))

# Crashed after running for a minute: the guard starts it again, the taskbar stays hidden.
$pid_ = Owner (Win 'Glassbar')
# 0: no dock is left to crash (Get-Process -Id 0 is Windows' idle process).
if ($pid_) {
$left = 63 - ((Get-Date) - (Get-Process -Id $pid_).StartTime).TotalSeconds
if ($left -gt 0) { Start-Sleep -Milliseconds ([int]($left * 1000)) }
$p = [DeskWin]::OpenProcess(1, $false, $pid_)
[DeskWin]::TerminateProcess($p, [uint32]3221225477) | Out-Null
[DeskWin]::CloseHandle($p) | Out-Null
$back = Wait-Until { $w = Win 'Glassbar'; $w -ne [IntPtr]::Zero -and (Owner $w) -ne $pid_ -and (Win 'GlassbarBar') -ne [IntPtr]::Zero } 8000
Start-Sleep -Milliseconds 7000   # the old guard has looked once more by now
Check 'K15 crashed, Glassbar comes back by itself, the taskbar still hidden' ($back -and (Glassbar) -and -not [DeskWin]::IsWindowVisible((Explorer-Taskbar)))
} else {
  Check 'K15 crashed, Glassbar comes back by itself, the taskbar still hidden' $false 'no dock to crash'
}

# Killed: the guard gives the taskbar back.
# Only the dock's process: the guard (the same exe) must live on.
$dock = Owner (Win 'Glassbar')
if ($dock) { Stop-Process -Id $dock -Force }
Check 'K7 killed, the taskbar comes back (the guard)' ($dock -and (Wait-Until { [DeskWin]::IsWindowVisible((Explorer-Taskbar)) } 5000))
Start-Glassbar
Check 'K8 started again, the taskbar is hidden again' (Wait-Until { -not [DeskWin]::IsWindowVisible((Explorer-Taskbar)) } 4000)

# Quit from its own message: the taskbar comes back, then Glassbar is started again.
[DeskWin]::PostMessage((Win 'Glassbar'), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check 'K9 quitting gives the taskbar back' (Wait-Until { -not (Glassbar) -and [DeskWin]::IsWindowVisible((Explorer-Taskbar)) } 5000)
$recover = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce' -ErrorAction SilentlyContinue).Glassbar
Check 'K10 and nothing is held back' (-not (Test-Path (Join-Path $env:APPDATA 'liquid-taskbar\taskbar.txt')) -and -not $recover)
} catch {
  # Windows' messages can carry paths: only the line and the kind of error are printed.
  Check 'the checks ran to the end' $false "line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.GetType().Name)"
} finally {
Start-Glassbar
}
Check 'K11 Glassbar is running again' ([bool](Glassbar))

$summary = "$($results.Count - $script:fails) of $($results.Count) passed"
$results.Add($summary)
$results | Set-Content (Join-Path $Out 'desktop.txt')
Write-Host $summary
exit $(if ($script:fails -eq 0) { 0 } else { 1 })
