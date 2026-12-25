#!/bin/sh
# Đóng gói thành CommandFrontline.app (chạy trên macOS).
set -eu
cd "$(dirname "$0")/.."

cargo build --release

APP=dist/CommandFrontline.app
rm -rf dist
mkdir -p "$APP/Contents/MacOS"
cp target/release/command-frontline "$APP/Contents/MacOS/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Command Frontline</string>
  <key>CFBundleExecutable</key><string>command-frontline</string>
  <key>CFBundleIdentifier</key><string>io.github.command-frontline</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST

codesign --force --deep --sign - "$APP"
ditto -c -k --keepParent "$APP" dist/CommandFrontline-macos.zip
echo "Xong: $APP"
