<#
.SYNOPSIS
  Remove OSRS Local Helper from Windows.

.DESCRIPTION
  Removes the app, the Start menu shortcut, the PATH entry and the
  downloaded source code. It asks before deleting your settings and cached
  data. Ollama, LM Studio and their models are separate apps, so they're left
  alone.

.PARAMETER Yes
  Answer yes to every question (including deleting your data).
.PARAMETER DryRun
  Show what would happen; change nothing.
#>
[CmdletBinding()]
param(
  [switch]$Yes,
  [switch]$DryRun
)

$ErrorActionPreference = "Stop"

$AppName = "OSRS Local Helper"
$AppId = "io.github.silverboi78.osrslocalhelper"
$HelperHome = if ($env:OSRS_HELPER_HOME) { $env:OSRS_HELPER_HOME } else { Join-Path $env:USERPROFILE ".osrs-local-helper" }
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\$AppName"
$Shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$AppName.lnk"
$Settings = Join-Path $env:APPDATA "osrs-local-helper"

function Step($text) { Write-Host ""; Write-Host "==> $text" -ForegroundColor Yellow }
function Info($text) { Write-Host "    $text" }
function Ok($text) { Write-Host "    + $text" -ForegroundColor Green }
function Ask($question, [bool]$defaultYes = $true) {
  if ($Yes) { return $true }
  $hint = if ($defaultYes) { "[Y/n]" } else { "[y/N]" }
  $answer = Read-Host "    $question $hint"
  if ([string]::IsNullOrWhiteSpace($answer)) { return $defaultYes }
  return @("y", "yes") -contains $answer.Trim().ToLower()
}
function Remove($path) {
  if (-not (Test-Path $path)) { return }
  Write-Host "    > remove $path" -ForegroundColor DarkGray
  if (-not $DryRun) { Remove-Item -Recurse -Force $path }
}

Write-Host "Uninstall $AppName" -ForegroundColor White
if ($DryRun) { Info "Dry run: nothing will be changed." }

Step "Removing the app"
Get-Process -Name "osrs-local-helper" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Remove $InstallDir
Remove $Shortcut
# The app's web view keeps its own storage under the app id.
Remove (Join-Path $env:LOCALAPPDATA $AppId)
$user = [Environment]::GetEnvironmentVariable("Path", "User")
if ($user -and ($user -split ";") -contains $InstallDir) {
  Info "Removing $InstallDir from your PATH"
  if (-not $DryRun) {
    $kept = ($user -split ";") | Where-Object { $_ -and $_ -ne $InstallDir }
    [Environment]::SetEnvironmentVariable("Path", ($kept -join ";"), "User")
  }
}
Ok "App removed"

Step "Removing the downloaded source code and build files"
Remove $HelperHome
Ok "Removed $HelperHome"

Step "Your settings and cached data"
Info "Settings and data: $Settings (cached prices, stat history)"
if (Ask "Delete these too?" $false) {
  Remove $Settings
  Ok "Deleted"
} else {
  Info "Kept. Reinstalling later will pick them up again."
}

Step "Done"
Info "Ollama and LM Studio weren't touched. Remove them from Settings > Apps if you want."
