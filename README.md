# MacWin Portal

Evdeki Windows 11'den ofisteki Mac mini'yi yönetir; Mac'te derlenen iOS uygulamasını Windows'a USB ile bağlı iPhone'a kurar.

## Mac mini kurulumu (bir kez, başındayken)
1. [Tailscale](https://tailscale.com/download) kurup oturum açın.
2. Xcode'u kurup bir kez açın, Apple hesabınızı ekleyin.
3. [Releases](https://github.com/Lasty06/mac-win-portal/releases/latest) sayfasından `MacWinPortal-Mac.zip` dosyasını indirip açın.
4. Terminal'de açılan klasöre girip `bash kur.sh` çalıştırın; yazdığı **adres** ve **anahtarı** not edin.
5. Sistem Ayarları > Gizlilik ve Güvenlik: MacWinPortalAgent için **Ekran Kaydı** ve **Erişilebilirlik** izinlerini açın, betiğin son satırındaki komutla ajanı yeniden başlatın.
6. Sistem Ayarları > Enerji: elektrik kesintisinden sonra otomatik başlatmayı açın.
7. Ajan, kullanıcı oturumu açıkken çalışır. Yeniden başlatmada kendiliğinden gelmesi için otomatik oturum açma gerekir; FileVault açıkken bu kullanılamaz.

Günlük: `~/Library/Logs/macwinportal.log`. Anahtarı yenilemek için `~/.macwinportal/agent.json` dosyasını silip ajanı yeniden başlatın.

## Windows 11 kurulumu
1. Aynı hesapla Tailscale kurun.
2. iPhone sürücüsü için Microsoft Store'dan **Apple Devices** uygulamasını kurun.
3. [Releases](https://github.com/Lasty06/mac-win-portal/releases/latest) sayfasından `MacWinPortal-Windows.zip` dosyasını indirip açın. `macwinportal.exe` ve `ios.exe` aynı klasörde dursun; `macwinportal.exe`'yi açıp adres ve anahtarı girin.

## iPhone
- USB ile bağlayıp "Güven"e dokunun; Ayarlar > Gizlilik ve Güvenlik > Geliştirici Modu'nu açın.
- Cihazın UDID'si (Cihazlar sekmesinde yazar) Apple Developer hesabında kayıtlı olmalı. Telefon Mac'e hiç bağlanmadığı için Xcode bunu kendisi kaydedemez.

## Güvenlik
- Bağlantı Noise (ChaCha20-Poly1305) ile şifrelidir ve 256 bitlik anahtar olmadan kurulamaz.
- Ajan yalnızca Tailscale adresini dinler. `--bind <ip>` ile değiştirilebilir.
- Anahtara sahip olan Mac'i tamamen yönetir: parola gibi saklayın.

## Geliştirme
Mac'te kaynaktan kurmak için Rust kurup `./mac/kur.sh` çalıştırın. `main` dalında `agent/Cargo.toml` içindeki sürüm numarası artınca yeni sürüm kendiliğinden yayımlanır.
```
cd client/ui && npm install && npm run build     # arayüz
cargo test && cargo build && node tests/e2e.js   # Linux'ta sahte Mac ile
cargo check -p macwinportal-agent --target aarch64-apple-darwin
cargo build --release -p macwinportal --target x86_64-pc-windows-gnu
```
`proto`: ortak protokol. `agent`: Mac ajanı (`mac.rs` gerçek, `mock.rs` test). `client`: Windows istemcisi ve arayüz.

iOS cihaz işlemleri [go-ios](https://github.com/danielpaulus/go-ios) (MIT) ile yapılır.
