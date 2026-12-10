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
#   --source   build AccessNow on this computer instead of downloading it. Also used automatically
#              when there is no release to download. Rust, the compiler and the libraries it needs
#              are installed automatically.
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
  --source   build AccessNow on this computer instead of downloading it (also used
             automatically when there is no release). Rust and the build tools are installed
             automatically.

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

fetch_url() { # fetch_url <url> <file>
  if command -v curl >/dev/null 2>&1; then
    curl -fL --progress-bar -o "$2" "$1" || return 1
  elif command -v wget >/dev/null 2>&1; then
    wget -q --show-progress -O "$2" "$1" || return 1
  else
    die "curl or wget is needed to download AccessNow"
  fi
}

fetch() { # fetch <asset> <file>
  say "Downloading $1"
  fetch_url "$BASE/$1" "$2"
}

no_release() {
  die "Could not download $1 ($VERSION release of $REPO).
   Check your internet connection, or see https://github.com/$REPO/releases"
}

fetch_or_die() { fetch "$1" "$2" || no_release "$1"; }

# The cloned repository this script is in, if any (also the current folder when piped from curl)
SRC=""
case "$0" in
  */*) d=$(cd "$(dirname "$0")" 2>/dev/null && pwd) || d="" ;;
  *) d=$(pwd) ;;
esac
if [ -n "$d" ] && [ -f "$d/Cargo.toml" ] && grep -q '^name = "accessnow"' "$d/Cargo.toml" 2>/dev/null; then SRC=$d; fi
# get <asset> <file>: download a release file. Fails (returns 1) when AccessNow should be built
# on this computer instead: with --source, or when there is no release to download.
get() {
  [ "$SOURCE" = 1 ] && return 1
  fetch "$1" "$2" && return 0
  warn "No $VERSION release with $1 to download: building AccessNow on this computer instead."
  warn "Everything the build needs is installed automatically; the first build takes a few minutes."
  SOURCE=1
  return 1
}

# The source code to build: this clone, or a copy downloaded into the cache folder
# (kept between runs, so a second build only recompiles what changed).
ensure_src() {
  [ -n "$SRC" ] && return 0
  case "$HERE" in
    mac) SRC="$HOME/Library/Caches/AccessNow/source" ;;
    *) SRC="${XDG_CACHE_HOME:-$HOME/.cache}/accessnow/source" ;;
  esac
  if [ "$VERSION" = latest ]; then REF=heads/main; else REF="tags/$VERSION"; fi
  say "Downloading the AccessNow source code"
  fetch_url "https://github.com/$REPO/archive/refs/$REF.tar.gz" "$TMP/source.tar.gz" \
    || die "Could not download the source code of $REPO ($REF)"
  mkdir -p "$SRC"
  # replace the old copy but keep its build folder
  find "$SRC" -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
  tar -xzf "$TMP/source.tar.gz" -C "$SRC" --strip-components=1 || die "Could not unpack the source code"
}

# Rust, installed for this user if it is missing (~/.cargo, no admin rights)
need_rust() {
  [ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
  command -v cargo >/dev/null 2>&1 && return 0
  say "Installing Rust (needed to build AccessNow; goes in ~/.cargo, no admin rights needed)"
  if [ "$HERE" = windows ]; then
    fetch_url https://win.rustup.rs/x86_64 "$TMP/rustup-init.exe" || die "Could not download the Rust installer"
    "$TMP/rustup-init.exe" -y --profile minimal || die "The Rust installer failed"
  else
    fetch_url https://sh.rustup.rs "$TMP/rustup-init.sh" || die "Could not download the Rust installer"
    sh "$TMP/rustup-init.sh" -y --profile minimal || die "The Rust installer failed"
  fi
  PATH="$HOME/.cargo/bin:$PATH"
  command -v cargo >/dev/null 2>&1 || die "Rust was installed, but cargo is not found: open a new terminal and run this again"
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
# C compiler and the libraries AccessNow links to (screen capture, input, Wayland portal, GUI)
linux_deps() {
  say "Installing the build tools and libraries (your password may be asked for)"
  if command -v apt-get >/dev/null 2>&1; then
    as_root apt-get update -qq && as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y \
      build-essential pkg-config libclang-dev libpipewire-0.3-dev libspa-0.2-dev libxcb1-dev \
      libxcb-randr0-dev libxcb-shm0-dev libdbus-1-dev libgbm-dev libegl-dev libgl-dev \
      libwayland-dev libxkbcommon-dev libxkbcommon-x11-0 pulseaudio-utils
  elif command -v dnf >/dev/null 2>&1; then
    as_root dnf install -y gcc gcc-c++ make pkgconf-pkg-config clang-devel pipewire-devel \
      libxcb-devel dbus-devel mesa-libgbm-devel mesa-libEGL-devel mesa-libGL-devel \
      wayland-devel libxkbcommon-devel libxkbcommon-x11 pulseaudio-utils
  elif command -v pacman >/dev/null 2>&1; then
    as_root pacman -S --needed --noconfirm base-devel clang pipewire libxcb dbus mesa libxkbcommon libxkbcommon-x11 wayland libpulse
  elif command -v zypper >/dev/null 2>&1; then
    as_root zypper --non-interactive install gcc gcc-c++ make pkg-config clang-devel pipewire-devel \
      libxcb-devel dbus-1-devel Mesa-libgbm-devel Mesa-libEGL-devel Mesa-libGL-devel \
      wayland-devel libxkbcommon-devel libxkbcommon-x11-0 pulseaudio-utils
  else
    warn "Unknown package manager: make sure a C compiler, pkg-config, clang and the development"
    warn "packages of PipeWire, xcb, dbus, gbm, EGL, Wayland and xkbcommon are installed"
    return 0
  fi || warn "Could not install every build package; trying the build anyway"
}

build_linux() {
  ensure_src
  linux_deps
  need_rust
  say "Building AccessNow (the first build takes a few minutes)"
  (
    cd "$SRC" || exit 1
    # Ubuntu 22.04 and its relatives: PipeWire's headers are too old for the build
    if [ -f packaging/linux/pipewire-headers.sh ]; then
      PKG_CONFIG_PATH=$(sh packaging/linux/pipewire-headers.sh target/pipewire-headers) || exit 1
      export PKG_CONFIG_PATH
    fi
    cargo build --release
  ) || die "The build failed (see the messages above)"
}

install_linux() {
  if [ "$SOURCE" = 0 ]; then
    case "$(uname -m)" in
      x86_64|amd64) ;;
      *) say "Downloads exist for 64-bit Intel/AMD only: building AccessNow for $(uname -m) instead"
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
# Apple's command line tools (compiler, codesign, lipo): macOS shows its own install window
need_xcode_tools() {
  xcode-select -p >/dev/null 2>&1 && return 0
  say "Installing Apple's command line tools: click Install in the window that opens, then wait"
  xcode-select --install >/dev/null 2>&1 || true
  waited=0
  until xcode-select -p >/dev/null 2>&1; do
    waited=$((waited + 5))
    [ "$waited" -gt 3600 ] && die "Apple's command line tools are still not installed. Run: xcode-select --install, then this script again"
    sleep 5
  done
  say "Command line tools installed"
}

build_mac() {
  ensure_src
  need_xcode_tools
  need_rust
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
  ensure_src
  need_rust
  say "Building AccessNow (the first build takes a few minutes)"
  ( cd "$SRC" && cargo build --release ) || die "The build failed (see the messages above).
   Building on Windows also needs Visual Studio Build Tools with C++: https://visualstudio.microsoft.com/visual-cpp-build-tools/"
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
