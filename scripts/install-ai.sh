#!/usr/bin/env bash
# Optional: set up a local AI model runner for OSRS Local Helper (Linux and macOS).
#
#   bash scripts/install-ai.sh
#
# What it does. It tells you each step and asks before changing anything:
#   1. Looks for a runner you already have. If LM Studio is installed, the
#      helper uses it and nothing new is installed.
#   2. Otherwise installs Ollama (free, open source) with Ollama's own
#      official installer. On Linux that needs your password, because it sets
#      up a background service.
#   3. Leaves choosing the model to the app. It checks your GPU and memory,
#      suggests a model that fits, shows the download size, and downloads it.
#      You can do that in the app (Settings > Local AI model), or here with
#      `osrs ai setup`.
#
# Options:
#   --yes       Answer yes to every question
#   --dry-run   Show what would happen; change nothing
#   --help      Show this help

set -euo pipefail

YES=0
DRY=0
OLLAMA_URL="http://localhost:11434"
LMSTUDIO_URL="http://localhost:1234"

if [ -t 1 ]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; GOLD=$'\033[38;5;179m'; RED=$'\033[31m'; GREEN=$'\033[32m'; RESET=$'\033[0m'
else
  BOLD=""; DIM=""; GOLD=""; RED=""; GREEN=""; RESET=""
fi
step() { printf '\n%s==>%s %s%s%s\n' "$GOLD" "$RESET" "$BOLD" "$*" "$RESET"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    %s✓%s %s\n' "$GREEN" "$RESET" "$*"; }
die()  { printf '\n%sError:%s %s\n' "$RED" "$RESET" "$*" >&2; exit 1; }
run() {
  printf '    %s$ %s%s\n' "$DIM" "$*" "$RESET"
  [ "$DRY" -eq 1 ] && return 0
  "$@"
}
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
answers() { curl -fs -m 2 "$1" >/dev/null 2>&1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --yes|-y) YES=1 ;;
    --dry-run) DRY=1 ;;
    --help|-h)
      if [ -f "$0" ]; then sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'; else echo "Options: --yes --dry-run"; fi
      exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
  shift
done

case "$(uname -s)" in
  Linux) PLATFORM="linux" ;;
  Darwin) PLATFORM="macos" ;;
  *) die "this script is for Linux and macOS. On Windows, use scripts/install-ai.ps1." ;;
esac

LMS=""
for candidate in "$HOME/.lmstudio/bin/lms" "$(command -v lms 2>/dev/null || true)"; do
  if [ -n "$candidate" ] && [ -x "$candidate" ]; then LMS="$candidate"; break; fi
done

lmstudio_installed() {
  [ -n "$LMS" ] || [ -d "/Applications/LM Studio.app" ] || [ -d "$HOME/Applications/LM Studio.app" ] \
    || ls "$HOME"/Desktop/LM-Studio*.AppImage "$HOME"/Applications/LM-Studio*.AppImage >/dev/null 2>&1
}

printf '%sLocal AI setup for OSRS Local Helper%s\n' "$BOLD" "$RESET"
[ "$DRY" -eq 1 ] && info "${GOLD}Dry run: nothing will be changed.${RESET}"

step "Looking for a model runner you already have"
RUNNER=""
if answers "$OLLAMA_URL/api/version"; then
  ok "Ollama is running"
  RUNNER="ollama"
elif answers "$LMSTUDIO_URL/v1/models"; then
  ok "LM Studio's server is running"
  RUNNER="lmstudio"
elif lmstudio_installed; then
  ok "LM Studio is installed"
  RUNNER="lmstudio"
  if [ -n "$LMS" ]; then
    info "Its server isn't running. The helper talks to it on port 1234."
    if ask "Start LM Studio's server now?"; then
      run "$LMS" server start
    else
      info "Start it later from LM Studio (Developer tab) or with: $LMS server start"
    fi
  else
    info "Start its server from LM Studio's Developer tab so the helper can reach it."
  fi
elif have ollama; then
  ok "Ollama is installed"
  RUNNER="ollama"
  info "It isn't running right now."
  if [ "$PLATFORM" = "macos" ]; then
    ask "Start Ollama now?" && run open -a Ollama
  elif have systemctl && systemctl list-unit-files ollama.service >/dev/null 2>&1; then
    ask "Start the Ollama service now? (needs your password)" && run sudo systemctl start ollama
  else
    info "Start it with: ollama serve"
  fi
fi

if [ -z "$RUNNER" ]; then
  step "Installing Ollama"
  info "No model runner found. Ollama is free and open source, and works with NVIDIA,"
  info "AMD and Intel GPUs, Apple Silicon, or just the processor."
  if [ "$PLATFORM" = "linux" ]; then
    info "This runs Ollama's official installer from https://ollama.com/install.sh."
    info "It installs to /usr/local and sets up a background service, so it needs your password."
    ask "Install Ollama now?" || { info "Skipped. You can install it later from https://ollama.com/download"; exit 0; }
    printf '    %s$ curl -fsSL https://ollama.com/install.sh | sh%s\n' "$DIM" "$RESET"
    [ "$DRY" -eq 1 ] || curl -fsSL https://ollama.com/install.sh | sh
  else
    if have brew; then
      info "This installs Ollama with Homebrew and starts it in the background."
      ask "Install Ollama now?" || { info "Skipped. You can install it later from https://ollama.com/download"; exit 0; }
      run brew install ollama
      run brew services start ollama
    else
      info "On a Mac, Ollama comes as a regular app. Opening its download page."
      run open "https://ollama.com/download"
      info "Install it, open it once, then run this script again."
      exit 0
    fi
  fi
  RUNNER="ollama"
  ok "Ollama installed"
fi

step "Choosing a model"
info "The helper picks a model that fits your GPU and memory, and shows the download size first."
OSRS=""
for candidate in "$(command -v osrs 2>/dev/null || true)" "${XDG_BIN_HOME:-$HOME/.local/bin}/osrs"; do
  if [ -n "$candidate" ] && [ -x "$candidate" ]; then OSRS="$candidate"; break; fi
done
if [ -n "$OSRS" ] && ask "Pick and download the model now, from this terminal?"; then
  if [ "$YES" -eq 1 ]; then run "$OSRS" ai setup --yes; else run "$OSRS" ai setup; fi
else
  info "Open OSRS Local Helper and go to Settings > Local AI model to download it there."
fi

step "Done"
info "Ollama models live in ~/.ollama. LM Studio models live in ~/.lmstudio."
