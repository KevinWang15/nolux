#!/usr/bin/env bash
# Assemble a standalone Nolux.app bundle on macOS after `cargo build --release`.
# Automatically builds Nolux.icns via `sips` + `iconutil` when run on macOS.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${1:-$ROOT/target/release/Nolux}"
APP="$ROOT/dist/Nolux.app"

if [[ ! -f "$BIN" ]]; then
  echo "Binary not found: $BIN" >&2
  echo "Build first with: cargo build --release" >&2
  exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/Nolux"
chmod +x "$APP/Contents/MacOS/Nolux"
cp "$ROOT/assets/nolux.png" "$APP/Contents/Resources/nolux.png"
cp "$ROOT/assets/nolux-menubar.png" "$APP/Contents/Resources/nolux-menubar.png"

ICON_KEY=""
if command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  ICONSET="$(mktemp -d)/Nolux.iconset"
  mkdir -p "$ICONSET"
  for sz in 16 32 64 128 256 512; do
    sips -z "$sz" "$sz" "$ROOT/assets/nolux.png" --out "$ICONSET/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    if [[ "$sz2" -le 512 ]]; then
      sips -z "$sz2" "$sz2" "$ROOT/assets/nolux.png" --out "$ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
    else
      cp "$ROOT/assets/nolux.png" "$ICONSET/icon_${sz}x${sz}@2x.png"
    fi
  done
  iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Nolux.icns"
  rm -rf "$(dirname "$ICONSET")"
  ICON_KEY=$'    <key>CFBundleIconFile</key>\n    <string>Nolux</string>'
fi

cat > "$APP/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleExecutable</key>
    <string>Nolux</string>
    <key>CFBundleIdentifier</key>
    <string>com.nolux.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Nolux</string>
    <key>CFBundleDisplayName</key>
    <string>Nolux · 零光</string>
${ICON_KEY}
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>3.0.0</string>
    <key>CFBundleVersion</key>
    <string>3.0.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

echo "Created bundle: $APP"
