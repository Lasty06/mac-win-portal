#!/bin/bash
# Mac ajanını derler, imzalar ve oturum açılışında başlayacak şekilde kurar.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || [ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
command -v cargo >/dev/null || { echo "Rust yok. https://rustup.rs adresinden kurup bu betiği yeniden çalıştırın."; exit 1; }
xcode-select -p >/dev/null || { echo "Önce Xcode'u kurup bir kez açın."; exit 1; }

cargo build --release -p macwinportal-agent
ID=com.macwinportal.agent
APP="$HOME/Applications/MacWinPortalAgent.app"
PL="$HOME/Library/LaunchAgents/$ID.plist"
launchctl bootout "gui/$(id -u)/$ID" 2>/dev/null || true
mkdir -p "$APP/Contents/MacOS" "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
cp target/release/macwinportal-agent "$APP/Contents/MacOS/"
cat > "$APP/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleName</key><string>MacWinPortalAgent</string>
<key>CFBundleExecutable</key><string>macwinportal-agent</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSUIElement</key><true/>
<key>NSAppleEventsUsageDescription</key><string>Uzaktan kilitleme, yeniden başlatma ve kapatma için.</string>
</dict></plist>
P
# Geliştirici sertifikasıyla imzalanırsa güncellemede gizlilik izinleri korunur.
SIGN=$(security find-identity -v -p codesigning | awk '/Apple Development/{print $2; exit}')
[ -n "$SIGN" ] || echo "Uyarı: Apple Development sertifikası yok; her güncellemede izinleri yeniden vermeniz gerekir."
codesign --force --sign "${SIGN:--}" "$APP"
cat > "$PL" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>$ID</string>
<key>ProgramArguments</key><array><string>$APP/Contents/MacOS/macwinportal-agent</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
<key>LimitLoadToSessionType</key><string>Aqua</string>
<key>ProcessType</key><string>Interactive</string>
<key>EnvironmentVariables</key><dict><key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string></dict>
<key>StandardErrorPath</key><string>$HOME/Library/Logs/macwinportal.log</string>
</dict></plist>
P
launchctl bootstrap "gui/$(id -u)" "$PL"
sleep 2
echo; echo "Kuruldu. Windows'ta girilecek bilgiler:"
"$APP/Contents/MacOS/macwinportal-agent" --pair
echo; echo "Açılan pencerelerden MacWinPortalAgent için Ekran Kaydı ve Erişilebilirlik izni verin, sonra:"
echo "  launchctl kickstart -k gui/$(id -u)/$ID"
