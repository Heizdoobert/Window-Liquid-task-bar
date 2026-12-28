<#
.SYNOPSIS
  Times the panels and the dock from the app's own "perf" log lines. Starts each exe with --qa
  only (own data folder %TEMP%\glassbar-qa, own window classes; Windows' taskbar, keys and
  settings are untouched), drives it with posted messages for about 45 s each, and prints one table.
  Stops only the process it started. Exit code 0 = every limit that could be judged passes.
  A QA run does not cover the dock's slide, real audio calls, radios or live glass: for those,
  give -Log the log of a normal --log session.
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\smooth.ps1 -After new.exe -Before old.exe
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\smooth.ps1 -Log $env:TEMP\glassbar.log
#>
param(
  [string]$After,
  [string]$Before,
  [string]$Log,
  [int]$Hz = 0
)
$ErrorActionPreference = 'Stop'
if (-not $After -and -not $Log) { Write-Host 'usage: smooth.ps1 -After <exe> [-Before <exe>] | -Log <path>'; exit 2 }

if ($Hz -le 0) {
  $rates = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object { $_.CurrentRefreshRate } | Where-Object { $_ -gt 1 })
  if ($rates.Count) { $Hz = [int]($rates | Measure-Object -Maximum).Maximum } else { $Hz = 60 }
}
$period = 1000.0 / $Hz

# ---------------------------------------------------------------- reading a log
function Median($v) {
  $s = @($v | Sort-Object)
  if (-not $s.Count) { return $null }
  ($s[[int][math]::Floor(($s.Count - 1) / 2)] + $s[[int][math]::Floor($s.Count / 2)]) / 2.0
}
function Max($v) { if (@($v).Count) { ($v | Measure-Object -Maximum).Maximum } else { $null } }

# $toggles: the first and the line after the last of the auto-hide toggles, and their number.
function Measure-Log([string[]]$lines, $toggles) {
  $open = @{ first = @(); again = @(); page = @() }
  $motion = @{ slide = @(); drag = @() }
  $parts = @{}
  $stalls = @(); $closes = @(); $late = 0; $uiReads = 0; $toggleReads = 0
  for ($i = 0; $i -lt $lines.Count; $i++) {
    $line = $lines[$i]
    if ($line -match '^\s*\d+ perf open \S+ ([\d.]+) (first|again|page)') {
      $open[$Matches[2]] += [double]$Matches[1]
    } elseif ($line -match '^\s*(\d+) perf stall ([\d.]+) ') {
      if ([int64]$Matches[1] -gt 2000) { $stalls += [double]$Matches[2] }
    } elseif ($line -match '^\s*\d+ perf motion (slide|drag) frames \d+ median ([\d.]+) p95 ([\d.]+) max ([\d.]+)') {
      $motion[$Matches[1]] += , @([double]$Matches[2], [double]$Matches[3], [double]$Matches[4])
    } elseif ($line -match '^\s*\d+ perf part (\S+) ([\d.]+)') {
      $parts[$Matches[1]] = @($parts[$Matches[1]] | Where-Object { $null -ne $_ }) + [double]$Matches[2]
    } elseif ($line -match '^\s*\d+ perf close \S+ ([\d.]+)') {
      $closes += [double]$Matches[1]
    } elseif ($line -match '^\s*\d+ perf late ') {
      $late++
    }
    if ($line -match '^\s*\d+ panel wallpaper read in \d+ ms on main') { $uiReads++ }
    if ($toggles -and $i -ge $toggles[0] -and $i -lt $toggles[1] -and $line -match 'wallpaper read in ') { $toggleReads++ }
  }
  $r = @{
    firstMax = (Max $open.first); firstN = @($open.first).Count
    againMedian = (Median $open.again); againMax = (Max $open.again)
    pageMedian = (Median $open.page); pageMax = (Max $open.page)
    stall = (Max $stalls); uiReads = $uiReads; toggleReads = $null
    closeMax = (Max $closes); late = $late; parts = $parts
  }
  if ($null -eq $r.stall) { $r.stall = 0.0 }
  if ($toggles) { $r.toggleReads = $toggleReads / $toggles[2] }
  foreach ($name in 'slide', 'drag') {
    $all = @($motion[$name])
    $r["${name}Median"] = Median @($all | ForEach-Object { $_[0] })
    $r["${name}P95"] = Max @($all | ForEach-Object { $_[1] })
    $r["${name}Max"] = Max @($all | ForEach-Object { $_[2] })
  }
  $r
}

# ---------------------------------------------------------------- the table
$fast = $Hz -gt 61
$frame = if ($fast) { [math]::Round($period, 1) } else { 16 }
$twoFrames = if ($fast) { [math]::Round(2 * $period, 1) } else { 33 }
# name, key, limit's text, test of a value
$rows = @(
  @('open first, max ms', 'firstMax', '<= 50', { param($v) $v -le 50 }),
  @('open again, median ms', 'againMedian', "<= $frame", { param($v) $v -le $frame }),
  @('open again, max ms', 'againMax', "<= $twoFrames", { param($v) $v -le $twoFrames }),
  @('open page, median ms', 'pageMedian', "<= $frame", { param($v) $v -le $frame }),
  @('open page, max ms', 'pageMax', "<= $twoFrames", { param($v) $v -le $twoFrames }),
  @('longest stall after 2 s, ms', 'stall', '<= 50', { param($v) $v -le 50 }),
  @('panel wallpaper reads on UI thread', 'uiReads', '0', { param($v) $v -eq 0 }),
  @('wallpaper reads per auto-hide toggle', 'toggleReads', '0', { param($v) $v -eq 0 })
)
foreach ($name in 'slide', 'drag') {
  $rows += , @("$name interval, median ms", "${name}Median", ('{0:N1} +-15%' -f $period), { param($v) [math]::Abs($v - $period) -le 0.15 * $period })
  $rows += , @("$name interval, p95 ms", "${name}P95", ('<= {0:N1}' -f (1.5 * $period)), { param($v) $v -le 1.5 * $period })
  $rows += , @("$name interval, max ms", "${name}Max", '<= 50', { param($v) $v -le 50 })
}

function Text($v) { if ($null -eq $v) { '-' } else { '{0:0.##}' -f $v } }

function Show-Table($a, $b) {
  $script:fails = 0
  $table = @($rows)
  if ($a.ContainsKey('mb')) {
    $table += , @('F1 private memory, MB', 'mb', '< 90', { param($v) $v -lt 90 })
    $table += , @('F2 idle CPU, %', 'cpu', '< 0.5', { param($v) $v -lt 0.5 })
    $table += , @('F3 threads (not the driver''s)', 'threads', '<= before', { param($v) (-not $b) -or $v -le $b.threads })
  }
  $format = '{0,-38} {1,9} {2,9} {3,12}  {4}'
  Write-Host ($format -f 'measure', 'before', 'after', 'limit', '')
  foreach ($row in $table) {
    $v = $a[$row[1]]
    $old = if ($b) { Text $b[$row[1]] } else { '-' }
    $mark = '-'
    if ($null -ne $v -and ($row[1] -ne 'threads' -or $b)) {
      if (& $row[3] $v) { $mark = 'PASS' } else { $mark = 'FAIL'; $script:fails++ }
    } elseif ($null -eq $v -and $a.ContainsKey('mb') -and $row[1] -notlike 'slide*') {
      # A QA run should have produced it.
      $mark = 'FAIL'; $script:fails++
    }
    Write-Host ($format -f $row[0], $old, (Text $v), $row[2], $mark)
  }
  Write-Host ''
  Write-Host ("after: longest close {0} ms; late button or key messages {1}" -f (Text $a.closeMax), $a.late)
  foreach ($name in @($a.parts.Keys | Sort-Object)) {
    Write-Host ("after: part {0}: {1} of 2 ms or more, longest {2} ms" -f $name, @($a.parts[$name]).Count, (Text (Max $a.parts[$name])))
  }
  Write-Host ("Refresh taken as {0} Hz. 'open' ends when the frame is handed to Windows; the screen adds about one or two refreshes (not measured)." -f $Hz)
}

if ($Log) {
  Show-Table (Measure-Log @(Get-Content -LiteralPath $Log) $null) $null
  exit $(if ($script:fails) { 1 } else { 0 })
}

# ---------------------------------------------------------------- driving a QA run
Add-Type @'
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class SmoothWin {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  // In physical pixels, as the app counts.
  public static RECT Window(IntPtr h) {
    IntPtr was = SetThreadDpiAwarenessContext((IntPtr)(-4)); RECT r; GetWindowRect(h, out r); SetThreadDpiAwarenessContext(was); return r;
  }
  public static long Point(int x, int y) { return (long)(uint)((y << 16) | (x & 0xffff)); }
  // WM_MOUSEMOVE every `every` ms for `ms`, back and forth between x0 and x1, the button down.
  public static void Drag(IntPtr h, int x0, int x1, int y, int ms, int every) {
    Stopwatch t = Stopwatch.StartNew();
    for (int at = 0; at < ms; at += every) {
      while (t.Elapsed.TotalMilliseconds < at) Thread.SpinWait(200);
      double f = (at % 1000) / 500.0; if (f > 1) f = 2 - f;
      PostMessage(h, 0x200, (IntPtr)1, (IntPtr)Point(x0 + (int)((x1 - x0) * f), y));
    }
  }
}
public static class SmoothThread {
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

# Message numbers as in qa.ps1 and messages.rs, and the dock's spot codes (ui::Spot).
$Msg = @{ Click = 0x8000 + 61; Hover = 0x8000 + 62; Cmd = 0x8000 + 63; State = 0x8000 + 66 }
$Spots = @{ Network = 1003; Sound = 1004; Calendar = 1006; Control = 1010 }
$AutoHide = 22
$qaDir = Join-Path $env:TEMP 'glassbar-qa'
$qaLog = Join-Path $qaDir 'qa.log'

function Post([IntPtr]$h, [int]$message, [int64]$w = 0, [int64]$l = 0) {
  [SmoothWin]::PostMessage($h, [uint32]$message, [IntPtr]$w, [IntPtr]$l) | Out-Null
}
function Send([int]$message, [int64]$w = 0, [int]$wait = 300) {
  Post $script:main $message $w 0
  Start-Sleep -Milliseconds $wait
}
function Click([string]$panel, [int]$wait = 300) { Send $Msg.Click $Spots[$panel] $wait }
function Log-Lines { @(Get-Content $qaLog -ErrorAction SilentlyContinue) }
function State {
  Send $Msg.State 0 300
  $line = Log-Lines | Where-Object { $_ -match '^\s*\d+ state ' } | Select-Object -Last 1
  if (-not $line) { throw 'no state line in the log' }
  ($line -replace '^\s*\d+ state ', '') | ConvertFrom-Json
}

function Run-Exe([string]$exe) {
  $exe = (Resolve-Path -LiteralPath $exe).Path
  if ([SmoothWin]::FindWindow('GlassbarQA', [NullString]::Value) -ne [IntPtr]::Zero) { throw 'a QA run of Glassbar is open already: close it first' }
  Remove-Item -Recurse -Force $qaDir -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $qaDir | Out-Null
  Set-Content (Join-Path $qaDir 'config.toml') -Encoding ascii -Value 'autohide = false', 'glass_panels = true'
  $app = $null
  try {
    $app = Start-Process $exe -ArgumentList '--qa', '--no-scan' -PassThru
    $script:main = [IntPtr]::Zero
    $bar = [IntPtr]::Zero
    for ($i = 0; $i -lt 50; $i++) {
      $script:main = [SmoothWin]::FindWindow('GlassbarQA', [NullString]::Value)
      $bar = [SmoothWin]::FindWindow('GlassbarBarQA', [NullString]::Value)
      if ($script:main -ne [IntPtr]::Zero -and $bar -ne [IntPtr]::Zero) { break }
      Start-Sleep -Milliseconds 100
    }
    $owner = [uint32]0
    [SmoothWin]::GetWindowThreadProcessId($script:main, [ref]$owner) | Out-Null
    if ($bar -eq [IntPtr]::Zero -or $owner -ne $app.Id) { throw "$(Split-Path $exe -Leaf) did not start in QA mode" }
    $popup = [SmoothWin]::FindWindow('GlassbarPopupQA', [NullString]::Value)
    Start-Sleep -Seconds 2

    $panels = 'Calendar', 'Control', 'Network', 'Sound'
    # Once each ("first"), then five times each ("again"). The same button closes its panel.
    foreach ($panel in $panels) { Click $panel 600; Click $panel }
    foreach ($n in 1..5) { foreach ($panel in $panels) { Click $panel; Click $panel 250 } }
    # Ten page switches.
    Click 'Control' 500
    $pages = 'Network', 'Sound', 'Control'
    foreach ($n in 0..9) { Click $pages[$n % 3] 250 }
    Send $Msg.Hover 9999
    # One panel toggled ten times, 60 ms apart.
    foreach ($n in 1..10) { Click 'Calendar' 60 }
    Start-Sleep -Milliseconds 400

    # The pointer across the dock.
    $k = [SmoothWin]::GetDpiForWindow($bar) / 96.0
    $r = [SmoothWin]::Window($bar)
    $y = [int]($r.B - $r.T - 24 * $k)
    foreach ($n in 0..60) {
      Post $bar 0x200 0 ([SmoothWin]::Point([int](($r.R - $r.L - 1) * $n / 60), $y))
      Start-Sleep -Milliseconds 16
    }
    Post $bar 0x2A3
    Send $Msg.Hover 9999 500

    # The volume slider of the quick settings, dragged for 2 s. Its track is from 54 to 344 DIP
    # across and 128 DIP down the panel (panels.rs); the margin around the panel is added.
    Click 'Control' 800
    $s = State
    if ($null -eq $s.popup) { throw 'the quick settings did not open' }
    $k = [SmoothWin]::GetDpiForWindow($popup) / 96.0
    $dx = $s.popup.panel[0] - $s.popup.window[0]
    $dy = $s.popup.panel[1] - $s.popup.window[1]
    $x0 = [int](60 * $k + $dx)
    $x1 = [int](338 * $k + $dx)
    $y = [int](128 * $k + $dy)
    Post $popup 0x201 1 ([SmoothWin]::Point($x0, $y))
    [SmoothWin]::Drag($popup, $x0, $x1, $y, 2000, 8)
    Post $popup 0x202 0 ([SmoothWin]::Point($x0, $y))
    Start-Sleep -Milliseconds 500
    Click 'Control' 500

    # Auto-hide toggled six times (it ends as it began).
    $from = (Log-Lines).Count
    foreach ($n in 1..6) { Send $Msg.Cmd $AutoHide 800 }
    $to = (Log-Lines).Count

    Start-Sleep -Seconds 2
    $app.Refresh()
    $cpu = $app.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds 5
    $app.Refresh()
    $idle = ($app.TotalProcessorTime.TotalMilliseconds - $cpu) / 5000 * 100 / [Environment]::ProcessorCount
    $mb = $app.PrivateMemorySize64 / 1MB
    # The graphics driver's pool of threads is not ours: told apart by where they started.
    $drivers = @($app.Modules | Where-Object { $_.FileName -like '*\DriverStore\*' } | ForEach-Object { , @($_.BaseAddress.ToInt64(), ($_.BaseAddress.ToInt64() + $_.ModuleMemorySize)) })
    $threads = @($app.Threads | Where-Object { $a = [SmoothThread]::Start($_.Id); -not ($drivers | Where-Object { $a -ge $_[0] -and $a -lt $_[1] }) }).Count

    Post $script:main 0x10
    $app.WaitForExit(3000) | Out-Null
    $result = Measure-Log (Log-Lines) @($from, $to, 6)
    if ($result.firstN -eq 0) { throw "no 'perf open' lines: is $(Split-Path $exe -Leaf) a build with the timing lines?" }
    $result.mb = $mb
    $result.cpu = $idle
    $result.threads = $threads
    $result
  } finally {
    # Only what was started here.
    if ($app -and -not $app.HasExited) { $app.Kill(); $app.WaitForExit(3000) | Out-Null }
  }
}

$old = $null
if ($Before) { Write-Host 'running -Before'; $old = Run-Exe $Before }
Write-Host 'running -After'
$new = Run-Exe $After
Write-Host ''
Show-Table $new $old
exit $(if ($script:fails) { 1 } else { 0 })
