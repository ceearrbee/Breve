# SPDX-FileCopyrightText: 2026 ceearrbee <hello@breve.im>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The parts of a Breve.app that do not depend on its libraries: the icon and the Info.plist.
# bundle.sh (the testing .dmg) and dev-app.sh (the development wrapper) source this file.
# Written for macOS's bash 3.2.
# shellcheck shell=bash

# make_icns SVG OUT: an .icns file of all the sizes macOS asks for, from the app's SVG.
make_icns() {
    local svg="$1" out="$2" iconset size
    iconset="$(mktemp -d "${TMPDIR:-/tmp}/breve-icon.XXXXXX")/Breve.iconset"
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
        rsvg-convert -w "$size" -h "$size" "$svg" -o "$iconset/icon_${size}x${size}.png"
        rsvg-convert -w $((size * 2)) -h $((size * 2)) "$svg" -o "$iconset/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns "$iconset" -o "$out"
    rm -rf "$(dirname "$iconset")"
}

# write_info_plist FILE BUNDLE_ID NAME VERSION MIN_OS: the Info.plist of a bundle whose
# executable is Contents/MacOS/Breve and whose icon is Contents/Resources/Breve.icns.
write_info_plist() {
    cat >"$1" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$2</string>
  <key>CFBundleName</key><string>$3</string>
  <key>CFBundleDisplayName</key><string>$3</string>
  <key>CFBundleExecutable</key><string>Breve</string>
  <key>CFBundleIconFile</key><string>Breve</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$4</string>
  <key>CFBundleVersion</key><string>$4</string>
  <key>LSMinimumSystemVersion</key><string>$5</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Breve records voice messages with the microphone.</string>
</dict>
</plist>
EOF
}
