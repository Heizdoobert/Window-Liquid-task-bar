<#
.SYNOPSIS
  liquid-mini's memory while shown, hidden and minimized: the app and its own WebView2
  processes. Starts the app in QA mode (--qa: its own data folder in %TEMP%\liquid-mini-qa, its
  own instance name, a local page with a silent clip), hides, minimizes and shows it, checks
  what it reports in its log and writes shots\mini-memory.txt. The memory numbers are reported,
  not judged. Exit code 0 = all pass. Needs 64-bit PowerShell and Windows 10 or 11 22H2 with the
  September 2023 update. Never stops a WebView2 process.
  -Baseline is for a build without the memory level: its log checks are skipped.
  -ProcessId N reads a liquid-mini that is already running: you show, hide and minimize it.
  Nothing is started, stopped or posted.
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\mini-memory.ps1
#>
param(
  [string]$Exe = "$env:LOCALAPPDATA\glassbar-build\target\release\liquid-mini.exe",
  [ValidateRange(1, 20)][int]$Rounds = 3,
  [ValidateRange(30, 3600)][int]$Settle = 60,
  [switch]$Baseline,
  [int]$ProcessId = 0
)
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) { Write-Host 'FAIL  run this in 64-bit PowerShell'; exit 1 }
# A round stays in five states, and the QA page's clip is 600 s long.
if ($ProcessId -eq 0 -and $Settle -gt 110) { Write-Host 'FAIL  -Settle above 110 needs -ProcessId'; exit 1 }

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class MiniMem {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, uint id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool K32GetProcessMemoryInfo(IntPtr h, ref COUNTERS c, uint size);
  // PROCESS_MEMORY_COUNTERS_EX2, 96 bytes on x64.
  [StructLayout(LayoutKind.Sequential)] struct COUNTERS {
    public uint cb, PageFaultCount;
    public UIntPtr PeakWorkingSetSize, WorkingSetSize, QuotaPeakPagedPoolUsage, QuotaPagedPoolUsage,
      QuotaPeakNonPagedPoolUsage, QuotaNonPagedPoolUsage, PagefileUsage, PeakPagefileUsage,
      PrivateUsage, PrivateWorkingSetSize;
    public ulong SharedCommitUsage;
  }
  // 0, or Windows' error number. PROCESS_QUERY_LIMITED_INFORMATION only.
  public static int Read(int id, out long workingSet, out long commit) {
    workingSet = 0; commit = 0;
    IntPtr h = OpenProcess(0x1000, false, (uint)id);
    if (h == IntPtr.Zero) return Marshal.GetLastWin32Error();
    try {
      COUNTERS c = new COUNTERS(); c.cb = (uint)Marshal.SizeOf(typeof(COUNTERS));
      if (!K32GetProcessMemoryInfo(h, ref c, c.cb)) return Marshal.GetLastWin32Error();
      workingSet = (long)c.PrivateWorkingSetSize.ToUInt64();
      commit = (long)c.PrivateUsage.ToUInt64();
      return 0;
    } finally { CloseHandle(h); }
  }
}
'@

$qaDir = Join-Path $env:TEMP 'liquid-mini-qa'
$log = Join-Path $qaDir 'qa.log'
$out = Join-Path $PSScriptRoot '..\shots'
$results = New-Object System.Collections.Generic.List[string]
$samples = New-Object System.Collections.Generic.List[object]
$started = New-Object System.Collections.Generic.List[object]
$script:fails = 0
$script:why = ''
$script:app = $null
# M1 to M4 are judged at the end: a log that says the level cannot be set turns three into skips.
$script:notSet = $false
$script:version = 'unknown'
$script:bad = @{ M1 = 0; M2 = 0; M3 = 0; M4 = 0 }

function Say([string]$line) { $results.Add($line); Write-Host $line }
function Check([string]$name, $ok, [string]$detail = '') {
  $ok = [bool]$ok
  $mark = if ($ok) { 'PASS' } else { 'FAIL' }
  if (-not $ok) { $script:fails++ }
  if ($detail) { Say "$mark  $name  ($detail)" } else { Say "$mark  $name" }
}
function Stop-Run([string]$why) { $script:why = $why; throw $why }

# This process and its own WebView2 processes, from one snapshot. A child counts only if it was
# made after its parent (Windows reuses process numbers). Edge can start the browser process
# through a shell, so WebView2 processes that name this run's data folder count too.
function Get-Tree([int]$root, [string]$folder) {
  $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate, Name, CommandLine, ExecutablePath, KernelModeTime, UserModeTime)
  $found = @{}
  $queue = New-Object System.Collections.Queue
  foreach ($p in $all) {
    $isRoot = [int]$p.ProcessId -eq $root
    $named = $folder -and $p.Name -eq 'msedgewebview2.exe' -and $p.CommandLine -and
      $p.CommandLine.IndexOf($folder, [StringComparison]::OrdinalIgnoreCase) -ge 0
    if ($isRoot -or $named) { $found[[int]$p.ProcessId] = $p; $queue.Enqueue($p) }
  }
  while ($queue.Count) {
    $parent = $queue.Dequeue()
    foreach ($p in $all) {
      if ($p.Name -eq 'msedgewebview2.exe' -and $p.ParentProcessId -eq $parent.ProcessId -and
          $p.CreationDate -gt $parent.CreationDate -and -not $found.ContainsKey([int]$p.ProcessId)) {
        $found[[int]$p.ProcessId] = $p
        $queue.Enqueue($p)
      }
    }
  }
  $found.Values
}
function Get-Key($p) { '{0}|{1}' -f $p.ProcessId, $p.CreationDate.Ticks }

# Waits, then reads memory, with the CPU time of the last 30 seconds.
function Add-Sample([string]$state, [int]$root, [string]$folder) {
  Start-Sleep -Seconds ($Settle - 30)
  $before = @{}
  foreach ($p in @(Get-Tree $root $folder)) { $before[(Get-Key $p)] = [double]$p.KernelModeTime + [double]$p.UserModeTime }
  $watch = [Diagnostics.Stopwatch]::StartNew()
  Start-Sleep -Seconds 30
  $tree = @(Get-Tree $root $folder)
  $seconds = $watch.Elapsed.TotalSeconds
  if (-not @($tree | Where-Object { [int]$_.ProcessId -eq $root }).Count) { Stop-Run 'liquid-mini is gone' }
  $views = @($tree | Where-Object { $_.Name -eq 'msedgewebview2.exe' })
  if (-not $views.Count) { Stop-Run 'no WebView2 process found' }
  if ($script:version -eq 'unknown' -and $views[0].ExecutablePath) {
    $script:version = [Diagnostics.FileVersionInfo]::GetVersionInfo($views[0].ExecutablePath).FileVersion
  }
  $count = 0; $workingSet = [long]0; $commit = [long]0; $cpu = [double]0
  foreach ($p in $tree) {
    $w = [long]0; $c = [long]0
    $code = [MiniMem]::Read([int]$p.ProcessId, [ref]$w, [ref]$c)
    # 87: the process ended since the snapshot.
    if ($code -eq 87) { continue }
    if ($code -ne 0) { Stop-Run "a process's memory could not be read (Windows error $code)" }
    $count++; $workingSet += $w; $commit += $c
    $key = Get-Key $p
    if ($before.ContainsKey($key)) { $cpu += [double]$p.KernelModeTime + [double]$p.UserModeTime - $before[$key] }
  }
  # CPU times are in units of 100 ns; the result is a percentage of one core.
  $samples.Add([pscustomobject]@{ State = $state; Count = $count; WorkingSet = $workingSet / 1MB
    Commit = $commit / 1MB; Cpu = $cpu / 1e7 / $seconds * 100 })
  Write-Host ('      {0}: {1} processes, {2:N1} MB private working set, {3:N1} MB commit' -f $state, $count, ($workingSet / 1MB), ($commit / 1MB))
}

function Get-LogLength { if (Test-Path $log) { (Get-Item $log).Length } else { 0 } }
function Read-Log([long]$from) {
  if (-not (Test-Path $log)) { return }
  $stream = New-Object System.IO.FileStream($log, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
  try {
    [void]$stream.Seek($from, [IO.SeekOrigin]::Begin)
    $text = (New-Object System.IO.StreamReader($stream)).ReadToEnd()
  } finally { $stream.Dispose() }
  $text -split "`n" | ForEach-Object { $_.TrimEnd("`r") } | Where-Object { $_ }
}

function Start-Mini([string[]]$flags) {
  $p = Start-Process -FilePath $Exe -ArgumentList $flags -PassThru
  $started.Add($p)
  $p
}

# What the log says about one state: the memory lines since the change that led to it, and
# whether the clip played on through it.
function Test-State([string]$memory, [long]$mark, [long]$titleMark) {
  $lines = @(Read-Log $mark)
  if (@($lines -match '^\d+ memory level not set').Count) { $script:notSet = $true }
  $levels = @($lines -match '^\d+ memory (low|normal)$' | ForEach-Object { ($_ -split ' ')[2] })
  $want = if ($memory) { 1 } else { 0 }
  if ($levels.Count -ne $want) { $script:bad.M4++ }
  $titles = @(foreach ($line in @(Read-Log $titleMark)) {
    if ($line -match '^(\d+) title t=([\d.]+) paused=(true|false)$') {
      [pscustomobject]@{ At = [double]$Matches[1]; Time = [double]$Matches[2]; Paused = $Matches[3] -eq 'true' }
    }
  })
  $plays = $titles.Count -ge 2 -and -not @($titles | Where-Object { $_.Paused }).Count
  if ($plays) {
    $span = ($titles[-1].At - $titles[0].At) / 1000
    $plays = $span -ge 0.8 * $Settle -and ($titles[-1].Time - $titles[0].Time) -ge 0.8 * $span
  }
  if (-not $plays) { $script:bad.M3++ }
  $levels -join ','
}

# One start of the app: shown, hidden, shown, minimized, shown, then quit. A new start each
# round keeps the 600 s clip from running out.
function Invoke-Round([int]$round) {
  $folder = Join-Path $qaDir 'webview'
  $mark = Get-LogLength
  $p = Start-Mini '--qa'
  if ($p.WaitForExit(5000)) { Stop-Run 'the app ended within 5 s: is another QA copy running? It was left alone' }
  $script:app = $p

  $window = [IntPtr]::Zero
  for ($i = 0; $i -lt 40; $i++) {
    # $null would reach Windows as an empty class name.
    $h = [MiniMem]::FindWindow([NullString]::Value, 'liquid-mini QA')
    $owner = [uint32]0
    if ($h -ne [IntPtr]::Zero) { [void][MiniMem]::GetWindowThreadProcessId($h, [ref]$owner) }
    if ($owner -eq $p.Id) { $window = $h; break }
    Start-Sleep -Milliseconds 250
  }
  if ($window -eq [IntPtr]::Zero) { Stop-Run 'the QA window was not found' }
  for ($i = 0; $i -lt 60; $i++) {
    if (@(@(Read-Log $mark) -match ' title t=[\d.]+ paused=false$').Count) { break }
    Start-Sleep -Milliseconds 250
  }

  $titleMark = Get-LogLength
  Add-Sample 'shown' $p.Id $folder
  [void](Test-State '' $mark $titleMark)

  foreach ($state in 'hidden', 'shown', 'minimized', 'shown') {
    if ($p.HasExited) { Stop-Run 'the app ended during the run' }
    $mark = Get-LogLength
    if ($state -eq 'hidden') {
      [void][MiniMem]::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
      $level = 'low'; $name = 'M1'
    } elseif ($state -eq 'minimized') {
      [void][MiniMem]::ShowWindowAsync($window, 6)
      $level = 'low'; $name = 'M2'
    } else {
      # $name stays: M1 or M2 covers the way back too.
      $second = Start-Mini '--qa'
      if (-not $second.WaitForExit(10000)) { Stop-Run 'a second start did not end' }
      $level = 'normal'
    }
    Add-Sample $state $p.Id $folder
    $visible = [MiniMem]::IsWindowVisible($window)
    $iconic = [MiniMem]::IsIconic($window)
    $reached = if ($state -eq 'hidden') { -not $visible } elseif ($state -eq 'minimized') { $iconic } else { $visible -and -not $iconic }
    if (-not $reached) { Stop-Run "the window did not become $state" }
    if ((Test-State $level $mark $mark) -ne $level) { $script:bad[$name]++ }
  }

  $views = @(Get-Tree $p.Id $folder | Where-Object { $_.Name -eq 'msedgewebview2.exe' } | ForEach-Object { Get-Key $_ })
  # With ours gone, --quit would reach a copy that is not ours.
  if ($p.HasExited) { Stop-Run 'the app ended during the run' }
  [void](Start-Mini ('--qa', '--quit'))
  $ended = $p.WaitForExit(10000)
  $left = 0
  if ($ended) {
    Start-Sleep -Seconds 10
    # -1 is no process: only the folder and the earlier list count now.
    $now = @(Get-Tree -1 $folder | Where-Object { $_.Name -eq 'msedgewebview2.exe' } | ForEach-Object { Get-Key $_ })
    $alive = @(Get-CimInstance Win32_Process -Property ProcessId, CreationDate, Name |
      Where-Object { $_.Name -eq 'msedgewebview2.exe' } | ForEach-Object { Get-Key $_ })
    $left = @(@($views | Where-Object { $alive -contains $_ }) + $now | Sort-Object -Unique).Count
  }
  Check "M5 round ${round}: --quit ends the app and its WebView2 processes" ($ended -and $left -eq 0) "ended=$ended, WebView2 processes left=$left"
}

# Read only: the running copy is the user's.
function Invoke-Watched([int]$id) {
  $self = Get-CimInstance Win32_Process -Filter "ProcessId = $id" -Property ProcessId, CreationDate, Name
  if (-not $self -or $self.Name -ne 'liquid-mini.exe') { Stop-Run "process $id is not a liquid-mini.exe" }
  $folder = Join-Path $env:LOCALAPPDATA 'liquid-taskbar\mini\webview'
  for ($round = 1; $round -le $Rounds; $round++) {
    foreach ($state in 'shown', 'hidden', 'shown', 'minimized', 'shown') {
      [void](Read-Host "Round ${round}: make the window $state, then press Enter")
      Add-Sample $state $id $folder
    }
  }
}

function Get-Spread($values, [string]$format) {
  $sorted = @($values | Sort-Object)
  $n = $sorted.Count
  $median = ($sorted[[int][math]::Floor(($n - 1) / 2)] + $sorted[[int][math]::Floor($n / 2)]) / 2
  "{0:$format} ({1:$format}-{2:$format})" -f $median, $sorted[0], $sorted[$n - 1]
}

try {
  # A system without the update leaves the private working set at zero: no other number stands in.
  $w = [long]0; $c = [long]0
  $code = [MiniMem]::Read($PID, [ref]$w, [ref]$c)
  if ($code -ne 0 -or $w -eq 0) {
    Stop-Run "Windows does not give the private working set (error $code): needs Windows 10 or 11 22H2 with the September 2023 update"
  }
  if ($ProcessId -ne 0) {
    Invoke-Watched $ProcessId
  } else {
    if (-not (Test-Path $Exe)) { Stop-Run 'the exe was not found (-Exe)' }
    for ($round = 1; $round -le $Rounds; $round++) { Invoke-Round $round }
    foreach ($check in @(
        @('M1', 'hidden gives memory low, shown gives memory normal'),
        @('M2', 'minimized gives memory low, shown gives memory normal'),
        @('M3', 'the clip plays on in every state'),
        @('M4', 'each change of state gives exactly one memory line'))) {
      $name = $check[0]
      if ($name -ne 'M3' -and ($Baseline -or $script:notSet)) {
        $reason = if ($Baseline) { 'baseline build' } else { "memory level not set, WebView2 $($script:version)" }
        Say "SKIP  $name $($check[1])  ($reason)"
      } else {
        Check "$name $($check[1])" ($script:bad[$name] -eq 0) "states failed: $($script:bad[$name])"
      }
    }
  }
} catch {
  $script:fails++
  # Only our own messages: Windows' can carry paths.
  if ($script:why) { Say "FAIL  $($script:why)" }
  else { Say "FAIL  unexpected error at line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.GetType().Name)" }
} finally {
  # Only what this script started: -ProcessId starts nothing, so nothing happens there.
  try {
    if ($script:app -and -not $script:app.HasExited) {
      [void](Start-Mini ('--qa', '--quit'))
      [void]$script:app.WaitForExit(10000)
    }
  } catch { $script:fails++; Say 'FAIL  clean-up: --quit could not be sent' }
  foreach ($p in $started) {
    try {
      if (-not $p.HasExited) { Stop-Process -InputObject $p -Force }
    } catch { $script:fails++; Say 'FAIL  clean-up: a process this script started is still running' }
  }
  if ($script:app) {
    try {
      $left = @(Get-Tree -1 (Join-Path $qaDir 'webview')).Count
      if ($left) { Say "note: $left WebView2 processes of the QA run are still there" }
    } catch { Say 'note: the WebView2 processes could not be listed' }
  }
  Say "WebView2 $($script:version); median (range) over the samples"
  Say ('{0,-10} {1,-12} {2,-24} {3,-24} {4}' -f 'state', 'processes', 'private WS MB', 'commit MB', 'CPU % of one core')
  foreach ($state in 'shown', 'hidden', 'minimized') {
    $of = @($samples | Where-Object { $_.State -eq $state })
    if ($of.Count) {
      Say ('{0,-10} {1,-12} {2,-24} {3,-24} {4}' -f $state, (Get-Spread ($of | ForEach-Object { $_.Count }) '0'),
        (Get-Spread ($of | ForEach-Object { $_.WorkingSet }) '0.0'), (Get-Spread ($of | ForEach-Object { $_.Commit }) '0.0'),
        (Get-Spread ($of | ForEach-Object { $_.Cpu }) '0.0'))
    }
  }
  New-Item -ItemType Directory -Force $out | Out-Null
  Set-Content -Path (Join-Path $out 'mini-memory.txt') -Value $results -Encoding ASCII
}
if ($script:fails) { exit 1 }
exit 0
