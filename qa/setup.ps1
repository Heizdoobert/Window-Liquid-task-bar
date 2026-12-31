<#
.SYNOPSIS
  Checks the Windows setup file on a throw-away machine: a quiet install, the installed files and
  entries, an update, and a quiet uninstall. The dock is never started. It installs and removes
  Glassbar for this user, so it runs only on a GitHub Actions runner or with -Force, and never
  where Glassbar is already installed or running. Exit code 0 = all pass, 1 = a check failed,
  2 = not started.
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\setup.ps1 -Setup dist\Glassbar-Setup-1.1.0.exe
#>
param(
  [Parameter(Mandatory = $true)][string]$Setup,
  [switch]$Force
)
$ErrorActionPreference = 'Stop'

function Stop-Early([string]$why) { Write-Host "Not started: $why"; exit 2 }

if ($env:GITHUB_ACTIONS -ne 'true' -and -not $Force) { Stop-Early 'this installs and removes Glassbar. It runs on GitHub Actions, or with -Force.' }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Glassbar'
$exe = Join-Path $dir 'Glassbar.exe'
$mini = Join-Path $dir 'liquid-mini.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glassbar'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Glassbar.lnk'
if (Test-Path $dir) { Stop-Early "$dir exists already." }
if (Get-Process -Name Glassbar, liquid-mini -ErrorAction SilentlyContinue) { Stop-Early 'Glassbar or the mini player is running.' }
$Setup = (Resolve-Path $Setup).Path
# The program knows that it is a setup by its name.
if ((Split-Path $Setup -Leaf) -notmatch 'setup') { Stop-Early 'the file name must contain "setup".' }

$script:failed = 0
function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failed++ }
}

# Runs a program and waits for its exit code. One that hangs (a box, for instance) is ended.
function Invoke-Wait([string]$path, [string]$arguments) {
  $p = Start-Process -FilePath $path -ArgumentList $arguments -PassThru
  $null = $p.Handle  # Without this, Windows PowerShell 5.1 loses the exit code.
  if (-not $p.WaitForExit(120000)) { $p.Kill(); return -1 }
  return $p.ExitCode
}

function Test-Installed([string]$when) {
  foreach ($name in 'Glassbar.exe', 'liquid-mini.exe', 'WebView2Loader.dll', 'LICENSE', 'THIRD-PARTY-NOTICES.md', 'crates-windows.txt') {
    Check "$when : $name is there" (Test-Path (Join-Path $dir $name))
  }
  Check "$when : no .new file is left" (-not (Test-Path (Join-Path $dir '*.new')))
  $e = Get-ItemProperty $entry -ErrorAction SilentlyContinue
  Check "$when : Installed apps entry" ($e.DisplayName -eq 'Glassbar' -and $e.Publisher -eq 'Heizdoobert' -and $e.UninstallString -like '*--uninstall*' -and $e.EstimatedSize -gt 0)
  Check "$when : Start menu shortcut" (Test-Path $link)
  Check "$when : the dock was not started" (-not (Get-Process -Name Glassbar -ErrorAction SilentlyContinue))
}

function Get-RunValue { (Get-ItemProperty $run -ErrorAction SilentlyContinue).Glassbar }

$info = (Get-Item $Setup).VersionInfo
Check 'the setup file has version details' ($info.ProductName -eq 'Glassbar' -and $info.CompanyName -eq 'Heizdoobert' -and [bool]$info.FileVersion)

$player = $null
try {
  Check 'first install: exit code 0' ((Invoke-Wait $Setup '--quiet') -eq 0)
  Test-Installed 'first install'
  Check 'first install: not started with Windows' (-not (Get-RunValue))

  # Returns before any web view: proves that the program finds its DLL.
  Check 'liquid-mini --quit: exit code 0' ((Invoke-Wait $mini '--quit') -eq 0)

  # An update over a running mini player, where the machine has the WebView2 Runtime to run it.
  $client = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
  $webview = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\$client", "HKCU:\Software\$client" -ErrorAction SilentlyContinue
  if ($webview) {
    $player = Start-Process -FilePath $mini -PassThru
    Start-Sleep -Seconds 5
    Check 'the mini player stays open' (-not $player.HasExited)
  } else {
    Write-Host 'SKIP  no WebView2 Runtime: the update runs over an idle mini player'
  }
  # An update keeps "Start with Windows".
  Set-ItemProperty $run -Name Glassbar -Value "`"$exe`" --signin"
  # A changed file: proves that the update replaces what is there.
  $licence = Join-Path $dir 'LICENSE'
  $original = (Get-FileHash $licence).Hash
  Set-Content $licence 'changed by qa\setup.ps1'
  Check 'update: exit code 0' ((Invoke-Wait $Setup '--quiet') -eq 0)
  Test-Installed 'update'
  Check 'update: LICENSE is replaced' ((Get-FileHash $licence).Hash -eq $original)
  Check 'update: still starts with Windows' ([bool](Get-RunValue))
  if ($player) { Check 'update: the mini player was stopped' ($player.WaitForExit(5000)) }

  Check 'uninstall: exit code 0' ((Invoke-Wait $exe '--uninstall --quiet') -eq 0)
  Check 'uninstall: the program folder is gone' (-not (Test-Path $dir))
  Check 'uninstall: no Installed apps entry' (-not (Test-Path $entry))
  Check 'uninstall: no Run value' (-not (Get-RunValue))
  Check 'uninstall: no shortcut' (-not (Test-Path $link))
} finally {
  if ($player -and -not $player.HasExited) { $player.Kill() }
}

if ($script:failed) { Write-Host "$script:failed checks failed"; exit 1 }
Write-Host 'All checks passed'
exit 0
