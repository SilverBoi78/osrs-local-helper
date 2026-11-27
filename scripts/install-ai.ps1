<#
.SYNOPSIS
  Optional: set up a local AI model runner for OSRS Local Helper on Windows.

.DESCRIPTION
  What it does. It tells you each step and asks before changing anything:
    1. Looks for a runner you already have. If LM Studio is installed, the
       helper uses it and nothing new is installed.
    2. Otherwise installs Ollama (free, open source) with winget, or with
       Ollama's official installer if winget isn't available.
    3. Leaves choosing the model to the app. It checks your GPU and memory,
       suggests a model that fits, shows the download size, and downloads it.
       You can do that in the app (Settings > Local AI model), or here with
       `osrs ai setup`.

.PARAMETER Yes
  Answer yes to every question.
.PARAMETER DryRun
  Show what would happen; change nothing.
#>
[CmdletBinding()]
param(
  [switch]$Yes,
  [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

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
function Run([string]$display, [scriptblock]$action) {
  Write-Host "    > $display" -ForegroundColor DarkGray
  if ($DryRun) { return }
  & $action
}
function Have($name) { [bool](Get-Command $name -ErrorAction SilentlyContinue) }
function Answers($url) {
  try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 $url | Out-Null; return $true } catch { return $false }
}

Write-Host "Local AI setup for OSRS Local Helper" -ForegroundColor White
if ($DryRun) { Info "Dry run: nothing will be changed." }

$lms = Join-Path $env:USERPROFILE ".lmstudio\bin\lms.exe"
$lmStudioApp = Join-Path $env:LOCALAPPDATA "Programs\LM Studio\LM Studio.exe"
$ollamaExe = Join-Path $env:LOCALAPPDATA "Programs\Ollama\ollama.exe"
$runner = $null

Step "Looking for a model runner you already have"
if (Answers "http://localhost:11434/api/version") {
  Ok "Ollama is running"; $runner = "ollama"
} elseif (Answers "http://localhost:1234/v1/models") {
  Ok "LM Studio's server is running"; $runner = "lmstudio"
} elseif ((Test-Path $lms) -or (Test-Path $lmStudioApp)) {
  Ok "LM Studio is installed"; $runner = "lmstudio"
  if (Test-Path $lms) {
    Info "Its server isn't running. The helper talks to it on port 1234."
    if (Ask "Start LM Studio's server now?") { Run "lms server start" { & $lms server start } }
    else { Info "Start it later from LM Studio's Developer tab." }
  } else {
    Info "Start its server from LM Studio's Developer tab so the helper can reach it."
  }
} elseif ((Have "ollama") -or (Test-Path $ollamaExe)) {
  Ok "Ollama is installed"; $runner = "ollama"
  if (Ask "Start Ollama now?") {
    $exe = if (Have "ollama") { "ollama" } else { $ollamaExe }
    Run "ollama serve (in the background)" { Start-Process -WindowStyle Hidden -FilePath $exe -ArgumentList "serve" }
  }
}

if (-not $runner) {
  Step "Installing Ollama"
  Info "No model runner found. Ollama is free and open source, and works with NVIDIA,"
  Info "AMD and Intel GPUs, or just the processor."
  if (-not (Ask "Install Ollama now?")) { Info "Skipped. You can install it later from https://ollama.com/download"; exit 0 }
  if (Have "winget") {
    Run "winget install --id Ollama.Ollama -e" {
      winget install --id Ollama.Ollama -e --accept-package-agreements --accept-source-agreements
    }
  } else {
    Info "This runs Ollama's official installer from https://ollama.com/install.ps1"
    Run "irm https://ollama.com/install.ps1 | iex" { Invoke-RestMethod https://ollama.com/install.ps1 | Invoke-Expression }
  }
  Ok "Ollama installed"
}

Step "Choosing a model"
Info "The helper picks a model that fits your GPU and memory, and shows the download size first."
$osrs = Get-Command osrs -ErrorAction SilentlyContinue
if (-not $osrs) {
  $candidate = Join-Path $env:LOCALAPPDATA "Programs\OSRS Local Helper\osrs.exe"
  if (Test-Path $candidate) { $osrs = $candidate }
}
if ($osrs -and (Ask "Pick and download the model now, from this terminal?")) {
  if ($Yes) { Run "osrs ai setup --yes" { & $osrs ai setup --yes } }
  else { Run "osrs ai setup" { & $osrs ai setup } }
} else {
  Info "Open OSRS Local Helper and go to Settings > Local AI model to download it there."
}

Step "Done"
