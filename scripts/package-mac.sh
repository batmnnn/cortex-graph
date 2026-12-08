#!/bin/bash
# Builds Cortex.app and Cortex.dmg. Your notes stay in
# ~/Library/Application Support/Cortex (copied from this repo on first package).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP_NAME="Cortex"
DIST="$ROOT/dist"
APP="$DIST/$APP_NAME.app"
SUPPORT="$HOME/Library/Application Support/Cortex"

echo "Building release server…"
cargo build --release -p cortex-server

echo "Building studio UI…"
npm run build --workspaces=false --prefix "$ROOT/studio-ui"

echo "Assembling $APP_NAME.app…"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$ROOT/target/release/cortex-server" "$APP/Contents/MacOS/Cortex"
chmod +x "$APP/Contents/MacOS/Cortex"
cp "$ROOT/mac-watcher/watch_mac.py" "$APP/Contents/Resources/watch_mac.py"
mkdir -p "$APP/Contents/Resources/studio"
cp -R "$ROOT/studio-ui/dist/." "$APP/Contents/Resources/studio/"

cat > "$APP/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Cortex</string>
  <key>CFBundleDisplayName</key>
  <string>Cortex</string>
  <key>CFBundleIdentifier</key>
  <string>com.cortex.studio</string>
  <key>CFBundleVersion</key>
  <string>0.2.0</string>
  <key>CFBundleShortVersionString</key>
  <string>0.2.0</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>Cortex</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
  <key>LSMultipleInstancesProhibited</key>
  <true/>
</dict>
</plist>
EOF
printf 'APPL????' > "$APP/Contents/PkgInfo"

python3 - <<'PY'
import struct, zlib
from pathlib import Path

w = h = 1024
rows = []
for y in range(h):
    px = bytearray()
    for x in range(w):
        # matte charcoal canvas
        r, g, b = 22, 22, 26
        nx, ny = (x - 512) / 512, (y - 512) / 512
        # soft violet node
        d = (nx * nx + ny * ny) ** 0.5
        if d < 0.16:
            t = 1 - d / 0.16
            r = int(r + (139 - r) * t)
            g = int(g + (124 - g) * t)
            b = int(b + (246 - b) * t)
        # three faint spokes
        for ang in (-0.9, 0.35, 2.2):
            import math
            ca, sa = math.cos(ang), math.sin(ang)
            proj = nx * ca + ny * sa
            side = abs(nx * -sa + ny * ca)
            if 0.16 < proj < 0.62 and side < 0.025:
                r, g, b = 110, 102, 168
            nd = ((nx - ca * 0.62) ** 2 + (ny - sa * 0.62) ** 2) ** 0.5
            if nd < 0.055:
                t = 1 - nd / 0.055
                r = int(r + (236 - r) * t)
                g = int(g + (236 - g) * t)
                b = int(b + (239 - b) * t)
        px += bytes((r, g, b))
    rows.append(px)

def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

raw = b"".join(b"\x00" + row for row in rows)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
Path("/tmp/cortex-icon-1024.png").write_bytes(png)
PY

ICONSET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$ICONSET"
for size in 16 32 64 128 256 512; do
  sips -z "$size" "$size" /tmp/cortex-icon-1024.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  if [[ "$double" -le 1024 ]]; then
    sips -z "$double" "$double" /tmp/cortex-icon-1024.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
  fi
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

echo "Copying your vault into Application Support (only if this Mac has no Cortex data yet)…"
mkdir -p "$SUPPORT"
if [[ ! -f "$SUPPORT/cortex.sqlite" && -f "$ROOT/cortex.sqlite" ]]; then
  cp "$ROOT/cortex.sqlite" "$SUPPORT/cortex.sqlite"
  [[ -f "$ROOT/cortex.sqlite-wal" ]] && cp "$ROOT/cortex.sqlite-wal" "$SUPPORT/cortex.sqlite-wal" || true
  [[ -f "$ROOT/cortex.sqlite-shm" ]] && cp "$ROOT/cortex.sqlite-shm" "$SUPPORT/cortex.sqlite-shm" || true
fi
if [[ ! -d "$SUPPORT/vault" && -d "$ROOT/vault" ]]; then
  cp -R "$ROOT/vault" "$SUPPORT/vault"
fi

echo "Signing…"
codesign --force --sign - "$APP/Contents/MacOS/Cortex"
codesign --force --sign - "$APP"

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
echo "Creating Cortex.dmg…"
rm -f "$DIST/Cortex.dmg"
hdiutil create -volname "Cortex" -srcfolder "$STAGE" -ov -format UDZO "$DIST/Cortex.dmg" >/dev/null
rm -rf "$STAGE"

echo
echo "Ready:"
echo "  App  $APP"
echo "  Disk $DIST/Cortex.dmg"
echo "  Data $SUPPORT"
