#!/usr/bin/env bash
# Package target/release/accessnow as dist/accessnow-linux-<arch>.deb (Ubuntu, Debian, Mint, Pop!_OS…).
# Run after `cargo build --release` on the oldest system you want to support (CI: Ubuntu 22.04).
# Installs /usr/bin/accessnow, the app-menu entry and the icon; the runtime libraries are
# worked out from the binary itself with dpkg-shlibdeps, plus the keyboard libraries the
# window loads when it opens (without libxkbcommon-x11 it cannot open on X11).
set -euo pipefail
cd "$(dirname "$0")/../.."

BIN="$PWD/target/release/accessnow"
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(dpkg --print-architecture)
case "$ARCH" in amd64) NICE=x64 ;; arm64) NICE=arm64 ;; *) NICE=$ARCH ;; esac

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
ROOT="$WORK/root"

install -Dm755 "$BIN" "$ROOT/usr/bin/accessnow"
install -Dm644 packaging/linux/accessnow.desktop "$ROOT/usr/share/applications/accessnow.desktop"
install -Dm644 web/icon-512.png "$ROOT/usr/share/icons/hicolor/512x512/apps/accessnow.png"
install -Dm644 web/icon-192.png "$ROOT/usr/share/icons/hicolor/192x192/apps/accessnow.png"
install -Dm644 LICENSE "$ROOT/usr/share/doc/accessnow/copyright"

# shared libraries the binary links to -> package dependencies
mkdir -p "$WORK/src/debian"
printf 'Source: accessnow\n\nPackage: accessnow\nArchitecture: any\n' > "$WORK/src/debian/control"
DEPS=$(cd "$WORK/src" && dpkg-shlibdeps -O "$BIN" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')

mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<EOF
Package: accessnow
Version: $VER
Architecture: $ARCH
Maintainer: AccessNow <https://github.com/charankosari/AccessNow>
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Depends: ${DEPS:-libc6}, libxkbcommon0, libxkbcommon-x11-0
Recommends: pulseaudio-utils, xdg-desktop-portal, pipewire, libwayland-client0, libegl1, libgl1
Section: net
Priority: optional
Homepage: https://github.com/charankosari/AccessNow
Description: Self-hosted remote desktop: see and control this computer from any browser
 Install AccessNow on the computer you want to reach, then open the address it
 shows on a phone, tablet or another laptop and enter the ID and password.
 Works on X11 and on Wayland (GNOME, KDE Plasma) through the desktop's own
 screen sharing portal.
EOF

# refresh the icon cache / menu after install and removal (both tools are optional)
for s in postinst postrm; do
  cat > "$ROOT/DEBIAN/$s" <<'EOF'
#!/bin/sh
set -e
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
exit 0
EOF
  chmod 755 "$ROOT/DEBIAN/$s"
done

mkdir -p dist
OUT="dist/accessnow-linux-$NICE.deb"
dpkg-deb --root-owner-group --build "$ROOT" "$OUT"
echo "Built $OUT (version $VER, depends: ${DEPS:-libc6})"
