//! Bu bilgisayara USB ile bağlı iPhone/iPad'ler: go-ios (ios.exe) sarmalayıcısı.
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static TUNNEL: Mutex<Option<Child>> = Mutex::new(None);

fn cmd(args: &[&str], udid: Option<&str>) -> Command {
    let exe = std::env::var_os("MACWINPORTAL_IOS").map(PathBuf::from).unwrap_or_else(|| {
        let n = if cfg!(windows) { "ios.exe" } else { "ios" };
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(n))).filter(|p| p.exists()).unwrap_or(n.into())
    });
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).current_dir(crate::data_dir());
    if let Some(u) = udid { c.arg(format!("--udid={u}")); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); } // konsol penceresi açma
    c
}

/// Çıktıyı satır satır iletir; başarısızsa son hata satırını döner.
pub fn run(args: &[&str], udid: &str, mut line: impl FnMut(String)) -> Result<(), String> {
    let (r, w) = std::io::pipe().map_err(|e| e.to_string())?;
    let mut c = cmd(args, Some(udid));
    c.stdout(w.try_clone().map_err(|e| e.to_string())?).stderr(w);
    let mut ch = c.spawn().map_err(|e| format!("ios.exe çalıştırılamadı: {e}"))?;
    drop(c);
    let mut last = String::new();
    for l in BufReader::new(r).split(b'\n').map_while(Result::ok) {
        let l = pretty(&String::from_utf8_lossy(&l));
        if !l.is_empty() { last = l.clone(); line(l); }
    }
    let st = ch.wait().map_err(|e| e.to_string())?;
    if st.success() { Ok(()) } else { Err(if last.is_empty() { st.to_string() } else { last }) }
}

/// go-ios JSON günlük satırını okunur hale getirir.
fn pretty(l: &str) -> String {
    let l = l.trim();
    let Ok(serde_json::Value::Object(o)) = serde_json::from_str(l) else { return l.into() };
    let Some(m) = o.get("msg").and_then(|m| m.as_str()) else { return l.into() };
    match o.get("err").or(o.get("error")) {
        Some(e) => format!("{m}: {}", e.as_str().map(String::from).unwrap_or(e.to_string())),
        None => m.into(),
    }
}

pub fn devices() -> Result<serde_json::Value, String> {
    let mut ch = cmd(&["list", "--details"], None).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ios.exe çalıştırılamadı: {e}"))?;
    let (mut o, mut e) = (ch.stdout.take().unwrap(), ch.stderr.take().unwrap());
    let to = std::thread::spawn(move || { let mut s = vec![]; let _ = o.read_to_end(&mut s); s });
    let te = std::thread::spawn(move || { let mut s = vec![]; let _ = e.read_to_end(&mut s); s });
    let t0 = Instant::now();
    let ok = loop {
        match ch.try_wait() {
            Ok(Some(s)) => break s.success(),
            _ if t0.elapsed() > Duration::from_secs(12) => { let _ = ch.kill(); let _ = ch.wait(); return Err("cihaz listesi zaman aşımı".into()); }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let (o, e) = (to.join().unwrap_or_default(), te.join().unwrap_or_default());
    if !ok { return Err(String::from_utf8_lossy(&e).lines().last().map(pretty).unwrap_or("cihazlar okunamadı".into())); }
    let v = String::from_utf8_lossy(&o).lines().rev().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
    Ok(v.map(|v| v["deviceList"].clone()).filter(|v| v.is_array()).unwrap_or(serde_json::json!([])))
}

/// iOS 17+ geliştirici servisleri için tünel. Kullanıcı kipinde çalışır, yönetici izni istemez.
pub fn ensure_tunnel() {
    let mut t = TUNNEL.lock().unwrap();
    if let Some(c) = t.as_mut() { if matches!(c.try_wait(), Ok(None)) { return; } }
    *t = cmd(&["tunnel", "start", "--userspace"], None).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    std::thread::sleep(Duration::from_secs(3));
}
pub fn stop_tunnel() { if let Some(mut c) = TUNNEL.lock().unwrap().take() { let _ = c.kill(); let _ = c.wait(); } }

pub fn syslog(udid: &str) -> Result<Child, String> {
    cmd(&["syslog", "--nojson"], Some(udid)).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())
}

/// Kur, geliştirici imajını bağla, başlat.
pub fn install(udid: &str, ipa: &std::path::Path, bundle: &str, stage: impl Fn(&str), line: impl Fn(String)) -> Result<(), String> {
    stage("install");
    run(&["install", &format!("--path={}", ipa.display())], udid, &line).map_err(|e| format!("Kurulum başarısız: {e}"))?;
    stage("launch");
    ensure_tunnel();
    // İmaj zaten bağlı olabilir; hata tek başına başlatmayı engellemez.
    let img = run(&["image", "auto", &format!("--basedir={}", crate::data_dir().join("devimages").display())], udid, &line);
    run(&["launch", bundle, "--kill-existing"], udid, &line).map_err(|e| {
        format!("Kuruldu ama başlatılamadı: {e}{}", img.err().map(|i| format!(" (geliştirici imajı: {i})")).unwrap_or_default())
    })
}
