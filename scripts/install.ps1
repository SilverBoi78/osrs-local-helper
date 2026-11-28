<#
.SYNOPSIS
  OSRS Local Helper installer for Windows.

.DESCRIPTION
  Run it from PowerShell:

    irm https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.ps1 | iex

  Prefer to read it first? Download it, read it, then run:

    powershell -ExecutionPolicy Bypass -File install.ps1

  What it does. It tells you each step and asks before changing anything:
    1. Checks for what it needs to build the app: Git, the Microsoft C++
       Build Tools, the WebView2 runtime (built into Windows 10 and 11) and
       Rust. Missing pieces are installed only if you say yes.
    2. Downloads the source code into %USERPROFILE%\.osrs-local-helper\source
    3. Builds the app. The first build takes 5-15 minutes.
    4. Installs it for your user only, into
       %LOCALAPPDATA%\Programs\OSRS Local Helper, with a Start menu shortcut,
       and adds the `osrs` command line tool to your PATH.
    5. Offers to set up a local AI model runner (install-ai.ps1).

  Undo it all with uninstall.ps1.

.PARAMETER Prebuilt
  Download a ready-made build from GitHub Releases instead of building.
  (Building from source is the default, and also installs the `osrs` command.)
.PARAMETER Ref
  Branch, tag or commit to build. Default: main.
.PARAMETER WithAI
  Run the AI setup afterwards without asking.
.PARAMETER NoAI
  Skip the AI setup.
.PARAMETER Yes
  Answer yes to every question.
.PARAMETER DryRun
  Show what would happen; change nothing.
#>
[CmdletBinding()]
param(
  [switch]$FromSource,
  [switch]$Prebuilt,
  [string]$Ref = "main",
  [switch]$WithAI,
  [switch]$NoAI,
  [switch]$Yes,
  [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$Repo = "SilverBoi78/osrs-local-helper"
$RepoUrl = "https://github.com/$Repo"
$GitUrl = if ($env:OSRS_HELPER_GIT_URL) { $env:OSRS_HELPER_GIT_URL } else { "$RepoUrl.git" }
$AppName = "OSRS Local Helper"
$HelperHome = if ($env:OSRS_HELPER_HOME) { $env:OSRS_HELPER_HOME } else { Join-Path $env:USERPROFILE ".osrs-local-helper" }
$SrcDir = Join-Path $HelperHome "source"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\$AppName"
$Shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$AppName.lnk"
$MinRust = [version]"1.90"

# ---------- output helpers ----------

function Step($text) { Write-Host ""; Write-Host "==> $text" -ForegroundColor Yellow }
function Info($text) { Write-Host "    $text" }
function Ok($text) { Write-Host "    + $text" -ForegroundColor Green }
function Fail($text) { Write-Host ""; Write-Host "Error: $text" -ForegroundColor Red; exit 1 }

function Ask($question, [bool]$defaultYes = $true) {
  if ($Yes) { return $true }
  $hint = if ($defaultYes) { "[Y/n]" } else { "[y/N]" }
  $answer = Read-Host "    $question $hint"
  if ([string]::IsNullOrWhiteSpace($answer)) { return $defaultYes }
  return @("y", "yes") -contains $answer.Trim().ToLower()
}

# Print a command, then run it (unless -DryRun). Fails on a non-zero exit code.
function Run([string]$display, [scriptblock]$action) {
  Write-Host "    > $display" -ForegroundColor DarkGray
  if ($DryRun) { return }
  $global:LASTEXITCODE = 0
  & $action
  if ($LASTEXITCODE -ne 0) { Fail "this step failed (exit code $LASTEXITCODE): $display" }
}

function Have($name) { [bool](Get-Command $name -ErrorAction SilentlyContinue) }

function Refresh-Path {
  $machine = [Environment]::GetEnvironmentVariable("Path", "Machine")
  $user = [Environment]::GetEnvironmentVariable("Path", "User")
  $env:Path = "$machine;$user;$(Join-Path $env:USERPROFILE '.cargo\bin')"
}

function Have-Winget {
  if (Have "winget") { return $true }
  Fail "winget (the Windows package manager) wasn't found. Install 'App Installer' from the Microsoft Store, or install the missing tool by hand, then run this again."
}

Write-Host "$AppName installer" -ForegroundColor White
Info "Free and open source. Not affiliated with Jagex."
if ($DryRun) { Info "Dry run: nothing will be changed." }

# ---------- prerequisites ----------

function Ensure-Git {
  Step "Checking Git"
  if (Have "git") { Ok "Git is installed"; return }
  Info "Git is needed to download the source code."
  if (-not (Ask "Install Git with winget?")) { Fail "Git is required." }
  Have-Winget | Out-Null
  Run "winget install --id Git.Git -e" { winget install --id Git.Git -e --accept-package-agreements --accept-source-agreements }
  Refresh-Path
}

function Ensure-BuildTools {
  Step "Checking the Microsoft C++ Build Tools"
  $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
  if (Test-Path $vswhere) {
    $found = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($found) { Ok "C++ build tools found at $found"; return }
  }
  Info "Rust needs Microsoft's C++ build tools on Windows (about 2-4 GB, from Microsoft)."
  if (-not (Ask "Install them with winget? Windows may ask for permission.")) { Fail "the C++ build tools are required." }
  Have-Winget | Out-Null
  Run "winget install --id Microsoft.VisualStudio.2022.BuildTools -e (C++ workload)" {
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements `
      --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  }
}

function Ensure-WebView2 {
  Step "Checking WebView2"
  $keys = @(
    "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
  )
  foreach ($key in $keys) {
    $pv = (Get-ItemProperty -Path $key -Name pv -ErrorAction SilentlyContinue).pv
    if ($pv -and $pv -ne "0.0.0.0") { Ok "WebView2 $pv is installed"; return }
  }
  Info "The app draws its window with Microsoft's WebView2 runtime."
  if (-not (Ask "Install WebView2 with winget?")) { Fail "WebView2 is required." }
  Have-Winget | Out-Null
  Run "winget install --id Microsoft.EdgeWebView2Runtime -e" {
    winget install --id Microsoft.EdgeWebView2Runtime -e --accept-package-agreements --accept-source-agreements
  }
}

function Rust-Ok {
  if (-not (Have "rustc")) { return $false }
  $text = (& rustc --version) -split " "
  try { return ([version]($text[1] -replace "-.*$", "")) -ge $MinRust } catch { return $false }
}

function Ensure-Rust {
  Step "Checking Rust"
  Refresh-Path
  if ((Have "cargo") -and (Rust-Ok)) { Ok "Rust $(((& rustc --version) -split ' ')[1]) is installed"; return }
  if (Have "rustup") {
    Info "Your Rust is older than $MinRust."
    if (-not (Ask "Update it with rustup?")) { Fail "Rust $MinRust or newer is required." }
    Run "rustup update stable" { rustup update stable }
    return
  }
  Info "Rust isn't installed. The official installer (rustup) puts it in %USERPROFILE%\.cargo, for your user only."
  if (-not (Ask "Install Rust now?")) { Fail "Rust is required to build the app." }
  $init = Join-Path $env:TEMP "rustup-init.exe"
  Run "download https://win.rustup.rs/x86_64" { Invoke-WebRequest -UseBasicParsing "https://win.rustup.rs/x86_64" -OutFile $init }
  Run "rustup-init.exe -y --profile minimal" { & $init -y --profile minimal }
  Refresh-Path
}

# ---------- source and build ----------

function Fetch-Source {
  Step "Downloading the source code ($Ref)"
  Info "Into $SrcDir"
  if (-not $DryRun) { New-Item -ItemType Directory -Force -Path $SrcDir | Out-Null }
  if (-not (Test-Path (Join-Path $SrcDir ".git"))) {
    Run "git init" { git -C $SrcDir init -q }
    Run "git remote add origin $GitUrl" { git -C $SrcDir remote add origin $GitUrl }
  }
  Run "git remote set-url origin $GitUrl" { git -C $SrcDir remote set-url origin $GitUrl }
  Run "git fetch --depth 1 origin $Ref" { git -C $SrcDir fetch -q --depth 1 origin $Ref }
  Run "git checkout FETCH_HEAD" { git -C $SrcDir checkout -q --force FETCH_HEAD }
  if (-not $DryRun) { Ok "At commit $(git -C $SrcDir rev-parse --short HEAD)" }
}

function Build-App {
  Step "Building the app"
  Info "This takes 5-15 minutes the first time, and much less after that."
  Push-Location $SrcDir
  try {
    Run "cargo build --release --locked -p osrs-desktop -p osrs-cli --features osrs-desktop/custom-protocol" {
      cargo build --release --locked -p osrs-desktop -p osrs-cli --features osrs-desktop/custom-protocol
    }
  } finally { Pop-Location }
  if (-not $DryRun) { Ok "Built" }
}

# ---------- install ----------

function Add-ToUserPath($dir) {
  $user = [Environment]::GetEnvironmentVariable("Path", "User")
  $parts = @()
  if ($user) { $parts = $user -split ";" | Where-Object { $_ } }
  if ($parts -contains $dir) { return }
  Info "Adding $dir to your PATH (for the osrs command)"
  if (-not $DryRun) { [Environment]::SetEnvironmentVariable("Path", (($parts + $dir) -join ";"), "User") }
}

function New-Shortcut($target) {
  Info "Creating Start menu shortcut"
  if ($DryRun) { return }
  $shell = New-Object -ComObject WScript.Shell
  $link = $shell.CreateShortcut($Shortcut)
  $link.TargetPath = $target
  $link.WorkingDirectory = $InstallDir
  $link.IconLocation = "$target,0"
  $link.Description = "A local, open-source helper for Old School RuneScape"
  $link.Save()
}

function Install-FromBuild {
  Step "Installing for your user"
  $exe = Join-Path $InstallDir "osrs-local-helper.exe"
  if (-not $DryRun) { New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null }
  Run "copy osrs-local-helper.exe and osrs.exe to $InstallDir" {
    Copy-Item -Force (Join-Path $SrcDir "target\release\osrs-local-helper.exe") $exe
    Copy-Item -Force (Join-Path $SrcDir "target\release\osrs.exe") (Join-Path $InstallDir "osrs.exe")
  }
  New-Shortcut $exe
  Add-ToUserPath $InstallDir
  Ok "Installed: $exe"
}

function Install-Prebuilt {
  Step "Looking for a ready-made build"
  try {
    $release = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$Repo/releases/latest"
  } catch {
    Fail "couldn't reach GitHub Releases. Check your connection, or build from source instead (the default)."
  }
  $asset = $release.assets | Where-Object { $_.name -like "*_x64-setup.exe" } | Select-Object -First 1
  if (-not $asset) { Fail "the latest release has no Windows installer. Build from source instead." }
  $setup = Join-Path $env:TEMP $asset.name
  Run "download $($asset.name)" { Invoke-WebRequest -UseBasicParsing $asset.browser_download_url -OutFile $setup }
  Run "$($asset.name) /S" { Start-Process -Wait -FilePath $setup -ArgumentList "/S" }
  Ok "Installed"
}

# ---------- main ----------

if ($Prebuilt) {
  Install-Prebuilt
} else {
  Ensure-Git
  Ensure-BuildTools
  Ensure-WebView2
  Ensure-Rust
  Fetch-Source
  Build-App
  Install-FromBuild
}

# ---------- AI ----------

$runAi = $false
if ($WithAI) { $runAi = $true }
elseif (-not $NoAI) {
  Step "Local AI (optional)"
  Info "Chat needs a model runner such as Ollama or LM Studio. Everything else works without one."
  $runAi = Ask "Set one up now?" $false
}
if ($runAi) {
  $aiScript = Join-Path $SrcDir "scripts\install-ai.ps1"
  if (-not (Test-Path $aiScript)) {
    $aiScript = Join-Path $env:TEMP "osrs-install-ai.ps1"
    Invoke-WebRequest -UseBasicParsing "https://raw.githubusercontent.com/$Repo/$Ref/scripts/install-ai.ps1" -OutFile $aiScript
  }
  $aiArgs = @{}
  if ($Yes) { $aiArgs.Yes = $true }
  if ($DryRun) { $aiArgs.DryRun = $true }
  & $aiScript @aiArgs
}

Step "Done"
Info "Open `"$AppName`" from the Start menu."
Info "Open a new terminal to use the osrs command."
Info "Remove it any time with: powershell -ExecutionPolicy Bypass -File `"$SrcDir\scripts\uninstall.ps1`""
Info "Found a problem? Please tell us: $RepoUrl/issues/new/choose"
