#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 ceearrbee <hello@breve.im>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Wrap the development build in _macos/Breve.app, so the Dock, the app switcher and the menu bar
# show Breve's name and icon in place of a bare executable's. The wrapper bundles no library: it
# runs on this Mac only, with the MacPorts or Homebrew libraries the build links. For a bundle
# that runs on another Mac, use bundle.sh.
# Works with MacPorts (/opt/local) and Homebrew (/opt/homebrew or /usr/local), on Intel and Apple
# silicon. Written for macOS's bash 3.2.
#
# Usage:  build-aux/macos/dev-app.sh [--open] [BUILD_DIR]
#         BUILD_DIR is _build by default. It must be a development-profile build.
# Output: _macos/Breve.app
#
# Each start of the wrapper links the build's latest binary into the bundle. After a rebuild,
# start the wrapper again; there is no need to run this script again.
set -euo pipefail

SOURCE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$SOURCE_ROOT/build-aux/macos"
# shellcheck source=build-aux/macos/app-shell.sh
. "$HERE/app-shell.sh"
APP_ID="io.github.ceearrbee.Breve"
APP="$SOURCE_ROOT/_macos/Breve.app"
# libspelling, when setup.sh built it.
DEPS="${BREVE_MACOS_DEPS:-$HOME/.local/breve-deps}"

die() { echo "error: $*" >&2; exit 1; }

OPEN=""
BUILD_DIR="$SOURCE_ROOT/_build"
for arg in "$@"; do
    case "$arg" in
        --open) OPEN=1 ;;
        -*) die "unknown option $arg (use --open)" ;;
        *) BUILD_DIR="$(cd "$arg" && pwd)" ;;
    esac
done
[[ "$(uname -s)" == Darwin ]] || die "this script is for macOS"
BIN="$BUILD_DIR/src/breve"
[[ -x "$BIN" ]] || die "$BIN is missing. Build first: just build (or build-aux/macos/setup.sh --build)"

# The prefix of the package manager that built the binary, from the GLib it links:
#   MacPorts           /opt/local/lib/libglib-2.0.0.dylib
#   Homebrew           /opt/homebrew/opt/glib/lib/libglib-2.0.0.dylib (/usr/local on Intel)
#   Homebrew, unlinked /opt/homebrew/Cellar/glib/2.86.0/lib/libglib-2.0.0.dylib
if [[ -n "${BREVE_MACOS_PREFIX:-}" ]]; then
    PREFIX="$BREVE_MACOS_PREFIX"
else
    GLIB="$(otool -L "$BIN" | awk '/libglib-2\.0/ { print $1; exit }')"
    [[ -n "$GLIB" ]] || die "$BIN links no GLib. Set BREVE_MACOS_PREFIX to the prefix of its libraries"
    PREFIX="${GLIB%/lib/libglib-2.0*}"
    case "$PREFIX" in
        */Cellar/*) PREFIX="${PREFIX%%/Cellar/*}" ;;
        */opt/glib) PREFIX="${PREFIX%/opt/glib}" ;;
    esac
fi
[[ -d "$PREFIX/share" ]] || die "$PREFIX/share is missing. Set BREVE_MACOS_PREFIX to the prefix of the libraries"
export PATH="$DEPS/bin:$PREFIX/bin:$PATH"
for tool in meson rsvg-convert iconutil glib-compile-schemas; do
    command -v "$tool" >/dev/null || die "$tool is missing"
done

# Only the development profile reads its gresource and wording from the build tree. A release
# build reads them from its install prefix.
PROFILE="$(meson configure "$BUILD_DIR" | awk '$1 == "profile" { print $2; exit }')"
[[ "$PROFILE" == development ]] \
    || die "$BUILD_DIR has the $PROFILE profile. Configure it with -Dprofile=development"

# Breve's schema, compiled where the development binary looks for it (as `just run` does).
glib-compile-schemas --targetdir="$BUILD_DIR/data" "$SOURCE_ROOT/data"

# An app that Finder or the Dock starts gets no shell environment. The icon themes, GTK's own
# schemas and the glycin loaders are under the prefix's share folder.
DATA_DIRS="$PREFIX/share"
[[ -d "$DEPS/share" ]] && DATA_DIRS="$DEPS/share:$DATA_DIRS"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
make_icns "$SOURCE_ROOT/data/icons/hicolor/scalable/apps/$APP_ID.svg" "$APP/Contents/Resources/Breve.icns"
VERSION="$(sed -n "s/^  version: '\(.*\)',$/\1/p" "$SOURCE_ROOT/meson.build")"
MIN_OS="$(sw_vers -productVersion | cut -d. -f1).0"
# A bundle id of its own, so that Launch Services keeps it apart from an installed Breve.app.
write_info_plist "$APP/Contents/Info.plist" "$APP_ID.Devel" Breve "$VERSION" "$MIN_OS"

# The binary must be in Contents/MacOS: macOS finds the bundle from the path of the running
# program. A launcher that started the binary in the build tree would show a bare executable
# again. A hard link costs no space; on another volume, a copy replaces it. Its name is breve-bin:
# on a case-insensitive volume, breve is the same file as the launcher Breve.
cat >"$APP/Contents/MacOS/Breve" <<EOF
#!/bin/sh
# Written by build-aux/macos/dev-app.sh. Starts the development build of $BUILD_DIR.
set -eu
HERE="\$(cd "\$(dirname "\$0")" && pwd)"
BIN='$BIN'
[ -x "\$BIN" ] || { echo "error: \$BIN is missing. Build Breve again" >&2; exit 1; }
# A rebuild writes a new file. Link the newer one in place of the old one.
if [ ! -e "\$HERE/breve-bin" ] || { [ ! "\$BIN" -ef "\$HERE/breve-bin" ] && [ "\$BIN" -nt "\$HERE/breve-bin" ]; }; then
    ln -f "\$BIN" "\$HERE/breve-bin" 2>/dev/null || cp -p "\$BIN" "\$HERE/breve-bin"
fi
export XDG_DATA_DIRS='$DATA_DIRS'
export GSETTINGS_SCHEMA_DIR='$BUILD_DIR/data'
export PATH='$DEPS/bin:$PREFIX/bin':"\$PATH"
exec "\$HERE/breve-bin" "\$@"
EOF
chmod 755 "$APP/Contents/MacOS/Breve"
ln -f "$BIN" "$APP/Contents/MacOS/breve-bin" 2>/dev/null || cp -p "$BIN" "$APP/Contents/MacOS/breve-bin"

# Make Launch Services read the new icon and name now, and not at its next scan.
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
[[ -x "$LSREGISTER" ]] && "$LSREGISTER" -f "$APP" || true
touch "$APP"

echo "$APP (libraries from $PREFIX)"
[[ -z "$OPEN" ]] || open "$APP"
