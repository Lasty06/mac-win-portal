#!/bin/bash
# Mac ajanını derler, imzalar ve oturum açılışında başlayacak şekilde kurar.
set -euo pipefail
cd "$(dirname "$0")"
if [ -d MacWinPortalAgent.app ]; then
  SRC="$PWD/MacWinPortalAgent.app"   # Release paketinden gelen hazır uygulama
else
  cd ..
  command -v cargo >/dev/null || [ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
  command -v cargo >/dev/null || { echo "Rust yok. https://rustup.rs adresinden kurup bu betiği yeniden çalıştırın."; exit 1; }
  xcode-select -p >/dev/null || { echo "Önce Xcode'u kurup bir kez açın."; exit 1; }
  cargo build --release -p macwinportal-agent
  SRC="$PWD/target/MacWinPortalAgent.app"
  ./mac/paketle.sh target/release/macwinportal-agent "$SRC"
fi

ID=com.macwinportal.agent
APP="$HOME/Applications/MacWinPortalAgent.app"
PL="$HOME/Library/LaunchAgents/$ID.plist"
launchctl bootout "gui/$(id -u)/$ID" 2>/dev/null || true
mkdir -p "$HOME/Applications" "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
rm -rf "$APP"
cp -R "$SRC" "$APP"
# Paket noter onaylı değil; tarayıcının eklediği karantina işareti ajanın açılmasını engeller.
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
BIN="$APP/Contents/MacOS/macwinportal-agent"

# Geliştirici sertifikasıyla imzalanırsa güncellemede gizlilik izinleri korunur.
# İptal edilmiş sertifikayla imzalanan uygulamayı macOS zararlı sayar; bu yüzden her birini Apple'a sor.
SIGN=""
T=$(mktemp -d)
for H in $(security find-identity -v -p codesigning | awk '/Apple Development/{print $2}' | sort -u); do
  security find-certificate -a -c "Apple Development" -Z -p | awk -v h="$H" '/^SHA-1 hash:/{on=($3==h)} on&&/BEGIN CERT/{p=1} p{print} /END CERT/{p=0}' > "$T/c.pem"
  if R=$(security verify-cert -c "$T/c.pem" -p codeSign -R ocsp -R require 2>&1); then
    echo "Sertifika ${H:0:8}: geçerli"; SIGN="$H"; break
  fi
  echo "Sertifika ${H:0:8}: kullanılmıyor ($(echo "$R" | grep -oE 'CSSMERR[A-Z_]*' | head -1 || true))"
done
rm -rf "$T"
if [ -n "$SIGN" ]; then codesign --force --sign "$SIGN" "$APP"
else echo "Geçerli geliştirici sertifikası yok; paketin kendi imzası kullanılıyor. Güncellemelerde izinleri yeniden vermeniz gerekir."; fi

# Arka plan servisini kurmadan önce macOS'in uygulamaya izin verdiğinden emin ol.
PAIR=$("$BIN" --pair) || true
sleep 1
if [ -z "$PAIR" ] || [ ! -x "$BIN" ]; then
  rm -f "$PL"
  echo; echo "KURULAMADI: macOS uygulamayı engelledi. Yukarıdaki satırları geliştiriciye iletin; Mac'in korumasını kapatmayın."
  exit 1
fi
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
echo; echo "Kuruldu. Windows'taki MacWin Portal'a şu kodu girin (kimseyle paylaşmayın):"
echo "$PAIR"
echo; echo "Açılan pencerelerden MacWinPortalAgent için Ekran Kaydı ve Erişilebilirlik izni verin, sonra:"
echo "  launchctl kickstart -k gui/$(id -u)/$ID"
