#!/bin/bash
# Kullanım: paketle.sh <ajan dosyası> <çıktı.app>
set -euo pipefail
APP="$2"
ID=com.macwinportal.agent
V=$(sed -n 's/^version = "\(.*\)"/\1/p' "$(dirname "$0")/../agent/Cargo.toml" | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "$1" "$APP/Contents/MacOS/macwinportal-agent"
cat > "$APP/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleName</key><string>MacWinPortalAgent</string>
<key>CFBundleExecutable</key><string>macwinportal-agent</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$V</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSUIElement</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Aynı ağdaki Windows bilgisayarınızla doğrudan ve daha hızlı bağlantı kurmak için.</string>
<key>NSAppleEventsUsageDescription</key><string>Uzaktan kilitleme, yeniden başlatma ve kapatma için.</string>
</dict></plist>
P
codesign --force --sign - "$APP"
