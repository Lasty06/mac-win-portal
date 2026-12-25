//! Mac'te çalışan ajan. Yapılandırma: ~/.macwinportal/agent.json
mod keys;
mod session;
mod video;
mod xcode;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(not(target_os = "macos"))]
#[path = "mock.rs"]
mod platform;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn load_key() -> std::io::Result<String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or("/".into())).join(".macwinportal");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let p = dir.join("agent.json");
    if let Ok(s) = std::fs::read_to_string(&p) {
        let v: serde_json::Value = serde_json::from_str(&s)?;
        if let Some(k) = v["key"].as_str().filter(|k| proto::parse_key(k).is_some()) { return Ok(k.into()); }
        return Err(std::io::Error::other(format!("{} bozuk; silip yeniden başlatın", p.display())));
    }
    let k = proto::new_key();
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p)?;
    writeln!(f, "{}", serde_json::json!({ "key": k }))?;
    Ok(k)
}

/// Tailscale'in verdiği 100.64.0.0/10 adresi
fn tailscale_ip() -> Option<Ipv4Addr> {
    let n = sysinfo::Networks::new_with_refreshed_list();
    let v = n.values().flat_map(|d| d.ip_networks()).find_map(|i| match i.addr {
        IpAddr::V4(a) if a.octets()[0] == 100 && a.octets()[1] & 0xC0 == 64 => Some(a),
        _ => None,
    });
    v
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    let key = load_key().unwrap_or_else(|e| { eprintln!("anahtar: {e}"); std::process::exit(1) });
    if args.iter().any(|a| a == "--pair") {
        println!("Adres:   {}", tailscale_ip().map_or("(Tailscale bağlı değil)".into(), |i| i.to_string()));
        println!("Anahtar: {key}");
        return;
    }
    let psk = proto::parse_key(&key).unwrap();
    let port = opt("--port").and_then(|p| p.parse().ok()).unwrap_or(proto::PORT);
    let fixed: Option<IpAddr> = opt("--bind").map(|b| b.parse().expect("--bind geçersiz"));
    platform::ask_permissions();
    // Mac mini uyumasın; ekran yine de kapanabilir.
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("caffeinate").args(["-ims", "-w", &std::process::id().to_string()]).spawn();

    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    loop {
        // Varsayılan olarak yalnızca Tailscale arayüzünü dinle; ofis ağına kapalı kal.
        let Some(ip) = fixed.or_else(|| tailscale_ip().map(IpAddr::V4)) else {
            eprintln!("Tailscale bekleniyor...");
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let l = match TcpListener::bind(SocketAddr::new(ip, port)) {
            Ok(l) => l,
            Err(e) => { eprintln!("{ip}:{port}: {e}"); std::thread::sleep(Duration::from_secs(5)); continue; }
        };
        eprintln!("Dinleniyor: {ip}:{port}");
        l.set_nonblocking(true).unwrap();
        let mut idle = 0u32;
        loop {
            match l.accept() {
                Ok((s, peer)) => {
                    if ACTIVE.load(Ordering::SeqCst) >= 16 { continue; }
                    ACTIVE.fetch_add(1, Ordering::SeqCst);
                    std::thread::spawn(move || {
                        let _ = s.set_nonblocking(false);
                        match proto::secure(s, &psk, false) {
                            Ok((r, w)) => { eprintln!("Bağlandı: {peer}"); session::run(r, w); eprintln!("Ayrıldı: {peer}"); }
                            Err(e) => eprintln!("Reddedildi: {peer}: {e}"),
                        }
                        ACTIVE.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                    idle += 1;
                    // Tailscale adresi değiştiyse yeniden bağlan.
                    if fixed.is_none() && idle % 200 == 0 && tailscale_ip().is_some_and(|i| IpAddr::V4(i) != ip) { break; }
                }
            }
        }
    }
}
