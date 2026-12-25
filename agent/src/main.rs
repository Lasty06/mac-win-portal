//! Mac'te çalışan ajan. Yapılandırma: ~/.macwinportal/agent.json
mod keys;
mod session;
mod state;
mod video;
mod xcode;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(target_os = "macos")]
mod mac_ui;
#[cfg(not(target_os = "macos"))]
#[path = "mock.rs"]
mod platform;

use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

fn dir() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or("/".into())).join(".macwinportal") }

static VISIBLE: AtomicBool = AtomicBool::new(false);
/// launchd ajanı hemen yeniden başlatır. Pencere yalnızca zaten açıktıysa yeniden açılır.
pub fn restart() -> ! {
    if VISIBLE.load(Ordering::SeqCst) { let _ = std::fs::write(dir().join("show"), ""); }
    std::process::exit(0)
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub fn check_update() {
    let _ = state::upd_run(proto::update::latest, |v, u| u.latest = Some(v.clone()));
}
/// Son sürümü indirip uygulamayı yerinde değiştirir; ardından `restart` çağrılmalı.
pub fn update() -> Result<String, String> {
    state::upd_run(|| {
        let v = proto::update::latest()?;
        if !proto::update::newer(&v, VERSION) { return Err(format!("zaten güncel ({VERSION})")); }
        let d = dir().join("guncelleme");
        proto::update::fetch(&v, "MacWinPortal-Mac.zip", &d)?;
        let mut c = proto::update::command("/bin/bash");
        c.arg(d.join("MacWinPortal-Mac/kur.sh")).arg("--guncelle");
        let r = proto::update::run(c);
        let _ = std::fs::remove_dir_all(&d);
        eprintln!("Güncelleme {VERSION} -> {v}: {r:?}");
        r.map(|_| v)
    }, |_, _| {})
}

pub fn load_code(renew: bool) -> std::io::Result<String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = dir();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let p = dir.join("agent.json");
    if !renew {
        // 0.1.x sürümünün "key" alanı bilerek okunmaz: eski anahtar geçersiz olur, yeni kod üretilir.
        let v: serde_json::Value = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if let Some(c) = v["code"].as_str().filter(|c| proto::parse_code(c).is_some()) { return Ok(c.into()); }
    }
    let c = proto::new_code();
    let tmp = dir.join(format!("agent.{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    writeln!(f, "{}", serde_json::json!({ "code": c }))?;
    std::fs::rename(&tmp, &p)?;
    Ok(c)
}

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
struct Slot;
impl Drop for Slot { fn drop(&mut self) { ACTIVE.fetch_sub(1, Ordering::SeqCst); } }

fn handle(s: TcpStream, who: String, psk: [u8; 32]) {
    let n = ACTIVE.fetch_add(1, Ordering::SeqCst);
    let slot = Slot;
    if n >= 16 { return; }
    std::thread::spawn(move || {
        let _slot = slot;
        match proto::secure(s, &psk, false) {
            Ok((r, w)) => { eprintln!("Bağlandı: {who}"); session::run(r, w); eprintln!("Ayrıldı: {who}"); }
            Err(e) => eprintln!("Reddedildi: {who}: {e}"),
        }
    });
}

/// macOS, Ekran Kaydı iznini çalışan sürece yansıtmaz. Taze bir alt süreçle yoklar; izin
/// değişince çıkar ve launchd ajanı yeni izinle yeniden başlatır.
fn watch_permissions(old: (bool, bool)) {
    let Ok(exe) = std::env::current_exe() else { return };
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let Ok(o) = std::process::Command::new(&exe).arg("--check").output() else { continue };
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        let v: Vec<bool> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if let [c, i] = v[..] {
            if (c && !old.0) || (i && !old.1) {
                // Yeniden başlatma işe yaramadıysa döngüye girme: aynı durum için bir kez dene.
                let (f, key) = (dir().join("izin-denemesi"), format!("{c} {i}"));
                if std::fs::read_to_string(&f).is_ok_and(|x| x == key) { return; }
                let _ = std::fs::write(&f, key);
                eprintln!("İzin verildi, yeniden başlatılıyor");
                restart();
            }
        }
    }
}

/// launchd servisini başlatır; servis kurulu değilse false.
fn kickstart(kill: bool) -> bool {
    let Ok(uid) = proto::update::run({ let mut c = proto::update::command("id"); c.arg("-u"); c }) else { return false };
    let mut c = proto::update::command("launchctl");
    c.arg("kickstart");
    if kill { c.arg("-k"); }
    c.arg(format!("gui/{uid}/com.macwinportal.agent"));
    proto::update::run(c).is_ok()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    let has = |n: &str| args.iter().any(|a| a == n);
    let code = load_code(has("--new-code")).unwrap_or_else(|e| { eprintln!("bağlantı kodu: {e}"); std::process::exit(1) });
    if has("--version") { println!("{VERSION}"); return; }
    if has("--pair") || has("--new-code") {
        println!("Bağlantı kodu: {code}");
        return;
    }
    if has("--check") {
        println!("{} {}", platform::can_capture(), platform::can_input());
        return;
    }
    if has("--update") {
        match update() {
            Ok(v) => { println!("{v} kuruldu"); kickstart(true); }
            Err(e) => { eprintln!("{e}"); std::process::exit(1); }
        }
        return;
    }
    // Uygulamayı yalnızca launchd çalıştırır (--service). Finder'dan açılan ya da macOS'in izin
    // sonrası yeniden açtığı kopya, servisi uyandırıp pencereyi istetir ve çıkar.
    let service = has("--service");
    if !service && !has("--bind") {
        let _ = std::fs::write(dir().join("show"), "");
        if kickstart(false) { return; }
    }
    let lock = std::fs::File::create(dir().join("agent.lock")).expect("kilit dosyası");
    if service { let _ = lock.lock(); } else if lock.try_lock().is_err() { return; }
    std::thread::spawn(|| loop { check_update(); std::thread::sleep(Duration::from_secs(6 * 3600)); });
    state::load(&dir());
    let sec = proto::parse_code(&code).unwrap();
    let now = (platform::can_capture(), platform::can_input());
    eprintln!("İzinler: ekran={} girdi={}", now.0, now.1);
    if now.0 && now.1 { let _ = std::fs::remove_file(dir().join("izin-denemesi")); } else {
        platform::ask_permissions();
        std::thread::spawn(move || watch_permissions(now));
    }
    // Mac mini uyumasın; ekran yine de kapanabilir.
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("caffeinate").args(["-ims", "-w", &std::process::id().to_string()]).spawn();

    let bind = opt("--bind").map(|ip| SocketAddr::new(ip.parse::<IpAddr>().expect("--bind geçersiz"), opt("--port").and_then(|p| p.parse().ok()).unwrap_or(proto::PORT)));
    let net = std::thread::spawn(move || network(bind, sec));
    #[cfg(target_os = "macos")]
    mac_ui::run(code, dir()); // AppKit ana iş parçacığını ister
    let _ = net.join();
}

fn network(bind: Option<SocketAddr>, sec: proto::Secret) {
    let psk = sec.psk;
    // --bind: internet yerine yalnızca verilen yerel adresi dinle (yerel ağ ve test için).
    if let Some(a) = bind {
        let l = TcpListener::bind(a).unwrap_or_else(|e| { eprintln!("{a}: {e}"); std::process::exit(1) });
        eprintln!("Dinleniyor: {a}");
        state::online();
        for s in l.incoming().flatten() { let who = s.peer_addr().map_or("?".into(), |a| a.to_string()); handle(s, who, psk); }
        return;
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async move {
        let mut tries = 0;
        let ep = loop {
            // Port başka bir programdaysa bir süre sonra rastgele portla devam et.
            let port = if tries < 4 { proto::PORT } else { 0 };
            tries += 1;
            match proto::p2p::listen(&sec, port).await {
                Ok(e) => break e,
                Err(e) => { eprintln!("ağ açılamadı: {e}"); tokio::time::sleep(Duration::from_secs(5)).await; }
            }
        };
        let port = ep.bound_sockets().iter().find(|a| a.is_ipv4()).map_or(0, |a| a.port());
        eprintln!("UDP portu: {port}");
        state::set_port(port);
        let e2 = ep.clone();
        tokio::spawn(async move { e2.online().await; state::online(); eprintln!("Çevrimiçi"); });
        proto::p2p::serve(ep, move |s, who| handle(s, who, psk)).await;
    });
}
