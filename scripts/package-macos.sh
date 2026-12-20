#!/usr/bin/env bash
# SPDX-License-Identifier: CPAL-1.0
# Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
set -euo pipefail

# Run on macOS after `cargo build --release`. A signing identity is required
# for real distribution; this script intentionally does not sign or notarize.
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/dist/BoothSoft.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS/themes" "$APP/Contents/Resources"
cp "$ROOT/target/release/boothsoft" "$APP/Contents/MacOS/boothsoft"
cp -R "$ROOT/themes/." "$APP/Contents/MacOS/themes/"
# Application icon (assets/icon/boothsoft.png, 1024 px) → BoothSoft.icns.
if command -v iconutil >/dev/null && command -v sips >/dev/null; then
  ICONSET="$(mktemp -d)/BoothSoft.iconset"; mkdir -p "$ICONSET"
  for size in 16 32 128 256 512; do
    sips -z $size $size "$ROOT/assets/icon/boothsoft.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$ROOT/assets/icon/boothsoft.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/BoothSoft.icns"
fi
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>BoothSoft</string>
  <key>CFBundleDisplayName</key><string>BoothSoft</string>
  <key>CFBundleIdentifier</key><string>org.boothsoft.app</string>
  <key>CFBundleExecutable</key><string>boothsoft</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleIconFile</key><string>BoothSoft</string>
  <key>NSCameraUsageDescription</key><string>BoothSoft needs camera access to take photobooth pictures during events.</string>
</dict>
</plist>
PLIST
printf 'Unsigned application bundle: %s\n' "$APP"
