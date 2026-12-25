//! Mac ajanı ile Windows istemcisinin ortak protokolü.
//! Güvenlik: Noise_NNpsk0. 125 bitlik rastgele bağlantı kodunu bilmeyen bağlanamaz.
pub mod p2p;
pub mod update;

use serde::{Deserialize, Serialize};
use snow::{Builder, StatelessTransportState};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const PORT: u16 = 47820;
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"macwinportal/2";
const CHUNK: usize = 60_000;
const MAX_MSG: usize = 32 << 20;

/// Mesaj türleri (ilk bayt). Kalanı mesajın gövdesi.
pub const K_JSON: u8 = 0;
/// [u32 sıra][u8 anahtar kare mi][Annex-B H.264]
pub const K_VIDEO: u8 = 1;
/// [u32 terminal][bayt]
pub const K_TERM: u8 = 2;
/// [u32 aktarım][bayt]
pub const K_FILE: u8 = 3;

/// Dosya gönderen taraf, onaylanmamış en çok bu kadar bayt bırakır; ekran akışı tıkanmasın.
pub const FILE_WINDOW: u64 = 1 << 20;
pub const FILE_CHUNK: usize = 32 << 10;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
    pub caps: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    Ping,
    /// Bağlanan bilgisayarın adı (Mac'teki geçmişte görünür)
    Hello { name: String },
    VideoStart { display: u32, max_w: u32, fps: u32, kbps: u32 },
    VideoStop,
    VideoAck { seq: u32 },
    /// Koordinatlar ekrana göre 0..1
    Move { x: f64, y: f64 },
    Button { x: f64, y: f64, button: u8, down: bool, clicks: i64, #[serde(default)] mods: Mods },
    Wheel { dx: f64, dy: f64, #[serde(default)] mods: Mods },
    Key { code: String, down: bool, #[serde(default)] text: Option<String>, #[serde(default)] mods: Mods },
    ReleaseAll,
    Clip { text: String },
    TermOpen { id: u32, cols: u16, rows: u16 },
    TermInput { id: u32, data: String },
    TermResize { id: u32, cols: u16, rows: u16 },
    TermClose { id: u32 },
    Ls { path: String },
    Get { id: u32, path: String },
    PutStart { id: u32, dir: String, name: String },
    PutEnd { id: u32 },
    FileAck { id: u32, bytes: u64 },
    FileCancel { id: u32 },
    Projects { path: String },
    Schemes { project: String },
    Build { project: String, scheme: String, config: String },
    BuildCancel,
    /// Mac ajanını son sürüme günceller
    Update,
    Power { action: String },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Display { pub id: u32, pub w: u32, pub h: u32, pub main: bool }
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Entry { pub name: String, pub dir: bool, pub size: u64 }

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum AgentMsg {
    Pong,
    /// Mac tarafı bağlantıyı bilerek kesti
    Bye,
    Info { #[serde(default)] version: String, host: String, os: String, displays: Vec<Display>, can_capture: bool, can_input: bool },
    VideoConfig { codec: String, w: u32, h: u32 },
    VideoStopped { error: String },
    Clip { text: String },
    TermExit { id: u32 },
    Ls { path: String, parent: Option<String>, entries: Vec<Entry> },
    FileStart { id: u32, name: String, size: u64 },
    FileEnd { id: u32, error: Option<String> },
    FileAck { id: u32, bytes: u64 },
    PutDone { id: u32, path: String, error: Option<String> },
    Projects { items: Vec<String> },
    Schemes { project: String, items: Vec<String>, error: Option<String> },
    BuildLog { line: String },
    BuildDone { ok: bool, ipa: String, bundle: String, error: Option<String> },
    Stats { cpu: f32, mem_used: u64, mem_total: u64, disk_free: u64, disk_total: u64, uptime: u64, kbps: u32 },
    /// Güncelleme bitti (ajan birazdan yeniden başlar) ya da başarısız oldu
    Updated { version: String, error: Option<String> },
    Error { msg: String },
}

pub fn random_hex() -> String {
    let mut k = [0u8; 32];
    getrandom::fill(&mut k).expect("rastgele sayı üretilemedi");
    k.iter().map(|b| format!("{b:02x}")).collect()
}

/// Bağlantı kodundan türetilen sırlar: ağ kimliği ve şifreleme anahtarı.
#[derive(Clone)]
pub struct Secret { pub node: [u8; 32], pub psk: [u8; 32] }

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// 25 karakterlik kod (125 bit), karışan harfler (I, L, O, U) olmadan: XXXXX-XXXXX-XXXXX-XXXXX-XXXXX
pub fn new_code() -> String {
    let mut k = [0u8; 25];
    getrandom::fill(&mut k).expect("rastgele sayı üretilemedi");
    let c: Vec<u8> = k.iter().map(|b| ALPHABET[(b & 31) as usize]).collect();
    c.chunks(5).map(|p| std::str::from_utf8(p).unwrap()).collect::<Vec<_>>().join("-")
}

/// Küçük harf, boşluk, eksik tire ve 0/O, 1/I/L karışıklığını hoş görür.
pub fn parse_code(s: &str) -> Option<Secret> {
    use sha2::{Digest, Sha256};
    let mut c = Vec::new();
    for ch in s.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let u = match ch { 'o' | 'O' => '0', 'i' | 'I' | 'l' | 'L' | 'ı' | 'İ' => '1', c => c.to_ascii_uppercase() };
        if !u.is_ascii() || !ALPHABET.contains(&(u as u8)) { return None; }
        c.push(u as u8);
    }
    if c.len() != 25 { return None; }
    let h = |l: &[u8]| -> [u8; 32] { Sha256::new().chain_update(l).chain_update(&c).finalize().into() };
    Some(Secret { node: h(b"macwinportal/2 node:"), psk: h(b"macwinportal/2 psk:") })
}

fn bad(e: impl std::fmt::Display) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, e.to_string()) }

fn read_rec(s: &mut TcpStream, buf: &mut Vec<u8>) -> io::Result<()> {
    let mut l = [0u8; 2];
    s.read_exact(&mut l)?;
    buf.resize(u16::from_be_bytes(l) as usize, 0);
    s.read_exact(buf)
}
fn write_rec(s: &mut TcpStream, d: &[u8]) -> io::Result<()> {
    let mut v = Vec::with_capacity(d.len() + 2);
    v.extend_from_slice(&(d.len() as u16).to_be_bytes());
    v.extend_from_slice(d);
    s.write_all(&v)
}

pub struct Reader { s: TcpStream, st: Arc<StatelessTransportState>, n: u64, rec: Vec<u8> }
pub struct Writer { s: TcpStream, st: Arc<StatelessTransportState>, n: u64 }

/// El sıkışmayı yapar; anahtar yanlışsa hata döner.
pub fn secure(mut s: TcpStream, key: &[u8; 32], initiator: bool) -> io::Result<(Reader, Writer)> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(8)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    let b = Builder::new(PATTERN.parse().map_err(bad)?).prologue(PROLOGUE).map_err(bad)?.psk(0, key).map_err(bad)?;
    let mut hs = if initiator { b.build_initiator() } else { b.build_responder() }.map_err(bad)?;
    let (mut out, mut rec, mut tmp) = (vec![0u8; 1024], Vec::new(), vec![0u8; 65535]);
    if initiator {
        let n = hs.write_message(&[], &mut out).map_err(bad)?;
        write_rec(&mut s, &out[..n])?;
        read_rec(&mut s, &mut rec)?;
        hs.read_message(&rec, &mut tmp).map_err(bad)?;
    } else {
        read_rec(&mut s, &mut rec)?;
        hs.read_message(&rec, &mut tmp).map_err(bad)?;
        let n = hs.write_message(&[], &mut out).map_err(bad)?;
        write_rec(&mut s, &out[..n])?;
    }
    let st = Arc::new(hs.into_stateless_transport_mode().map_err(bad)?);
    // Karşı taraf 5 saniyede bir ping atar; 25 saniye sessizlik kopmuş demektir.
    s.set_read_timeout(Some(Duration::from_secs(25)))?;
    Ok((Reader { s: s.try_clone()?, st: st.clone(), n: 0, rec: vec![] }, Writer { s, st, n: 0 }))
}

impl Reader {
    fn rec(&mut self, out: &mut Vec<u8>) -> io::Result<()> {
        read_rec(&mut self.s, &mut self.rec)?;
        let at = out.len();
        out.resize(at + self.rec.len(), 0);
        let n = self.st.read_message(self.n, &self.rec, &mut out[at..]).map_err(bad)?;
        self.n += 1;
        out.truncate(at + n);
        Ok(())
    }
    /// Bir mesaj okur: (tür, gövde)
    pub fn recv(&mut self) -> io::Result<(u8, Vec<u8>)> {
        let mut m = Vec::new();
        self.rec(&mut m)?;
        if m.len() < 5 { return Err(bad("kısa mesaj")); }
        let len = u32::from_be_bytes(m[..4].try_into().unwrap()) as usize;
        let kind = m[4];
        if len > MAX_MSG { return Err(bad("mesaj çok büyük")); }
        m.drain(..5);
        while m.len() < len { self.rec(&mut m)?; }
        if m.len() != len { return Err(bad("bozuk mesaj")); }
        Ok((kind, m))
    }
}

impl Writer {
    pub fn send(&mut self, kind: u8, data: &[u8]) -> io::Result<()> {
        let mut first = Vec::with_capacity(CHUNK.min(data.len()) + 5);
        first.extend_from_slice(&(data.len() as u32).to_be_bytes());
        first.push(kind);
        let cut = data.len().min(CHUNK);
        first.extend_from_slice(&data[..cut]);
        self.rec(&first)?;
        for c in data[cut..].chunks(CHUNK) { self.rec(c)?; }
        Ok(())
    }
    fn rec(&mut self, d: &[u8]) -> io::Result<()> {
        let mut out = vec![0u8; d.len() + 16];
        let n = self.st.write_message(self.n, d, &mut out).map_err(bad)?;
        self.n += 1;
        write_rec(&mut self.s, &out[..n])
    }
    pub fn shutdown(&self) { let _ = self.s.shutdown(std::net::Shutdown::Both); }
}

#[derive(Default)]
struct Queues { hi: VecDeque<(u8, Vec<u8>)>, bulk: VecDeque<(u8, Vec<u8>)>, closed: bool }

/// Öncelikli gönderim kuyruğu: ekran ve kontrol, dosya ve terminal verisinin önüne geçer.
#[derive(Clone, Default)]
pub struct Outbox(Arc<(Mutex<Queues>, Condvar)>);

impl Outbox {
    pub fn spawn(mut w: Writer) -> Outbox {
        let o = Outbox::default();
        let me = o.clone();
        std::thread::spawn(move || {
            while let Some((k, d)) = me.next() {
                if w.send(k, &d).is_err() { break; }
            }
            me.close();
            w.shutdown();
        });
        o
    }
    fn next(&self) -> Option<(u8, Vec<u8>)> {
        let (m, cv) = &*self.0;
        let mut q = m.lock().unwrap();
        loop {
            if q.closed { return None; }
            if let Some(x) = q.hi.pop_front() { return Some(x); }
            if let Some(x) = q.bulk.pop_front() { cv.notify_all(); return Some(x); }
            q = cv.wait(q).unwrap();
        }
    }
    pub fn send(&self, kind: u8, d: Vec<u8>) {
        let (m, cv) = &*self.0;
        let mut q = m.lock().unwrap();
        if !q.closed { q.hi.push_back((kind, d)); cv.notify_all(); }
    }
    pub fn json<T: Serialize>(&self, v: &T) { self.send(K_JSON, serde_json::to_vec(v).unwrap()); }
    /// Kuyruk doluysa bekler. Bağlantı kapandıysa false döner.
    pub fn bulk(&self, kind: u8, id: u32, d: &[u8]) -> bool {
        let (m, cv) = &*self.0;
        let mut q = m.lock().unwrap();
        while q.bulk.len() >= 8 && !q.closed { q = cv.wait(q).unwrap(); }
        if q.closed { return false; }
        q.bulk.push_back((kind, with_id(id, d)));
        cv.notify_all();
        true
    }
    /// Toplu verinin ardından gelmesi gereken kapanış mesajı (sıra korunur).
    pub fn bulk_json<T: Serialize>(&self, v: &T) {
        let (m, cv) = &*self.0;
        let mut q = m.lock().unwrap();
        if !q.closed { q.bulk.push_back((K_JSON, serde_json::to_vec(v).unwrap())); cv.notify_all(); }
    }
    pub fn close(&self) { self.0 .0.lock().unwrap().closed = true; self.0 .1.notify_all(); }
    pub fn closed(&self) -> bool { self.0 .0.lock().unwrap().closed }
}

pub fn with_id(id: u32, d: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(d.len() + 4);
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(d);
    v
}
pub fn split_id(d: &[u8]) -> Option<(u32, &[u8])> {
    Some((u32::from_be_bytes(d.get(..4)?.try_into().ok()?), &d[4..]))
}

/// Karşı taraftan gelen dosya adını güvenli tek bir ada indirger (dizin dışına çıkamaz).
pub fn safe_name(n: &str) -> String {
    let b = n.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = b.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() { "dosya".into() } else { s }
}

/// Var olan dosyanın üzerine yazmaz: "a.txt" doluysa "a (1).txt" açar.
pub fn create_unique(dir: &std::path::Path, name: &str) -> io::Result<(std::fs::File, std::path::PathBuf)> {
    let name = safe_name(name);
    let (stem, ext) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (name.as_str(), "") };
    for i in 0..10_000 {
        let p = dir.join(if i == 0 { name.clone() } else { format!("{stem} ({i}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return Ok((f, p)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(bad("uygun dosya adı bulunamadı"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn pair(a: [u8; 32], b: [u8; 32]) -> (io::Result<(Reader, Writer)>, io::Result<(Reader, Writer)>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || secure(l.accept().unwrap().0, &b, false));
        let c = secure(TcpStream::connect(addr).unwrap(), &a, true);
        (c, t.join().unwrap())
    }
    #[test]
    fn roundtrip_small_and_large() {
        let (c, s) = pair([7; 32], [7; 32]);
        let (_, mut w) = c.unwrap();
        let (mut r, _) = s.unwrap();
        let big: Vec<u8> = (0..500_000u32).map(|i| i as u8).collect();
        let b2 = big.clone();
        let t = std::thread::spawn(move || { w.send(0, b"").unwrap(); w.send(1, &b2).unwrap(); w.send(2, &b2[..CHUNK]).unwrap(); w });
        assert_eq!(r.recv().unwrap(), (0, vec![]));
        assert_eq!(r.recv().unwrap(), (1, big.clone()));
        assert_eq!(r.recv().unwrap(), (2, big[..CHUNK].to_vec()));
        drop(t.join().unwrap());
    }
    #[test]
    fn wrong_key_rejected() {
        let (c, s) = pair([7; 32], [8; 32]);
        assert!(c.is_err() && s.is_err());
    }
    #[test]
    fn names_and_keys() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("..\\a:b.txt"), "a_b.txt");
        assert_eq!(safe_name(".."), "dosya");
        let c = new_code();
        let a = parse_code(&c).unwrap();
        let b = parse_code(&format!(" {} ", c.to_lowercase().replace('-', "").replace('0', "o").replace('1', "l"))).unwrap();
        assert!(a.psk == b.psk && a.node == b.node && a.psk != a.node);
        assert!(parse_code("abc").is_none() && parse_code(&c.replace(&c[..1], "U")).is_none());
    }
}
