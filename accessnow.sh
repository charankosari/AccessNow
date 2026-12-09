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
#   --source   build from this cloned repository (needs Rust) instead of downloading.
#              Also used automatically when run from a clone and no release can be downloaded.
#
# Asking for a system other than this one only downloads its installer into the current folder,
# so you can copy it to that computer.
# Windows PowerShell:  irm https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.ps1 | iex
set -eu

REPO="${ACCESSNOW_REPO:-charankosari/AccessNow}"
TARGET=auto
VERSION=latest
OPEN=1
SOURCE=0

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
  --source   build from this cloned repository (needs Rust) instead of downloading;
             also used automatically from a clone when no release can be downloaded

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
    --source|--from-source) SOURCE=1 ;;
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

no_release() {
  die "Could not download $1 ($VERSION release of $REPO).
   Check your internet connection, or see https://github.com/$REPO/releases
   To build it yourself instead:  git clone https://github.com/$REPO && sh AccessNow/accessnow.sh --source"
}

fetch_or_die() { fetch "$1" "$2" || no_release "$1"; }

# The cloned repository this script is in, if any (also the current folder when piped from curl)
SRC=""
case "$0" in
  */*) d=$(cd "$(dirname "$0")" 2>/dev/null && pwd) || d="" ;;
  *) d=$(pwd) ;;
esac
if [ -n "$d" ] && [ -f "$d/Cargo.toml" ] && grep -q '^name = "accessnow"' "$d/Cargo.toml" 2>/dev/null; then SRC=$d; fi
[ "$SOURCE" = 1 ] && [ -z "$SRC" ] && die "--source builds from the cloned repository. Run it from there:
   git clone https://github.com/$REPO && sh AccessNow/accessnow.sh --source"

# get <asset> <file>: download a release file. Fails (returns 1) when it should be built from
# this clone instead: with --source, or when run from a clone and there is no release to download.
get() {
  [ "$SOURCE" = 1 ] && return 1
  fetch "$1" "$2" && return 0
  [ -n "$SRC" ] || no_release "$1"
  warn "No $VERSION release with $1 to download: building AccessNow from this clone instead"
  SOURCE=1
  return 1
}

need_rust() {
  [ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
  command -v cargo >/dev/null 2>&1 && return 0
  die "Building AccessNow needs Rust. Install it with:
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   then open a new terminal and run this script again"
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
  [ "$SOURCE" = 1 ] && die "--source builds for this computer ($HERE) only, not for $TARGET"
  fetch_or_die "$1" "./$1"
  [ "${1##*.}" = "$1" ] && chmod +x "./$1" 2>/dev/null || true
  say "Saved ./$1 (this computer is $HERE, not $TARGET)."
  say "Copy it to the $TARGET computer, then: $2"
  exit 0
}

# Per-user install of a plain binary (Linux, or Windows from source): `--install` copies it to
# its per-user place, adds the menu entry and start at login, then opens the app.
user_install() { # user_install <binary>
  if [ "$OPEN" = 1 ] && { [ "$HERE" = windows ] || has_display; }; then
    (nohup "$1" --install >/dev/null 2>&1 &)
    OPEN=0
    say "AccessNow is opening."
  else
    "$1" --install --configure-only >/dev/null 2>&1 || die "Could not install AccessNow for this user"
  fi
}

# --------------------------------------------------------------------- Linux ---
build_linux() {
  need_rust
  say "Building AccessNow (the first build takes a few minutes)"
  ( cd "$SRC" && cargo build --release ) || die "The build failed. On Ubuntu/Debian it needs:
   sudo apt install build-essential pkg-config libclang-dev libpipewire-0.3-dev libspa-0.2-dev libxcb1-dev libxcb-randr0-dev libxcb-shm0-dev libdbus-1-dev libgbm-dev libegl-dev libgl-dev libwayland-dev libxkbcommon-dev"
}

install_linux() {
  if [ "$SOURCE" = 0 ]; then
    case "$(uname -m)" in
      x86_64|amd64) ;;
      *) [ -n "$SRC" ] || die "AccessNow downloads exist for 64-bit Intel/AMD Linux only (this is $(uname -m)).
   Build it yourself:  git clone https://github.com/$REPO && sh AccessNow/accessnow.sh --source"
         SOURCE=1 ;;
    esac
  fi

  BIN=""
  if [ "$SOURCE" = 0 ] && command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1; then
    if get accessnow-linux-x64.deb "$TMP/accessnow-linux-x64.deb"; then
      chmod 644 "$TMP/accessnow-linux-x64.deb"
      # apt needs to read the file as its own sandbox user
      chmod 755 "$TMP"
      say "Installing the package (your password may be asked for)"
      if as_root apt-get install -y "$TMP/accessnow-linux-x64.deb"; then
        BIN=/usr/bin/accessnow
      else
        warn "Package install not possible here; installing for this user only instead"
      fi
    fi
  fi

  if [ -z "$BIN" ]; then
    if get accessnow-linux-x64 "$TMP/accessnow"; then
      NEW="$TMP/accessnow"
      chmod +x "$NEW"
    else
      build_linux
      NEW="$SRC/target/release/accessnow"
    fi
    pkill -x accessnow 2>/dev/null || true
    BIN="$HOME/.local/bin/accessnow"
    user_install "$NEW"
    case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) warn "Add ~/.local/bin to your PATH to run 'accessnow' from a terminal" ;; esac
  fi

  say "AccessNow is installed: open it from the app menu (or run: accessnow)"
  if [ "$OPEN" = 1 ]; then
    if has_display; then
      pkill -x accessnow 2>/dev/null && sleep 1 || true
      (nohup "$BIN" >/dev/null 2>&1 &)
      say "AccessNow is opening."
    else
      say "No desktop session here (e.g. SSH): open AccessNow on the computer's screen,"
      say "or run it without a window: accessnow --headless --tunnel"
    fi
  fi
  if [ -n "${WAYLAND_DISPLAY:-}" ]; then say "On Wayland, allow screen sharing when your desktop asks."; fi
}

# --------------------------------------------------------------------- macOS ---
build_mac() {
  need_rust
  xcode-select -p >/dev/null 2>&1 || die "Building needs Apple's command line tools. Install them with:
   xcode-select --install
   then run this script again"
  # this Mac's processor only (a universal build would take twice as long)
  case "$(uname -m)" in arm64|aarch64) ARCH=aarch64 ;; *) ARCH=x86_64 ;; esac
  say "Building AccessNow.app (the first build takes a few minutes)"
  ( cd "$SRC" && ARCHS=$ARCH bash packaging/macos/build-app.sh ) || die "The build failed (see the messages above)"
}

install_mac() {
  MNT=""
  if get AccessNow.dmg "$TMP/AccessNow.dmg"; then
    MNT="$TMP/mnt"
    mkdir -p "$MNT"
    hdiutil attach -nobrowse -readonly -quiet -mountpoint "$MNT" "$TMP/AccessNow.dmg" || die "Could not open AccessNow.dmg"
    APP="$MNT/AccessNow.app"
  else
    build_mac
    APP="$SRC/dist/AccessNow.app"
  fi
  if [ -w /Applications ]; then DEST=/Applications; else DEST="$HOME/Applications"; mkdir -p "$DEST"; fi
  # quit a running copy so it can be replaced
  osascript -e 'quit app "AccessNow"' >/dev/null 2>&1 || true
  pkill -x accessnow 2>/dev/null || true
  sleep 1
  rm -rf "$DEST/AccessNow.app"
  if ! ditto "$APP" "$DEST/AccessNow.app"; then
    [ -n "$MNT" ] && hdiutil detach -quiet "$MNT" || true
    die "Could not copy AccessNow.app to $DEST"
  fi
  [ -n "$MNT" ] && { hdiutil detach -quiet "$MNT" || true; }
  # downloaded or not, don't let Gatekeeper treat the copy as quarantined
  xattr -dr com.apple.quarantine "$DEST/AccessNow.app" 2>/dev/null || true
  say "Installed $DEST/AccessNow.app"
  if [ "$OPEN" = 1 ]; then
    open "$DEST/AccessNow.app"
    say "AccessNow is opening. Allow Screen Recording and Accessibility when macOS asks."
  fi
}

# ------------------------------------------------------------------- Windows ---
install_windows_source() {
  [ "$HERE" = windows ] || die "Building the Windows version works from Git Bash on Windows, not from WSL.
   In PowerShell, in the cloned folder:  cargo build --release; .\\target\\release\\accessnow.exe --install"
  need_rust
  say "Building AccessNow (the first build takes a few minutes)"
  ( cd "$SRC" && cargo build --release ) || die "The build failed (see the messages above)"
  powershell.exe -NoProfile -Command "Stop-Process -Name accessnow -ErrorAction SilentlyContinue" >/dev/null 2>&1 || true
  user_install "$SRC/target/release/accessnow.exe"
  say "AccessNow is installed (Start menu: AccessNow)"
}

install_windows() {
  if [ "$HERE" = wsl ]; then
    [ "$SOURCE" = 1 ] && install_windows_source
    command -v powershell.exe >/dev/null 2>&1 || die "powershell.exe is not reachable from WSL"
    WIN_TMP=$(powershell.exe -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')
    SETUP_LINUX="$(wslpath -u "$WIN_TMP")"
    SETUP_LINUX="${SETUP_LINUX%/}/AccessNow-Setup.exe"
    fetch_or_die AccessNow-Setup.exe "$SETUP_LINUX"
    SETUP_WIN="${WIN_TMP}AccessNow-Setup.exe"
  else
    SETUP_LINUX="$TMP/AccessNow-Setup.exe"
    if ! get AccessNow-Setup.exe "$SETUP_LINUX"; then install_windows_source; return; fi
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
