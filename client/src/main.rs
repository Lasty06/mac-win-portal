//! Windows istemcisi: yerel arayüz sunucusu + Mac bağlantısı + USB cihaz köprüsü.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ios;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use proto::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

pub fn data_dir() -> PathBuf {
    let b = std::env::var_os("MACWINPORTAL_DATA").or(std::env::var_os("LOCALAPPDATA")).or(std::env::var_os("HOME")).map(PathBuf::from).unwrap_or(".".into());
    let d = b.join("MacWinPortal");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn downloads() -> PathBuf {
    let b = std::env::var_os("USERPROFILE").or(std::env::var_os("HOME")).map(PathBuf::from).unwrap_or(".".into());
    let d = b.join("Downloads").join("MacWinPortal");
    let _ = std::fs::create_dir_all(&d);
    d
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Local {
    Save { config: Value },
    /// `addr`: Mac'in bilinen dış adresi (isteğe bağlı); `tcp:` ile başlarsa yalnızca o adrese TCP ile bağlanır.
    Connect { code: String, #[serde(default)] addr: String },
    /// Mac şu an ulaşılabilir mi?
    Probe { code: String, #[serde(default)] addr: String },
    Disconnect,
    Download { path: String },
    /// Mac'teki .ipa'yı indirip seçili cihaza kurar ve başlatır.
    Install { path: String, bundle: String, udid: String },
    Syslog { udid: String, on: bool, #[serde(default)] filter: String },
    Screenshot { udid: String },
    Crashes { udid: String },
    OpenDownloads,
    CheckUpdate,
    Update,
}

#[derive(Clone)]
struct Ui(UnboundedSender<Message>);
impl Ui {
    fn local(&self, v: Value) { let _ = self.0.send(Message::Text(format!("L{v}").into())); }
    fn note(&self, ok: bool, msg: impl Into<String>) { self.local(json!({"t": "note", "ok": ok, "msg": msg.into()})); }
    fn log(&self, line: String) { self.local(json!({"t": "log", "lines": [line]})); }
}

enum Purpose { Save, Install { udid: String, bundle: String } }
struct Download { purpose: Purpose, file: Option<(std::fs::File, PathBuf)>, got: u64, size: u64, name: String, shown: Instant }
type Downloads = Arc<Mutex<HashMap<u32, Download>>>;

struct App { token: String, uis: AtomicUsize, seen: AtomicBool }

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()).unwrap_or(PORT + 1);
    let app = Arc::new(App { token: random_hex(), uis: AtomicUsize::new(0), seen: AtomicBool::new(false) });
    // Sabit port, tarayıcının pano iznini hatırlaması için; doluysa rastgele bir port.
    let me = std::env::current_exe().ok();
    if args.iter().any(|a| a == "--update") {
        if let Err(e) = tokio::task::spawn_blocking(self_update).await.unwrap() { eprintln!("{e}"); std::process::exit(1); }
        relaunch(&args.iter().skip(1).filter(|a| *a != "--update").cloned().collect::<Vec<_>>());
    }
    if args.iter().any(|a| a == "--after-update") {
        // Eski sürüm kapanıp portu bırakana kadar bekle, sonra artıklarını sil.
        for _ in 0..30 { if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() { break; } tokio::time::sleep(Duration::from_millis(200)).await; }
    }
    if let Some(d) = me.as_ref().and_then(|m| m.parent()) { for f in std::fs::read_dir(d).into_iter().flatten().flatten() { if f.file_name().to_string_lossy().ends_with(".eski") { let _ = std::fs::remove_file(f.path()); } } }
    let l = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("yerel port açılamadı"),
    };
    let url = format!("http://127.0.0.1:{}/?t={}", l.local_addr().unwrap().port(), app.token);
    if args.iter().any(|a| a == "--no-open") { println!("{url}"); } else { open_ui(&url); }

    // Pencere kapandıktan kısa süre sonra kendiliğinden kapan.
    let a = app.clone();
    tokio::spawn(async move {
        let mut idle = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            idle = if a.uis.load(Ordering::SeqCst) == 0 { idle + 1 } else { 0 };
            if idle > if a.seen.load(Ordering::SeqCst) { 10 } else { 90 } { ios::stop_tunnel(); std::process::exit(0); }
        }
    });
    let file = |ct: &'static str, body: &'static str| get(move || async move {
        ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], body)
    });
    let r = axum::Router::new()
        .route("/", file("text/html; charset=utf-8", include_str!("../ui/index.html")))
        .route("/app.js", file("text/javascript; charset=utf-8", include_str!("../ui/dist/app.js")))
        .route("/app.css", file("text/css; charset=utf-8", include_str!("../ui/dist/app.css")))
        .route("/ws", get(ws))
        .with_state(app);
    axum::serve(l, r).await.unwrap();
}

/// Yeni sürümü indirip bu klasördeki dosyalarla değiştirir. Windows çalışan .exe'nin
/// silinmesine değil ama yeniden adlandırılmasına izin verir.
fn self_update() -> Result<String, String> {
    use proto::update as up;
    let v = up::latest()?;
    if !up::newer(&v, env!("CARGO_PKG_VERSION")) { return Err(format!("Zaten güncel ({})", env!("CARGO_PKG_VERSION"))); }
    if !cfg!(windows) { return Err("Kendiliğinden güncelleme yalnızca Windows'ta çalışır".into()); }
    let tmp = data_dir().join("guncelleme");
    up::fetch(&v, "MacWinPortal-Windows.zip", &tmp)?;
    let src = tmp.join("MacWinPortal-Windows");
    let dst = std::env::current_exe().map_err(|e| e.to_string())?.parent().ok_or("klasör bulunamadı")?.to_path_buf();
    let files = ["ios.exe", "macwinportal.exe"];
    for f in files { if !std::fs::metadata(src.join(f)).is_ok_and(|m| m.len() > 100_000) { return Err(format!("indirilen pakette {f} eksik")); } }
    let mut done: Vec<&str> = vec![];
    let r = files.iter().try_for_each(|f| -> std::io::Result<()> {
        let (to, old) = (dst.join(f), dst.join(format!("{f}.eski")));
        let _ = std::fs::remove_file(&old);
        if to.exists() { std::fs::rename(&to, &old)?; }
        done.push(f);
        std::fs::copy(src.join(f), &to).map(|_| ())
    });
    if let Err(e) = r {
        for f in done { let _ = std::fs::remove_file(dst.join(f)); let _ = std::fs::rename(dst.join(format!("{f}.eski")), dst.join(f)); }
        return Err(format!("Dosyalar değiştirilemedi: {e}"));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(v)
}
fn relaunch(args: &[String]) -> ! {
    ios::stop_tunnel();
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("macwinportal.exe"))).unwrap_or("macwinportal.exe".into());
    let _ = std::process::Command::new(exe).args(args).arg("--after-update").spawn();
    std::process::exit(0)
}

fn open_ui(url: &str) {
    #[cfg(windows)]
    {
        for v in ["ProgramFiles(x86)", "ProgramFiles"] {
            let Some(p) = std::env::var_os(v) else { continue };
            let e = PathBuf::from(p).join("Microsoft/Edge/Application/msedge.exe");
            // Ayrı profil: --app penceresi kendi boyutunu ve pano iznini hatırlar.
            if e.exists() && std::process::Command::new(e).arg(format!("--app={url}")).arg(format!("--user-data-dir={}", data_dir().join("edge").display()))
                .args(["--no-first-run", "--start-maximized"]).spawn().is_ok() { return; }
        }
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
    #[cfg(not(windows))]
    println!("{url}");
}

async fn ws(State(app): State<Arc<App>>, Query(q): Query<HashMap<String, String>>, h: HeaderMap, up: WebSocketUpgrade) -> Response {
    // Başka bir web sitesinin bu yerel sunucuya bağlanmasını engeller.
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let origin = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()).unwrap_or("");
    if q.get("t") != Some(&app.token) || origin != format!("http://{host}") { return StatusCode::FORBIDDEN.into_response(); }
    up.max_message_size(16 << 20).on_upgrade(move |s| async move {
        app.uis.fetch_add(1, Ordering::SeqCst);
        app.seen.store(true, Ordering::SeqCst);
        session(s).await;
        app.uis.fetch_sub(1, Ordering::SeqCst);
    })
}

async fn session(s: WebSocket) {
    let (mut wtx, mut wrx) = s.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move { while let Some(m) = rx.recv().await { if wtx.send(m).await.is_err() { break; } } });
    let ui = Ui(tx);
    let cfg = std::fs::read_to_string(data_dir().join("config.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(json!({}));
    ui.local(json!({"t": "config", "config": cfg, "version": env!("CARGO_PKG_VERSION")}));
    check_update(&ui);

    let alive = Arc::new(AtomicBool::new(true));
    let (u, a) = (ui.clone(), alive.clone());
    std::thread::spawn(move || {
        let mut last = Value::Null;
        while a.load(Ordering::SeqCst) {
            let v = match ios::devices() { Ok(d) => json!({"t": "devices", "items": d}), Err(e) => json!({"t": "devices", "items": [], "error": e}) };
            if v != last { u.local(v.clone()); last = v; }
            std::thread::sleep(Duration::from_secs(3));
        }
    });

    let mut st = Sess { ui, mac: Default::default(), dl: Default::default(), syslog: None };
    while let Some(Ok(m)) = wrx.next().await {
        match m {
            Message::Text(t) => match t.as_str().split_at_checked(1) {
                Some(("R", j)) => if let Some(o) = st.out() { o.send(K_JSON, j.as_bytes().to_vec()); },
                Some(("L", j)) => match serde_json::from_str(j) {
                    Ok(l) => st.local(l),
                    Err(e) => st.ui.note(false, e.to_string()),
                },
                _ => {}
            },
            Message::Binary(b) if b.first() == Some(&K_FILE) => if let Some(o) = st.out() { o.send(K_FILE, b[1..].to_vec()); },
            Message::Close(_) => break,
            _ => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    st.stop_syslog();
    st.disconnect();
}

/// (bağlantı denemesi numarası, etkin kuyruk)
type Mac = Arc<Mutex<(u32, Option<Outbox>)>>;
struct Sess { ui: Ui, mac: Mac, dl: Downloads, syslog: Option<Arc<Mutex<std::process::Child>>> }

impl Sess {
    fn out(&self) -> Option<Outbox> { self.mac.lock().unwrap().1.clone() }
    fn disconnect(&self) {
        let mut g = self.mac.lock().unwrap();
        g.0 += 1;
        if let Some(o) = g.1.take() { o.close(); }
    }
    fn stop_syslog(&mut self) { if let Some(c) = self.syslog.take() { let _ = c.lock().unwrap().kill(); } }

    fn local(&mut self, l: Local) {
        let ui = self.ui.clone();
        match l {
            Local::Save { config } => {
                if let Err(e) = std::fs::write(data_dir().join("config.json"), config.to_string()) { ui.note(false, format!("Ayar kaydedilemedi: {e}")); }
            }
            Local::Connect { code, addr } => {
                self.disconnect();
                let n = self.mac.lock().unwrap().0;
                let (mac, dl, rt) = (self.mac.clone(), self.dl.clone(), tokio::runtime::Handle::current());
                std::thread::spawn(move || {
                    let r = mac_loop(&rt, &addr, &code, n, &mac, &dl, &ui);
                    fail_downloads(&dl, &ui);
                    let mut g = mac.lock().unwrap();
                    if g.0 == n {
                        g.1 = None;
                        let (fatal, error) = match r { Err((f, e)) => (f, e), Ok(()) => (false, "Bağlantı koptu".into()) };
                        ui.local(json!({"t": "disconnected", "fatal": fatal, "error": error}));
                    }
                });
            }
            Local::Probe { code, addr } => {
                let rt = tokio::runtime::Handle::current();
                std::thread::spawn(move || { let ok = probe(&rt, &addr, &code); ui.local(json!({"t": "status", "code": code, "ok": ok})); });
            }
            Local::Disconnect => self.disconnect(),
            Local::Download { path } => self.download(path, Purpose::Save),
            Local::Install { path, bundle, udid } => {
                if bundle.starts_with('-') || udid.is_empty() { return ui.note(false, "Cihaz seçilmedi"); }
                ui.local(json!({"t": "stage", "stage": "transfer"}));
                self.download(path, Purpose::Install { udid, bundle });
            }
            Local::Syslog { udid, on, filter } => {
                self.stop_syslog();
                if !on { return; }
                match ios::syslog(&udid) {
                    Ok(mut c) => {
                        let o = c.stdout.take().unwrap();
                        let c = Arc::new(Mutex::new(c));
                        self.syslog = Some(c.clone());
                        std::thread::spawn(move || {
                            let (f, buf) = (filter.to_lowercase(), Arc::new(Mutex::new(Some(Vec::<String>::new()))));
                            let (b2, u2) = (buf.clone(), ui.clone());
                            // Cihaz saniyede binlerce satır yazabilir: toplu gönder, taşanı at.
                            let flush = std::thread::spawn(move || loop {
                                std::thread::sleep(Duration::from_millis(150));
                                match b2.lock().unwrap().as_mut() { Some(v) => if !v.is_empty() { u2.local(json!({"t": "log", "lines": std::mem::take(v)})); }, None => break }
                            });
                            for l in std::io::BufReader::new(o).split(b'\n').map_while(Result::ok) {
                                let l = String::from_utf8_lossy(&l).trim_end().to_string();
                                if !l.is_empty() && (f.is_empty() || l.to_lowercase().contains(&f)) {
                                    if let Some(v) = buf.lock().unwrap().as_mut() { if v.len() < 400 { v.push(l); } }
                                }
                            }
                            std::thread::sleep(Duration::from_millis(200));
                            *buf.lock().unwrap() = None;
                            let _ = flush.join();
                            let _ = c.lock().unwrap().wait();
                            ui.local(json!({"t": "syslog_end"}));
                        });
                    }
                    Err(e) => ui.note(false, e),
                }
            }
            Local::Screenshot { udid } => { std::thread::spawn(move || {
                ios::ensure_tunnel();
                let _ = ios::run(&["image", "auto", &format!("--basedir={}", data_dir().join("devimages").display())], &udid, |l| ui.log(l));
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let p = downloads().join(format!("ekran-{ts}.png"));
                match ios::run(&["screenshot", &format!("--output={}", p.display())], &udid, |l| ui.log(l)) {
                    Ok(()) => ui.note(true, format!("Kaydedildi: {}", p.display())),
                    Err(e) => ui.note(false, format!("Ekran görüntüsü alınamadı: {e}")),
                }
            }); }
            Local::Crashes { udid } => { std::thread::spawn(move || {
                let p = downloads().join("cokme-kayitlari");
                let _ = std::fs::create_dir_all(&p);
                match ios::run(&["crash", "cp", "*", &p.display().to_string()], &udid, |l| ui.log(l)) {
                    Ok(()) => ui.note(true, format!("Kaydedildi: {}", p.display())),
                    Err(e) => ui.note(false, format!("Çökme kayıtları alınamadı: {e}")),
                }
            }); }
            Local::CheckUpdate => check_update(&ui),
            Local::Update => { std::thread::spawn(move || match self_update() {
                Ok(_) => { ui.local(json!({"t": "restarting"})); std::thread::sleep(Duration::from_millis(700)); relaunch(&std::env::args().skip(1).filter(|a| a != "--after-update").collect::<Vec<_>>()); }
                Err(e) => ui.local(json!({"t": "latest", "error": e})),
            }); }
            Local::OpenDownloads => { let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(downloads()).spawn(); }
        }
    }

    fn download(&self, path: String, purpose: Purpose) {
        static ID: AtomicU32 = AtomicU32::new(1);
        let Some(o) = self.out() else { return self.ui.note(false, "Mac bağlı değil") };
        let id = ID.fetch_add(1, Ordering::SeqCst);
        self.dl.lock().unwrap().insert(id, Download { purpose, file: None, got: 0, size: 0, name: path.clone(), shown: Instant::now() });
        o.json(&ClientMsg::Get { id, path });
    }
}

fn check_update(ui: &Ui) {
    let ui = ui.clone();
    std::thread::spawn(move || ui.local(match proto::update::latest() {
        Ok(v) => json!({"t": "latest", "newer": proto::update::newer(&v, env!("CARGO_PKG_VERSION")), "version": v}),
        Err(e) => json!({"t": "latest", "error": e}),
    }));
}

fn fail(d: Download, ui: &Ui, e: String) {
    if let Some((f, p)) = d.file { drop(f); let _ = std::fs::remove_file(p); }
    if matches!(d.purpose, Purpose::Install { .. }) { ui.local(json!({"t": "stage", "stage": "failed", "error": e})); }
    ui.local(json!({"t": "progress", "name": d.name, "done": true}));
    ui.note(false, format!("{}: {e}", d.name));
}
fn fail_downloads(dl: &Downloads, ui: &Ui) { for (_, d) in dl.lock().unwrap().drain() { fail(d, ui, "bağlantı koptu".into()); } }

static EP: tokio::sync::OnceCell<iroh::Endpoint> = tokio::sync::OnceCell::const_new();
fn resolve(a: &str) -> Result<std::net::SocketAddr, String> {
    let full = if a.contains(':') { a.to_string() } else { format!("{a}:{PORT}") };
    full.to_socket_addrs().ok().and_then(|a| { let v: Vec<_> = a.collect(); v.iter().find(|x| x.is_ipv4()).or(v.first()).copied() }).ok_or(format!("Adres bulunamadı: {a}"))
}
fn probe(rt: &tokio::runtime::Handle, addr: &str, code: &str) -> bool {
    let Some(sec) = parse_code(code) else { return false };
    if let Some(a) = addr.trim().strip_prefix("tcp:") { return resolve(a).is_ok_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).is_ok()); }
    let hint = resolve(addr.trim()).ok();
    rt.block_on(async { match EP.get_or_try_init(p2p::client).await { Ok(ep) => p2p::reachable(ep, &sec, hint).await, Err(_) => false } })
}

/// Bağlantı bitene kadar döner. Hata: (yeniden denemek anlamsız mı, açıklama)
fn mac_loop(rt: &tokio::runtime::Handle, addr: &str, code: &str, n: u32, mac: &Mac, dl: &Downloads, ui: &Ui) -> Result<(), (bool, String)> {
    let sec = parse_code(code).ok_or((true, "Bağlantı kodu geçersiz: 25 harf ve rakamdan oluşmalı".to_string()))?;
    let addr = addr.trim();
    let (s, route) = if !addr.starts_with("tcp:") {
        let hint = if addr.is_empty() { None } else { Some(resolve(addr).map_err(|e| (false, e))?) };
        rt.block_on(async {
            let ep = EP.get_or_try_init(p2p::client).await.map_err(|e| (false, format!("Ağ açılamadı: {e}")))?;
            p2p::dial(ep, &sec, hint).await.map_err(|e| (false, format!("Mac bulunamadı. Kodu, Mac'in açık ve internete bağlı olduğunu kontrol edin. ({e})")))
        })?
    } else {
        let sa = resolve(&addr[4..]).map_err(|e| (false, e))?;
        (TcpStream::connect_timeout(&sa, Duration::from_secs(8)).map_err(|e| (false, format!("Mac'e ulaşılamadı: {e}")))?, p2p::Route::new(1.into()))
    };
    let (mut r, w) = secure(s, &sec.psk, true).map_err(|_| (false, "Mac bağlantıyı reddetti. Bağlantı kodunu kontrol edin.".to_string()))?;
    let o = Outbox::spawn(w);
    {
        let mut g = mac.lock().unwrap();
        if g.0 != n { o.close(); return Ok(()); }
        g.1 = Some(o.clone());
    }
    let name = std::env::var("COMPUTERNAME").or(std::env::var("HOSTNAME")).unwrap_or("Windows".into());
    o.json(&ClientMsg::Hello { name });
    ui.local(json!({"t": "connected"}));
    let (p, sent) = (o.clone(), Arc::new(Mutex::new(Instant::now())));
    let s2 = sent.clone();
    std::thread::spawn(move || while !p.closed() { *s2.lock().unwrap() = Instant::now(); p.json(&ClientMsg::Ping); std::thread::sleep(Duration::from_secs(3)); });
    while let Ok((k, d)) = r.recv() {
        match k {
            K_JSON => {
                let Ok(t) = String::from_utf8(d) else { continue };
                match serde_json::from_str(&t) {
                    Ok(AgentMsg::Pong) => ui.local(json!({"t": "rtt", "ms": sent.lock().unwrap().elapsed().as_millis() as u64, "route": route.load(Ordering::Relaxed)})),
                    Ok(AgentMsg::FileStart { id, name, size }) => {
                        let mut g = dl.lock().unwrap();
                        let Some(x) = g.get_mut(&id) else { continue };
                        let dir = if matches!(x.purpose, Purpose::Save) { downloads() } else { data_dir() };
                        match create_unique(&dir, &name) {
                            Ok(f) => { x.file = Some(f); x.size = size; x.name = name; }
                            Err(e) => { o.json(&ClientMsg::FileCancel { id }); let x = g.remove(&id).unwrap(); fail(x, ui, e.to_string()); }
                        }
                    }
                    Ok(AgentMsg::FileEnd { id, error }) => {
                        let Some(mut x) = dl.lock().unwrap().remove(&id) else { continue };
                        let error = error.or((x.got != x.size).then(|| "dosya eksik geldi".into()));
                        if let Some(e) = error { fail(x, ui, e); continue; }
                        let Some((f, path)) = x.file.take() else { fail(x, ui, "dosya açılamadı".into()); continue };
                        drop(f);
                        ui.local(json!({"t": "progress", "name": x.name, "done": true}));
                        match x.purpose {
                            Purpose::Save => ui.note(true, format!("İndirildi: {}", path.display())),
                            Purpose::Install { udid, bundle } => {
                                let u = ui.clone();
                                std::thread::spawn(move || {
                                    let r = ios::install(&udid, &path, &bundle, |s| u.local(json!({"t": "stage", "stage": s})), |l| u.log(l));
                                    let _ = std::fs::remove_file(&path);
                                    match r {
                                        Ok(()) => u.local(json!({"t": "stage", "stage": "running"})),
                                        Err(e) => u.local(json!({"t": "stage", "stage": "failed", "error": e})),
                                    }
                                });
                            }
                        }
                    }
                    _ => { let _ = ui.0.send(Message::Text(format!("R{t}").into())); }
                }
            }
            K_FILE => {
                let Some((id, b)) = split_id(&d) else { continue };
                let mut g = dl.lock().unwrap();
                let Some(x) = g.get_mut(&id) else { continue };
                let Some((f, _)) = x.file.as_mut() else { continue };
                if let Err(e) = f.write_all(b) {
                    o.json(&ClientMsg::FileCancel { id });
                    let x = g.remove(&id).unwrap();
                    fail(x, ui, e.to_string());
                    continue;
                }
                x.got += b.len() as u64;
                o.json(&ClientMsg::FileAck { id, bytes: x.got });
                if x.shown.elapsed() > Duration::from_millis(200) {
                    x.shown = Instant::now();
                    ui.local(json!({"t": "progress", "name": x.name, "got": x.got, "size": x.size}));
                }
            }
            _ => { let mut v = Vec::with_capacity(d.len() + 1); v.push(k); v.extend_from_slice(&d); let _ = ui.0.send(Message::Binary(v.into())); }
        }
    }
    o.close();
    Ok(())
}
