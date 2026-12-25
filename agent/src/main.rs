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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn dir() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or("/".into())).join(".macwinportal") }

/// launchd yeniden başlatınca pencere yine açılsın.
fn restart_showing() -> ! {
    let _ = std::fs::write(dir().join("show"), "");
    std::process::exit(0)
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
            if (c && !old.0) || (i && !old.1) { eprintln!("İzin verildi, yeniden başlatılıyor"); restart_showing(); }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    let has = |n: &str| args.iter().any(|a| a == n);
    let code = load_code(has("--new-code")).unwrap_or_else(|e| { eprintln!("bağlantı kodu: {e}"); std::process::exit(1) });
    if has("--pair") || has("--new-code") {
        println!("Bağlantı kodu: {code}");
        return;
    }
    if has("--check") {
        println!("{} {}", platform::can_capture(), platform::can_input());
        return;
    }
    // Tek kopya: ikinci açılış (Finder'dan çift tıklama) yalnızca çalışan kopyanın penceresini açar.
    let lock = std::fs::File::create(dir().join("agent.lock")).expect("kilit dosyası");
    if lock.try_lock().is_err() { let _ = std::fs::write(dir().join("show"), ""); return; }
    state::load(&dir());
    let sec = proto::parse_code(&code).unwrap();
    let now = (platform::can_capture(), platform::can_input());
    eprintln!("İzinler: ekran={} girdi={}", now.0, now.1);
    if !(now.0 && now.1) {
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
        let ep = loop {
            match proto::p2p::listen(&sec).await {
                Ok(e) => break e,
                Err(e) => { eprintln!("ağ açılamadı: {e}"); tokio::time::sleep(Duration::from_secs(5)).await; }
            }
        };
        let e2 = ep.clone();
        tokio::spawn(async move { e2.online().await; state::online(); eprintln!("Çevrimiçi"); });
        proto::p2p::serve(ep, move |s, who| handle(s, who, psk)).await;
    });
}
