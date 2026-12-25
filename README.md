# MacWin Portal

Evdeki Windows 11'den ofisteki Mac mini'yi yönetir; Mac'te derlenen iOS uygulamasını Windows'a USB ile bağlı iPhone'a kurar.

## Mac mini kurulumu (bir kez, başındayken)
1. Xcode'u kurup bir kez açın, Apple hesabınızı ekleyin.
2. [Releases](https://github.com/Lasty06/mac-win-portal/releases/latest) sayfasından `MacWinPortal-Mac.zip` dosyasını indirip açın.
3. Terminal'de açılan klasöre girip `bash kur.sh` çalıştırın. Açılan MacWin Portal penceresinde **bağlantı kodu**, izinler ve son bağlantılar görünür; pencere sonradan Dock'tan veya Uygulamalar klasöründen açılır.
4. Betik Sistem Ayarları'nı açınca MacWinPortalAgent için **Ekran Kaydı** ve **Erişilebilirlik** izinlerini verin; ajan bunu kendisi algılar.
5. Sistem Ayarları > Enerji: elektrik kesintisinden sonra otomatik başlatmayı açın.
6. Ajan, kullanıcı oturumu açıkken çalışır. Yeniden başlatmada kendiliğinden gelmesi için otomatik oturum açma gerekir; FileVault açıkken bu kullanılamaz.

Günlük: `~/Library/Logs/macwinportal.log`. Kod, penceredeki **Yeni kod üret** düğmesiyle yenilenir.

## Windows 11 kurulumu
1. iPhone sürücüsü için Microsoft Store'dan **Apple Devices** uygulamasını kurun.
2. [Releases](https://github.com/Lasty06/mac-win-portal/releases/latest) sayfasından `MacWinPortal-Windows.zip` dosyasını indirip açın. `macwinportal.exe` ve `ios.exe` aynı klasörde dursun; `macwinportal.exe`'yi açıp bağlantı kodunu girin.

Son bağlantılar listesindeki ışık Mac'in durumunu gösterir: yeşil aktif, sarı kontrol ediliyor, kırmızı pasif.

## Port yönlendirme (isteğe bağlı)
Gerekmez; ama aktarma sunucusuna düşmeden hep doğrudan bağlanmak için ofis yönlendiricisinde **UDP 47820** portunu Mac'in yerel IP adresinin 47820 portuna yönlendirin (adres Mac penceresinde yazar). Sonra Windows'ta ✎ ile ofisin dış IP adresini girin.

## Güncelleme
İki uygulama da açılışta GitHub'daki son sürümü denetler ve hazırsa **Güncelle** düğmesi gösterir; siz basmadan bir şey kurulmaz. Mac, Windows'taki **Mac** sekmesinden uzaktan da güncellenebilir.

## iPhone
- USB ile bağlayıp "Güven"e dokunun; Ayarlar > Gizlilik ve Güvenlik > Geliştirici Modu'nu açın.
- Cihazın UDID'si (Cihazlar sekmesinde yazar) Apple Developer hesabında kayıtlı olmalı. Telefon Mac'e hiç bağlanmadığı için Xcode bunu kendisi kaydedemez.

## Güvenlik
- Hesap, ek program veya port yönlendirme gerekmez. Bilgisayarlar birbirini [iroh](https://github.com/n0-computer/iroh) ile bulur ve mümkünse doğrudan bağlanır.
- Doğrudan bağlantı kurulamazsa trafik n0 firmasının ücretsiz ve herkese açık aktarma sunucularından geçer. İçerik uçtan uca şifrelidir (QUIC/TLS 1.3 ve Noise), sunucu göremez; ama IP adreslerini ve bağlantı zamanını görebilir. Bu sunucuların hızı ve sürekliliği garanti edilmez.
- Bağlantı kodu 125 bit rastgeledir. Kodu bilen Mac'i tamamen yönetir: parola gibi saklayın.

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
