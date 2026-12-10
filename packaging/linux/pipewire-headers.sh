#!/bin/sh
# Ubuntu 22.04 (and Mint 21, Pop!_OS 22.04) ship PipeWire 0.3.48, whose headers are too old to
# compile the Rust `libspa` crate. Only the headers are the problem: the program still links to,
# and runs with, the system's own PipeWire library. This downloads newer headers into <dir> and
# prints the PKG_CONFIG_PATH to build with. Prints nothing when the system's headers are fine.
#
#   PKG_CONFIG_PATH="$(sh packaging/linux/pipewire-headers.sh target/pipewire-headers)" cargo build --release
set -eu

VER=0.3.65   # what Debian 12 ships
SHA=bb76f938136d0ce8c35bffa99e002dc2dbaeab5e14c6c34154e7f750013d1d6b
URL="https://github.com/PipeWire/pipewire/archive/refs/tags/$VER.tar.gz"

if pkg-config --atleast-version="$VER" libpipewire-0.3; then
  printf '%s\n' "${PKG_CONFIG_PATH:-}"
  exit 0
fi
LIBDIR=$(pkg-config --variable=libdir libpipewire-0.3)   # fails here if the -dev package is missing

mkdir -p "${1:?usage: pipewire-headers.sh <dir>}"
DIR=$(cd "$1" && pwd)
if [ ! -f "$DIR/pkgconfig/libpipewire-0.3.pc" ]; then
  echo "PipeWire headers are older than $VER: downloading newer ones for the build" >&2
  TGZ="$DIR/pipewire.tar.gz"
  if command -v curl >/dev/null 2>&1; then curl -fsSL -o "$TGZ" "$URL"; else wget -qO "$TGZ" "$URL"; fi
  echo "$SHA  $TGZ" | sha256sum -c - >&2
  rm -rf "$DIR/src" && mkdir -p "$DIR/src" "$DIR/pkgconfig"
  tar -xzf "$TGZ" -C "$DIR/src" --strip-components=1
  rm -f "$TGZ"
  # normally filled in by PipeWire's own build
  sed -e 's/@PIPEWIRE_API_VERSION@/"0.3"/' -e 's/@PIPEWIRE_VERSION_MAJOR@/0/g' \
      -e 's/@PIPEWIRE_VERSION_MINOR@/3/g' -e 's/@PIPEWIRE_VERSION_MICRO@/65/g' \
      "$DIR/src/src/pipewire/version.h.in" > "$DIR/src/src/pipewire/version.h"
  cat > "$DIR/pkgconfig/libspa-0.2.pc" <<PC
Name: libspa
Description: Simple Plugin API (headers $VER)
Version: 0.2
Cflags: -I"$DIR/src/spa/include" -D_REENTRANT
PC
  # written last: its presence means the folder is complete
  cat > "$DIR/pkgconfig/libpipewire-0.3.pc" <<PC
Name: libpipewire
Description: PipeWire Interface (headers $VER, system library)
Version: $VER
Requires: libspa-0.2
Libs: -L$LIBDIR -lpipewire-0.3
Cflags: -I"$DIR/src/src" -D_REENTRANT
PC
fi
printf '%s\n' "$DIR/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
