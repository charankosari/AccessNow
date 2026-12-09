#!/bin/sh
# AccessNow installer: downloads the right build from GitHub Releases and installs it.
#
#   curl -fsSL https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.sh | sh
#   sh accessnow.sh [--auto | --linux | --mac | --windows] [--version v1.2.3] [--no-open]
#
#   --auto     (default) detect this computer's system
#   --linux    Ubuntu/Debian/Mint…: the .deb package (needs sudo); other distributions: per-user install
#   --mac      AccessNow.app into /Applications (or ~/Applications)
#   --windows  the Windows setup, silently (from Git Bash, MSYS2, Cygwin or WSL)
#   --version  a specific release tag instead of the latest one
#   --no-open  install only, don't open AccessNow afterwards
#
# Asking for a system other than this one only downloads its installer into the current folder,
# so you can copy it to that computer.
# Windows PowerShell:  irm https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.ps1 | iex
set -eu

REPO="${ACCESSNOW_REPO:-charankosari/AccessNow}"
TARGET=auto
VERSION=latest
OPEN=1

if [ -t 2 ]; then B='\033[1;34m' Y='\033[1;33m' R='\033[1;31m' N='\033[0m'; else B='' Y='' R='' N=''; fi
say()  { printf "${B}==>${N} %s\n" "$*"; }
warn() { printf "${Y}!!${N} %s\n" "$*" >&2; }
die()  { printf "${R}xx${N} %s\n" "$*" >&2; exit 1; }

usage() {
  cat <<'USAGE'
AccessNow installer: downloads the right build from GitHub Releases and installs it.

  sh accessnow.sh [--auto | --linux | --mac | --windows] [--version v1.2.3] [--no-open]

  --auto     (default) detect this computer's system
  --linux    Ubuntu/Debian/Mint...: the .deb package (needs sudo); other distributions: per-user install
  --mac      AccessNow.app into /Applications (or ~/Applications)
  --windows  the Windows setup, silently (from Git Bash, MSYS2, Cygwin or WSL)
  --version  a specific release tag instead of the latest one
  --no-open  install only, don't open AccessNow afterwards

Asking for another system than this one only downloads its installer into the current folder.
With curl:  curl -fsSL https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.sh | sh -s -- --linux
USAGE
  exit 0
}

while [ $# -gt 0 ]; do
  case "$1" in
    --auto) TARGET=auto ;;
    --linux) TARGET=linux ;;
    --mac|--macos|--osx) TARGET=mac ;;
    --windows|--win) TARGET=windows ;;
    --version) [ $# -ge 2 ] || die "--version needs a tag, e.g. --version v0.2.0"; VERSION="$2"; shift ;;
    --version=*) VERSION="${1#--version=}" ;;
    --no-open) OPEN=0 ;;
    -h|--help) usage ;;
    *) die "unknown option: $1 (try --help)" ;;
  esac
  shift
done

# ------------------------------------------------------------------ helpers ---
if [ "$VERSION" = latest ]; then
  BASE="https://github.com/$REPO/releases/latest/download"
else
  BASE="https://github.com/$REPO/releases/download/$VERSION"
fi

fetch() { # fetch <asset> <file>
  say "Downloading $1"
  if command -v curl >/dev/null 2>&1; then
    curl -fL --progress-bar -o "$2" "$BASE/$1" || return 1
  elif command -v wget >/dev/null 2>&1; then
    wget -q --show-progress -O "$2" "$BASE/$1" || return 1
  else
    die "curl or wget is needed to download AccessNow"
  fi
}

fetch_or_die() {
  fetch "$1" "$2" || die "Could not download $1 ($VERSION release of $REPO).
   Check your internet connection, or see https://github.com/$REPO/releases"
}

as_root() {
  if [ "$(id -u)" = 0 ]; then "$@"
  elif command -v sudo >/dev/null 2>&1; then sudo "$@"
  else return 1
  fi
}

has_display() { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }

TMP=$(mktemp -d 2>/dev/null || mktemp -d -t accessnow)
trap 'rm -rf "$TMP"' EXIT INT TERM

# -------------------------------------------------------------- this system ---
uname_s=$(uname -s 2>/dev/null || echo unknown)
case "$uname_s" in
  Linux)
    if grep -qi microsoft /proc/version 2>/dev/null; then HERE=wsl; else HERE=linux; fi ;;
  Darwin) HERE=mac ;;
  MINGW*|MSYS*|CYGWIN*) HERE=windows ;;
  *) HERE=unknown ;;
esac

if [ "$TARGET" = auto ]; then
  case "$HERE" in
    linux|mac|windows) TARGET=$HERE ;;
    # inside WSL you almost always want to reach the Windows desktop itself
    wsl) say "WSL detected: installing the Windows version (use --linux for the Linux one)"; TARGET=windows ;;
    *) die "Unknown system '$uname_s'. Choose one: --linux, --mac or --windows" ;;
  esac
fi

# --------------------------------------------------- another system: download ---
download_only() { # download_only <asset> <how to install it there>
  fetch_or_die "$1" "./$1"
  [ "${1##*.}" = "$1" ] && chmod +x "./$1" 2>/dev/null || true
  say "Saved ./$1 (this computer is $HERE, not $TARGET)."
  say "Copy it to the $TARGET computer, then: $2"
  exit 0
}

# --------------------------------------------------------------------- Linux ---
install_linux() {
  case "$(uname -m)" in
    x86_64|amd64) ;;
    *) die "AccessNow downloads exist for 64-bit Intel/AMD Linux only (this is $(uname -m)).
   Build it yourself: https://github.com/$REPO#linux" ;;
  esac

  if command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1; then
    fetch_or_die accessnow-linux-x64.deb "$TMP/accessnow-linux-x64.deb"
    chmod 644 "$TMP/accessnow-linux-x64.deb"
    # apt needs to read the file as its own sandbox user
    chmod 755 "$TMP"
    say "Installing the package (your password may be asked for)"
    if as_root apt-get install -y "$TMP/accessnow-linux-x64.deb"; then
      BIN=/usr/bin/accessnow
    else
      warn "Package install not possible here; installing for this user only instead"
      BIN=""
    fi
  else
    BIN=""
  fi

  if [ -z "$BIN" ]; then
    fetch_or_die accessnow-linux-x64 "$TMP/accessnow"
    chmod +x "$TMP/accessnow"
    # copies itself to ~/.local/bin, adds the app-menu entry and icon, starts at login
    pkill -x accessnow 2>/dev/null || true
    mkdir -p "$HOME/.local/bin"
    cp "$TMP/accessnow" "$HOME/.local/bin/accessnow"
    BIN="$HOME/.local/bin/accessnow"
    if [ "$OPEN" = 1 ] && has_display; then
      # menu entry + icon + start at login, then keeps running as the app itself
      (nohup "$BIN" --install >/dev/null 2>&1 &)
      OPEN=0
      say "AccessNow is opening. On Wayland, allow screen sharing when your desktop asks."
    else
      # menu entry + icon + start at login, without opening the window
      "$BIN" --install --configure-only >/dev/null 2>&1 || true
    fi
    case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) warn "Add ~/.local/bin to your PATH to run 'accessnow' from a terminal" ;; esac
  fi

  say "AccessNow is installed: open it from the app menu (or run: accessnow)"
  if [ "$OPEN" = 1 ]; then
    if has_display; then
      pkill -x accessnow 2>/dev/null && sleep 1 || true
      (nohup "$BIN" >/dev/null 2>&1 &)
      say "AccessNow is opening. On Wayland, allow screen sharing when your desktop asks."
    else
      say "No desktop session here (e.g. SSH): open AccessNow on the computer's screen,"
      say "or run it without a window: accessnow --headless --tunnel"
    fi
  fi
}

# --------------------------------------------------------------------- macOS ---
install_mac() {
  fetch_or_die AccessNow.dmg "$TMP/AccessNow.dmg"
  MNT="$TMP/mnt"
  mkdir -p "$MNT"
  hdiutil attach -nobrowse -readonly -quiet -mountpoint "$MNT" "$TMP/AccessNow.dmg" || die "Could not open AccessNow.dmg"
  if [ -w /Applications ]; then DEST=/Applications; else DEST="$HOME/Applications"; mkdir -p "$DEST"; fi
  # quit a running copy so it can be replaced
  osascript -e 'quit app "AccessNow"' >/dev/null 2>&1 || true
  pkill -x accessnow 2>/dev/null || true
  sleep 1
  rm -rf "$DEST/AccessNow.app"
  ditto "$MNT/AccessNow.app" "$DEST/AccessNow.app" || { hdiutil detach -quiet "$MNT" || true; die "Could not copy AccessNow.app to $DEST"; }
  hdiutil detach -quiet "$MNT" || true
  say "Installed $DEST/AccessNow.app"
  if [ "$OPEN" = 1 ]; then
    open "$DEST/AccessNow.app"
    say "AccessNow is opening. Allow Screen Recording and Accessibility when macOS asks."
  fi
}

# ------------------------------------------------------------------- Windows ---
install_windows() {
  if [ "$HERE" = wsl ]; then
    command -v powershell.exe >/dev/null 2>&1 || die "powershell.exe is not reachable from WSL"
    WIN_TMP=$(powershell.exe -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')
    SETUP_LINUX="$(wslpath -u "$WIN_TMP")"
    SETUP_LINUX="${SETUP_LINUX%/}/AccessNow-Setup.exe"
    fetch_or_die AccessNow-Setup.exe "$SETUP_LINUX"
    SETUP_WIN="${WIN_TMP}AccessNow-Setup.exe"
  else
    SETUP_LINUX="$TMP/AccessNow-Setup.exe"
    fetch_or_die AccessNow-Setup.exe "$SETUP_LINUX"
    SETUP_WIN=$(cygpath -w "$SETUP_LINUX" 2>/dev/null || echo "$SETUP_LINUX")
  fi
  say "Installing (no admin rights needed)"
  # Git Bash / MSYS2: don't turn the setup's /SWITCHES into file paths
  export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'
  # the setup's default choices: share on the internet, start at login, keep awake
  powershell.exe -NoProfile -Command "\$p = Start-Process -FilePath '$SETUP_WIN' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -Wait -PassThru; exit \$p.ExitCode" \
    || die "The Windows setup failed"
  [ "$HERE" = wsl ] && rm -f "$SETUP_LINUX"
  say "AccessNow is installed (Start menu: AccessNow)"
  if [ "$OPEN" = 1 ]; then
    powershell.exe -NoProfile -Command "Start-Process (Join-Path \$env:LOCALAPPDATA 'AccessNow\\accessnow.exe')" >/dev/null 2>&1 || true
    say "AccessNow is opening. If Windows Firewall asks, click Allow."
  fi
}

# ---------------------------------------------------------------------- go ---
case "$TARGET" in
  linux)
    if [ "$HERE" = linux ]; then install_linux
    else download_only accessnow-linux-x64.deb "sudo apt install ./accessnow-linux-x64.deb  (or: sh accessnow.sh --linux)"; fi ;;
  mac)
    if [ "$HERE" = mac ]; then install_mac
    else download_only AccessNow.dmg "open it and drag AccessNow to Applications  (or: sh accessnow.sh --mac)"; fi ;;
  windows)
    if [ "$HERE" = windows ] || [ "$HERE" = wsl ]; then install_windows
    else download_only AccessNow-Setup.exe "double-click it  (or in PowerShell: irm https://raw.githubusercontent.com/$REPO/main/accessnow.ps1 | iex)"; fi ;;
esac
