#!/usr/bin/env bash
# Remove OSRS Local Helper from Linux or macOS.
#
#   bash ~/.osrs-local-helper/source/scripts/uninstall.sh
#
# Removes the app, the `osrs` command, the menu entry and the downloaded
# source code. It asks before deleting your settings and cached data.
# Ollama, LM Studio and their models are separate apps, so they're left alone
# (it prints how to remove them).
#
# Options:
#   --yes       Answer yes to every question (including deleting your data)
#   --dry-run   Show what would happen; change nothing

set -euo pipefail

APP_NAME="OSRS Local Helper"
APP_ID="io.github.silverboi78.osrslocalhelper"
HELPER_HOME="${OSRS_HELPER_HOME:-$HOME/.osrs-local-helper}"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
YES=0
DRY=0

if [ -t 1 ]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; GOLD=$'\033[38;5;179m'; RED=$'\033[31m'; GREEN=$'\033[32m'; RESET=$'\033[0m'
else
  BOLD=""; DIM=""; GOLD=""; RED=""; GREEN=""; RESET=""
fi
step() { printf '\n%s==>%s %s%s%s\n' "$GOLD" "$RESET" "$BOLD" "$*" "$RESET"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    %s✓%s %s\n' "$GREEN" "$RESET" "$*"; }
die()  { printf '\n%sError:%s %s\n' "$RED" "$RESET" "$*" >&2; exit 1; }
ask() {
  local question="$1" default="${2:-y}" hint answer
  if [ "$YES" -eq 1 ]; then return 0; fi
  if [ "$default" = "y" ]; then hint="[Y/n]"; else hint="[y/N]"; fi
  if ! { : </dev/tty; } 2>/dev/null; then
    die "can't ask \"$question\" without a terminal. Re-run with --yes."
  fi
  printf '    %s %s ' "$question" "$hint" >/dev/tty
  read -r answer </dev/tty || answer=""
  answer="$(printf '%s' "$answer" | tr '[:upper:]' '[:lower:]')"
  [ -z "$answer" ] && answer="$default"
  [ "$answer" = "y" ] || [ "$answer" = "yes" ]
}

# Delete a path if it exists, saying what was removed.
remove() {
  local path="$1"
  [ -e "$path" ] || [ -L "$path" ] || return 0
  printf '    %s$ rm -rf %s%s\n' "$DIM" "$path" "$RESET"
  [ "$DRY" -eq 1 ] || rm -rf -- "$path"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --yes|-y) YES=1 ;;
    --dry-run) DRY=1 ;;
    --help|-h) sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done

if [ "$(uname -s)" = "Darwin" ]; then
  APP_PATHS=(
    "$HOME/Applications/$APP_NAME.app"
    # The app's web view keeps its own storage under the app id.
    "$HOME/Library/WebKit/$APP_ID"
    "$HOME/Library/Caches/$APP_ID"
  )
  SETTINGS="$HOME/Library/Application Support/osrs-local-helper"
  DATA="$SETTINGS"
else
  APP_PATHS=(
    "$BIN_DIR/osrs-local-helper"
    "$DATA_HOME/applications/$APP_ID.desktop"
    "$DATA_HOME/icons/hicolor/128x128/apps/$APP_ID.png"
    "$DATA_HOME/icons/hicolor/512x512/apps/$APP_ID.png"
    # The app's web view keeps its own storage under the app id.
    "$DATA_HOME/$APP_ID"
    "${XDG_CACHE_HOME:-$HOME/.cache}/$APP_ID"
  )
  SETTINGS="$CONFIG_HOME/osrs-local-helper"
  DATA="$DATA_HOME/osrs-local-helper"
fi

printf '%sUninstall %s%s\n' "$BOLD" "$APP_NAME" "$RESET"
[ "$DRY" -eq 1 ] && info "${GOLD}Dry run: nothing will be changed.${RESET}"

step "Removing the app"
for path in "${APP_PATHS[@]}" "$BIN_DIR/osrs"; do remove "$path"; done
command -v update-desktop-database >/dev/null 2>&1 && [ "$DRY" -eq 0 ] \
  && update-desktop-database -q "$DATA_HOME/applications" 2>/dev/null || true
ok "App removed"

step "Removing the downloaded source code and build files"
remove "$HELPER_HOME"
ok "Removed $HELPER_HOME"

step "Your settings and cached data"
info "Settings: $SETTINGS"
info "Data:     $DATA (cached prices, stat history)"
if ask "Delete these too?" n; then
  remove "$SETTINGS"
  remove "$DATA"
  ok "Deleted"
else
  info "Kept. Reinstalling later will pick them up again."
fi

step "Done"
info "Ollama and LM Studio weren't touched. To remove them as well:"
info "  Ollama:    https://docs.ollama.com/linux#uninstall (models are in ~/.ollama)"
info "  LM Studio: delete the app and ~/.lmstudio"
