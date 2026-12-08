#!/bin/bash
# Build AccessNow.app and AccessNow.dmg for macOS (Apple Silicon + Intel in one file).
# Run on a Mac from the repository root:   ./packaging/macos/build-app.sh
#
# Options (environment variables):
#   ARCHS="aarch64 x86_64"   which CPUs to build for (default both = universal)
#   MACOS_SIGN_IDENTITY="Developer ID Application: …"   sign with a real certificate
#                            (default "-" = ad-hoc, fine for your own Macs)
set -euo pipefail
cd "$(dirname "$0")/../.."

ARCHS="${ARCHS:-aarch64 x86_64}"
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
OUT=dist
APP="$OUT/AccessNow.app"
export MACOSX_DEPLOYMENT_TARGET=11.0

echo "==> AccessNow $VERSION for: $ARCHS"
bins=()
for a in $ARCHS; do
  t="$a-apple-darwin"
  rustup target add "$t" >/dev/null 2>&1 || true
  cargo build --release --target "$t"
  bins+=("target/$t/release/accessnow")
done

rm -rf "$APP" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [ "${#bins[@]}" -gt 1 ]; then
  lipo -create -output "$APP/Contents/MacOS/accessnow" "${bins[@]}"
else
  cp "${bins[0]}" "$APP/Contents/MacOS/accessnow"
fi
sed "s/0\.0\.0/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

# App icon (.icns) from the 1024 px logo
ICONSET="$(mktemp -d)/AccessNow.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/icon-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AccessNow.icns"

# Sign. Ad-hoc ("-") works on your own Macs. A Developer ID (+ notarization) removes the
# "unidentified developer" warning for everyone else.
if [ "$IDENTITY" = "-" ]; then
  codesign --force --deep --sign - "$APP"
else
  codesign --force --deep --options runtime --timestamp --sign "$IDENTITY" "$APP"
fi
codesign --verify --deep --strict "$APP"

# Plain binary too (for the terminal / --headless use)
cp "$APP/Contents/MacOS/accessnow" "$OUT/accessnow-macos-universal"

# Drag-to-Applications disk image
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$OUT/AccessNow.dmg"
hdiutil create -volname AccessNow -srcfolder "$STAGE" -ov -format UDZO "$OUT/AccessNow.dmg" >/dev/null
rm -rf "$STAGE"

echo "==> done:"
echo "    $APP"
echo "    $OUT/AccessNow.dmg"
echo "    $OUT/accessnow-macos-universal"
