#!/usr/bin/env bash
# OSRS Local Helper installer for Linux and macOS.
#
#   curl -fsSL https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.sh | bash
#
# Prefer to read it first? Download it, read it, then run `bash install.sh`.
#
# What it does. It tells you each step and asks before changing anything:
#   1. Checks for what it needs to build the app: git, a C compiler, Rust,
#      and on Linux the WebKitGTK libraries. Missing pieces are installed
#      only if you say yes (system libraries need your password).
#   2. Downloads the source code into ~/.osrs-local-helper/source
#   3. Builds the app. The first build takes 5-10 minutes.
#   4. Installs it for your user only:
#        Linux: ~/.local/bin/osrs-local-helper and a menu entry
#        macOS: ~/Applications/OSRS Local Helper.app
#      plus the `osrs` command line tool in ~/.local/bin
#   5. Offers to set up a local AI model runner (scripts/install-ai.sh).
#
# Undo it all with scripts/uninstall.sh.
#
# Options:
#   --from-source   Build from source (the default until version 1.0)
#   --prebuilt      Download a ready-made build from GitHub Releases
#   --ref NAME      Branch, tag or commit to build (default: main)
#   --with-ai       Run the AI setup afterwards without asking
#   --no-ai         Skip the AI setup
#   --yes           Answer yes to every question
#   --dry-run       Show what would happen; change nothing
#   --help          Show this help

set -euo pipefail

REPO="SilverBoi78/osrs-local-helper"
REPO_URL="https://github.com/$REPO"
# Override to install from a fork or a local checkout (used by CI).
GIT_URL="${OSRS_HELPER_GIT_URL:-$REPO_URL.git}"
APP_NAME="OSRS Local Helper"
APP_ID="io.github.silverboi78.osrslocalhelper"
MIN_RUST="1.90"

HELPER_HOME="${OSRS_HELPER_HOME:-$HOME/.osrs-local-helper}"
SRC_DIR="$HELPER_HOME/source"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"

MODE="source"
REF="main"
AI="ask"
YES=0
DRY=0

# ---------- output helpers ----------

if [ -t 1 ]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; GOLD=$'\033[38;5;179m'; RED=$'\033[31m'; GREEN=$'\033[32m'; RESET=$'\033[0m'
else
  BOLD=""; DIM=""; GOLD=""; RED=""; GREEN=""; RESET=""
fi

step() { printf '\n%s==>%s %s%s%s\n' "$GOLD" "$RESET" "$BOLD" "$*" "$RESET"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    %s✓%s %s\n' "$GREEN" "$RESET" "$*"; }
die()  { printf '\n%sError:%s %s\n' "$RED" "$RESET" "$*" >&2; exit 1; }

# Print a command, then run it (unless --dry-run).
run() {
  printf '    %s$ %s%s\n' "$DIM" "$*" "$RESET"
  [ "$DRY" -eq 1 ] && return 0
  "$@"
}

# Ask a yes/no question. Reads from the terminal so it works under `curl | bash`.
ask() {
  local question="$1" default="${2:-y}" hint answer
  if [ "$YES" -eq 1 ]; then return 0; fi
  if [ "$default" = "y" ]; then hint="[Y/n]"; else hint="[y/N]"; fi
  if ! { : </dev/tty; } 2>/dev/null; then
    die "can't ask \"$question\" without a terminal. Re-run with --yes to accept every step."
  fi
  printf '    %s %s ' "$question" "$hint" >/dev/tty
  read -r answer </dev/tty || answer=""
  answer="$(printf '%s' "$answer" | tr '[:upper:]' '[:lower:]')"
  [ -z "$answer" ] && answer="$default"
  [ "$answer" = "y" ] || [ "$answer" = "yes" ]
}

have() { command -v "$1" >/dev/null 2>&1; }

usage() {
  if [ -f "$0" ]; then
    sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
  else
    echo "Options: --from-source --prebuilt --ref NAME --with-ai --no-ai --yes --dry-run"
  fi
  exit 0
}

# ---------- arguments ----------

while [ $# -gt 0 ]; do
  case "$1" in
    --from-source) MODE="source" ;;
    --prebuilt) MODE="prebuilt" ;;
    --ref) shift; [ $# -gt 0 ] || die "--ref needs a value"; REF="$1" ;;
    --with-ai) AI="yes" ;;
    --no-ai) AI="no" ;;
    --yes|-y) YES=1 ;;
    --dry-run) DRY=1 ;;
    --help|-h) usage ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
  shift
done

OS="$(uname -s)"
case "$OS" in
  Linux) PLATFORM="linux" ;;
  Darwin) PLATFORM="macos" ;;
  *) die "this script is for Linux and macOS. On Windows, use scripts/install.ps1." ;;
esac

printf '%s%s installer%s\n' "$BOLD" "$APP_NAME" "$RESET"
info "Free and open source. Not affiliated with Jagex."
[ "$DRY" -eq 1 ] && info "${GOLD}Dry run: nothing will be changed.${RESET}"

# ---------- step: prerequisites ----------

linux_packages() {
  if have pacman; then
    echo "pacman"
    echo "sudo pacman -S --needed --noconfirm git webkit2gtk-4.1 base-devel curl wget file openssl libappindicator-gtk3 librsvg xdotool"
  elif have apt-get; then
    echo "apt"
    echo "sudo apt-get install -y git pkg-config libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev"
  elif have dnf; then
    echo "dnf"
    echo "sudo dnf install -y git gcc gcc-c++ make pkgconf webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel"
  else
    echo "unknown"
    echo ""
  fi
}

ensure_system_libs() {
  step "Checking system libraries"
  if [ "$PLATFORM" = "macos" ]; then
    if xcode-select -p >/dev/null 2>&1; then
      ok "Xcode command line tools are installed"
    else
      info "The Xcode command line tools (Apple's compiler) are needed."
      ask "Install them now? A system dialog will open." || die "the command line tools are required to build the app."
      run xcode-select --install || true
      die "finish the Xcode tools install in the dialog, then run this script again."
    fi
    return
  fi

  if have git && have cc && have pkg-config && pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    ok "git, a C compiler and WebKitGTK 4.1 are installed"
    return
  fi
  local info_lines manager cmd
  info_lines="$(linux_packages)"
  manager="$(printf '%s\n' "$info_lines" | sed -n 1p)"
  cmd="$(printf '%s\n' "$info_lines" | sed -n 2p)"
  if [ "$manager" = "unknown" ]; then
    die "couldn't recognise your package manager. Install git, a C compiler and the WebKitGTK 4.1 development
       packages (see https://v2.tauri.app/start/prerequisites/), then run this again."
  fi
  info "Some build libraries are missing. This installs them with $manager (needs your password):"
  ask "Install them now?" || die "the libraries are required to build the app."
  # apt needs a fresh package list first, or installs can fail on a stale index.
  [ "$manager" = "apt" ] && run sudo apt-get update -q
  # Word splitting is intended: $cmd is a fixed command line from linux_packages.
  # shellcheck disable=SC2086
  run $cmd
}

rust_version_ok() {
  local v
  v="$(rustc --version 2>/dev/null | awk '{print $2}')" || return 1
  [ -n "$v" ] || return 1
  # True when $v >= $MIN_RUST (compares major.minor).
  [ "$(printf '%s\n%s\n' "$MIN_RUST" "$v" | sort -t. -k1,1n -k2,2n | head -n1)" = "$MIN_RUST" ]
}

ensure_rust() {
  step "Checking Rust"
  # rustup installs into ~/.cargo/bin; pick it up if it isn't on PATH yet.
  if ! have cargo && [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
  if have cargo && rust_version_ok; then
    ok "Rust $(rustc --version | awk '{print $2}') is installed"
    return
  fi
  if have rustup; then
    info "Your Rust is older than $MIN_RUST."
    ask "Update it with rustup?" || die "Rust $MIN_RUST or newer is required."
    run rustup update stable
    return
  fi
  info "Rust isn't installed. The official installer (rustup) puts it in ~/.cargo, for your user only."
  ask "Install Rust now?" || die "Rust is required to build the app."
  printf '    %s$ curl https://sh.rustup.rs | sh -s -- -y --profile minimal%s\n' "$DIM" "$RESET"
  if [ "$DRY" -eq 0 ]; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
}

# ---------- step: source and build ----------

fetch_source() {
  step "Downloading the source code ($REF)"
  info "Into $SRC_DIR"
  run mkdir -p "$SRC_DIR"
  if [ ! -d "$SRC_DIR/.git" ]; then
    run git -C "$SRC_DIR" init -q
    run git -C "$SRC_DIR" remote add origin "$GIT_URL"
  fi
  run git -C "$SRC_DIR" remote set-url origin "$GIT_URL"
  run git -C "$SRC_DIR" fetch -q --depth 1 origin "$REF"
  run git -C "$SRC_DIR" checkout -q --force FETCH_HEAD
  [ "$DRY" -eq 1 ] || ok "At commit $(git -C "$SRC_DIR" rev-parse --short HEAD)"
}

build() {
  step "Building the app"
  info "This takes 5-10 minutes the first time, and much less after that."
  if [ "$DRY" -eq 1 ]; then
    run cargo build --release --locked -p osrs-desktop -p osrs-cli --features osrs-desktop/custom-protocol
    return
  fi
  (
    cd "$SRC_DIR"
    run cargo build --release --locked -p osrs-desktop -p osrs-cli --features osrs-desktop/custom-protocol
  )
  [ "$DRY" -eq 1 ] || ok "Built"
}

app_version() {
  if [ -f "$SRC_DIR/Cargo.toml" ]; then
    sed -n 's/^version = "\(.*\)"/\1/p' "$SRC_DIR/Cargo.toml" | head -n1
  else
    echo "0.0.0"
  fi
}

# ---------- step: install ----------

install_linux() {
  local exe="$BIN_DIR/osrs-local-helper"
  run mkdir -p "$BIN_DIR" "$DATA_HOME/applications" "$DATA_HOME/icons/hicolor/128x128/apps" "$DATA_HOME/icons/hicolor/512x512/apps"
  run install -m 755 "$SRC_DIR/target/release/osrs-local-helper" "$exe"
  run install -m 755 "$SRC_DIR/target/release/osrs" "$BIN_DIR/osrs"
  run install -m 644 "$SRC_DIR/crates/osrs-desktop/icons/128x128.png" "$DATA_HOME/icons/hicolor/128x128/apps/$APP_ID.png"
  run install -m 644 "$SRC_DIR/crates/osrs-desktop/icons/icon.png" "$DATA_HOME/icons/hicolor/512x512/apps/$APP_ID.png"
  local desktop="$DATA_HOME/applications/$APP_ID.desktop"
  info "Writing menu entry $desktop"
  if [ "$DRY" -eq 0 ]; then
    cat >"$desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$APP_NAME
Comment=A local, open-source helper for Old School RuneScape
Exec="$exe"
Icon=$APP_ID
Terminal=false
Categories=Game;
StartupWMClass=osrs-local-helper
EOF
    have update-desktop-database && update-desktop-database -q "$DATA_HOME/applications" 2>/dev/null || true
  fi
  ok "Installed: $exe"
}

install_macos() {
  local app="$HOME/Applications/$APP_NAME.app" version
  version="$(app_version)"
  run mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$BIN_DIR"
  run install -m 755 "$SRC_DIR/target/release/osrs-local-helper" "$app/Contents/MacOS/osrs-local-helper"
  run install -m 644 "$SRC_DIR/crates/osrs-desktop/icons/icon.icns" "$app/Contents/Resources/icon.icns"
  run install -m 755 "$SRC_DIR/target/release/osrs" "$BIN_DIR/osrs"
  info "Writing $app/Contents/Info.plist"
  if [ "$DRY" -eq 0 ]; then
    cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>$APP_ID</string>
  <key>CFBundleExecutable</key><string>osrs-local-helper</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
  fi
  ok "Installed: $app"
}

# ---------- prebuilt (after 1.0) ----------

install_prebuilt() {
  step "Looking for a ready-made build"
  local api="https://api.github.com/repos/$REPO/releases/latest" json
  if ! json="$(curl -fsSL "$api" 2>/dev/null)"; then
    die "no release has been published yet. The project stays in testing until 1.0,
       so build from source instead: run this script with --from-source (the default)."
  fi
  local pattern url
  if [ "$PLATFORM" = "linux" ]; then pattern='_amd64\.AppImage"'; else pattern='_universal\.dmg"'; fi
  url="$(printf '%s' "$json" | grep -o '"browser_download_url": *"[^"]*' | sed 's/.*"//' | grep -E "${pattern%\"}$" | head -n1)"
  [ -n "$url" ] || die "the latest release has no build for this system. Use --from-source."
  local tmp
  tmp="$(mktemp -d)"
  run curl -fL --progress-bar -o "$tmp/download" "$url"
  if [ "$PLATFORM" = "linux" ]; then
    run mkdir -p "$BIN_DIR"
    run install -m 755 "$tmp/download" "$BIN_DIR/osrs-local-helper"
    ok "Installed: $BIN_DIR/osrs-local-helper (AppImage)"
  else
    local mount="$tmp/mnt"
    run mkdir -p "$mount" "$HOME/Applications"
    run hdiutil attach -quiet -nobrowse -mountpoint "$mount" "$tmp/download"
    run cp -R "$mount/$APP_NAME.app" "$HOME/Applications/"
    run hdiutil detach -quiet "$mount"
    ok "Installed: $HOME/Applications/$APP_NAME.app"
  fi
  rm -rf "$tmp"
}

# ---------- main ----------

if [ "$MODE" = "source" ]; then
  ensure_system_libs
  ensure_rust
  fetch_source
  build
  step "Installing for your user"
  if [ "$PLATFORM" = "linux" ]; then install_linux; else install_macos; fi
else
  install_prebuilt
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) info "${GOLD}Note:${RESET} $BIN_DIR isn't on your PATH, so the \`osrs\` command won't be found yet."
     info "Add this line to your shell's startup file (~/.bashrc, ~/.zshrc):"
     info "  export PATH=\"$BIN_DIR:\$PATH\"" ;;
esac

# ---------- AI ----------

run_ai=0
case "$AI" in
  yes) run_ai=1 ;;
  no) run_ai=0 ;;
  ask)
    step "Local AI (optional)"
    info "Chat needs a model runner such as Ollama or LM Studio. Everything else works without one."
    if ask "Set one up now?" n; then run_ai=1; fi ;;
esac
if [ "$run_ai" -eq 1 ]; then
  ai_args=()
  [ "$YES" -eq 1 ] && ai_args+=(--yes)
  [ "$DRY" -eq 1 ] && ai_args+=(--dry-run)
  script="$SRC_DIR/scripts/install-ai.sh"
  if [ ! -f "$script" ]; then
    # Prebuilt installs have no source checkout; fetch the script itself.
    script="$(mktemp)"
    curl -fsSL "https://raw.githubusercontent.com/$REPO/$REF/scripts/install-ai.sh" -o "$script"
  fi
  # ${arr[@]+...} keeps bash 3.2 (macOS) happy with an empty array under `set -u`.
  bash "$script" ${ai_args[@]+"${ai_args[@]}"}
fi

step "Done"
if [ "$PLATFORM" = "linux" ]; then
  info "Open \"$APP_NAME\" from your app menu, or run: osrs-local-helper"
else
  info "Open \"$APP_NAME\" from ~/Applications or Launchpad."
fi
info "Remove it any time with: bash $SRC_DIR/scripts/uninstall.sh"
info "Found a problem? Please tell us: $REPO_URL/issues/new/choose"
