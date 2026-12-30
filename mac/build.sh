#!/usr/bin/env bash
# Збирає khort.app і .dmg на Mac: Rust і Xcode Command Line Tools. Для обох видів процесорів.
# Без облікового запису Apple підпис лише місцевий: на чужому Mac доведеться натиснути «Open Anyway» у налаштуваннях безпеки.
set -euo pipefail
cd "$(dirname "$0")/.."
V="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
export MACOSX_DEPLOYMENT_TARGET=11.0
for t in aarch64-apple-darwin x86_64-apple-darwin; do rustup target add "$t"; cargo build --release --locked --target "$t" -p khort; done
A=out/khort.app; rm -rf "$A"; mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources"
lipo -create target/{aarch64,x86_64}-apple-darwin/release/khort -output "$A/Contents/MacOS/khort"
I="$(mktemp -d)/khort.iconset"; mkdir "$I"
sips -s format png assets/icon.ico --out "$I/src.png" >/dev/null
for s in 16 32 128 256; do sips -z $s $s "$I/src.png" --out "$I/icon_${s}x$s.png" >/dev/null; done; rm "$I/src.png"
iconutil -c icns "$I" -o "$A/Contents/Resources/khort.icns"
cat > "$A/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.bygato.khort</string>
<key>CFBundleName</key><string>khort</string>
<key>CFBundleExecutable</key><string>khort</string>
<key>CFBundleIconFile</key><string>khort</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$V</string>
<key>CFBundleVersion</key><string>$V</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>khort finds your devices on the local network and sends files to them.</string>
</dict></plist>
P
codesign --force --deep -s - "$A"
hdiutil create -volname khort -srcfolder "$A" -ov -format UDZO "out/khort-$V-mac.dmg"
ls -la out
