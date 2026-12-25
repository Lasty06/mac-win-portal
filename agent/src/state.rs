//! Arayüzün gösterdiği durum: çevrimiçi mi, kim bağlı, geçmiş bağlantılar.
use proto::{AgentMsg, Outbox};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// Unix saniyesi
    pub start: u64,
    pub end: u64,
    /// Süren oturumun numarası; 0 ise bitmiş
    #[serde(skip)]
    pub live: u64,
}
pub struct State { pub online: bool, pub history: Vec<Entry>, conns: Vec<(u64, Outbox)>, next: u64, file: Option<PathBuf> }
static S: Mutex<State> = Mutex::new(State { online: false, history: Vec::new(), conns: Vec::new(), next: 1, file: None });

pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

impl State {
    fn save(&self) {
        let Some(f) = &self.file else { return };
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_vec(&self.history).unwrap()).is_ok() { let _ = std::fs::rename(tmp, f); }
    }
    /// Kısa kopmadan sonra dönen aynı bilgisayar yeni satır açmaz, son kaydı sürdürür.
    fn hello(&mut self, id: u64, name: &str, t: u64) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let name = if name.trim().is_empty() { "?".into() } else { name };
        if self.history.iter().any(|e| e.live == id) { return; }
        match self.history.first_mut() {
            Some(e) if e.live == 0 && e.name == name && t.saturating_sub(e.end) < 120 => e.live = id,
            _ => self.history.insert(0, Entry { name, start: t, end: t, live: id }),
        }
        self.history.truncate(50);
        self.save();
    }
    fn end(&mut self, id: u64, t: u64) {
        self.conns.retain(|c| c.0 != id);
        for e in self.history.iter_mut().filter(|e| e.live == id) { e.live = 0; e.end = t; }
        self.save();
    }
}

pub fn load(dir: &std::path::Path) {
    let f = dir.join("history.json");
    let mut s = S.lock().unwrap();
    s.history = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    s.file = Some(f);
}
static PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
pub fn set_port(p: u16) { PORT.store(p, std::sync::atomic::Ordering::Relaxed); }
/// Port yönlendirmesinin hedefi: yerel IP ve UDP portu
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn forward_target() -> Option<(std::net::IpAddr, u16)> {
    let p = PORT.load(std::sync::atomic::Ordering::Relaxed);
    if p == 0 { return None; }
    // UDP connect paket göndermez; yalnızca hangi ağ kartının kullanılacağını söyler.
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:53").ok()?;
    Some((s.local_addr().ok()?.ip(), p))
}
pub fn online() { S.lock().unwrap().online = true; }
pub fn begin(o: &Outbox) -> u64 {
    let mut s = S.lock().unwrap();
    let id = s.next;
    s.next += 1;
    s.conns.push((id, o.clone()));
    id
}
pub fn hello(id: u64, name: &str) { S.lock().unwrap().hello(id, name, now()); }
pub fn end(id: u64) { S.lock().unwrap().end(id, now()); }
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn snapshot() -> (bool, Vec<Entry>) { let s = S.lock().unwrap(); (s.online, s.history.clone()) }
/// Mac'in başındaki kişi uzaktakini çıkarır; istemci kendiliğinden geri bağlanmaz.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn kick() {
    let c: Vec<Outbox> = S.lock().unwrap().conns.iter().map(|c| c.1.clone()).collect();
    for o in &c { o.json(&AgentMsg::Bye); }
    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(500)); for o in c { o.close(); } });
}

/// Sürüm denetiminin sonucu
#[derive(Clone, Default)]
pub struct Upd { pub latest: Option<String>, pub busy: bool, pub error: Option<String> }
static U: Mutex<Upd> = Mutex::new(Upd { latest: None, busy: false, error: None });
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn upd() -> Upd { U.lock().unwrap().clone() }
/// Aynı anda tek işlem çalışır.
pub fn upd_run<T>(f: impl FnOnce() -> Result<T, String>, done: impl FnOnce(&T, &mut Upd)) -> Result<T, String> {
    { let mut u = U.lock().unwrap(); if u.busy { return Err("güncelleme zaten sürüyor".into()); } u.busy = true; u.error = None; }
    let r = f();
    let mut u = U.lock().unwrap();
    u.busy = false;
    match &r { Ok(v) => done(v, &mut u), Err(e) => u.error = Some(e.clone()) }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_merges_reconnects() {
        let mut s = State { online: false, history: vec![], conns: vec![], next: 1, file: None };
        s.hello(1, "EV-PC", 100); s.end(1, 200);
        s.hello(2, "EV-PC", 210); s.end(2, 300);
        assert_eq!((s.history.len(), s.history[0].start, s.history[0].end), (1, 100, 300));
        s.hello(3, "EV-PC", 1000); s.hello(4, "x\n", 1001);
        assert_eq!(s.history.len(), 3);
        assert_eq!(s.history[0].name, "x");
        s.end(3, 1100);
        assert_eq!((s.history[1].live, s.history[1].end, s.history[0].live), (0, 1100, 4));
    }
}
