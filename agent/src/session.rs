use crate::{keys, platform, state, video::Sink, xcode};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use proto::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

struct Term { master: Box<dyn MasterPty + Send>, input: std::sync::mpsc::Sender<Vec<u8>>, kill: Box<dyn ChildKiller + Send + Sync> }
/// Gönderilen dosyanın onay penceresi
#[derive(Default)]
struct Window { acked: Mutex<(u64, bool)>, cv: Condvar }
struct Upload { file: File, path: PathBuf, got: u64, error: Option<String> }

struct Session {
    id: u64,
    out: Outbox,
    input: platform::Input,
    video: Option<(platform::Video, Arc<Sink>)>,
    cur: Arc<Mutex<Option<Arc<Sink>>>>,
    terms: Arc<Mutex<HashMap<u32, Term>>>,
    sends: Arc<Mutex<HashMap<u32, Arc<Window>>>>,
    uploads: HashMap<u32, Upload>,
    build: xcode::Running,
}

fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or("/".into()) }
fn expand(p: &str) -> PathBuf {
    if p.is_empty() || p == "~" { return home(); }
    match p.strip_prefix("~/") { Some(r) => home().join(r), None => PathBuf::from(p) }
}

pub fn run(mut r: Reader, w: Writer) {
    let out = Outbox::spawn(w);
    let id = state::begin(&out);
    let mut s = Session {
        id, out: out.clone(), input: Default::default(), video: None, cur: Default::default(), terms: Default::default(),
        sends: Default::default(), uploads: HashMap::new(), build: Default::default(),
    };
    out.json(&AgentMsg::Info {
        version: env!("CARGO_PKG_VERSION").into(),
        host: sysinfo::System::host_name().unwrap_or_default(),
        os: sysinfo::System::long_os_version().unwrap_or_default(),
        displays: platform::displays(), can_capture: platform::can_capture(), can_input: platform::can_input(),
    });
    let (o, cur) = (out.clone(), s.cur.clone());
    std::thread::spawn(move || stats(o, cur));
    let o = out.clone();
    std::thread::spawn(move || {
        let mut last = platform::clip_count();
        while !o.closed() {
            std::thread::sleep(Duration::from_millis(400));
            let n = platform::clip_count();
            if n != last {
                last = n;
                if let Some(text) = platform::clip_get().filter(|t| t.len() < 4 << 20) { o.json(&AgentMsg::Clip { text }); }
            }
        }
    });
    while let Ok((kind, d)) = r.recv() {
        match kind {
            K_JSON => match serde_json::from_slice(&d) {
                Ok(m) => s.handle(m),
                Err(e) => out.json(&AgentMsg::Error { msg: format!("anlaşılamayan komut: {e}") }),
            },
            K_FILE => if let Some((id, b)) = split_id(&d) { s.chunk(id, b) },
            _ => {}
        }
    }
    state::end(id);
    s.input.release_all();
    s.video = None;
    out.close();
    for (_, mut t) in s.terms.lock().unwrap().drain() { let _ = t.kill.kill(); }
    for (_, w) in s.sends.lock().unwrap().drain() { w.acked.lock().unwrap().1 = true; w.cv.notify_all(); }
    for (_, u) in s.uploads.drain() { drop(u.file); let _ = std::fs::remove_file(u.path); }
    if let Some(c) = s.build.lock().unwrap().as_mut() { let _ = c.kill(); };
}

fn stats(out: Outbox, cur: Arc<Mutex<Option<Arc<Sink>>>>) {
    let mut sys = sysinfo::System::new();
    while !out.closed() {
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = sysinfo::Disks::new_with_refreshed_list();
        let root = disks.iter().find(|d| d.mount_point() == std::path::Path::new("/System/Volumes/Data"))
            .or(disks.iter().find(|d| d.mount_point() == std::path::Path::new("/")));
        out.json(&AgentMsg::Stats {
            cpu: sys.global_cpu_usage(), mem_used: sys.used_memory(), mem_total: sys.total_memory(),
            disk_free: root.map_or(0, |d| d.available_space()), disk_total: root.map_or(0, |d| d.total_space()),
            uptime: sysinfo::System::uptime(), kbps: cur.lock().unwrap().as_ref().map_or(0, |s| s.kbps()),
        });
        std::thread::sleep(Duration::from_secs(2));
    }
}

impl Session {
    fn handle(&mut self, m: ClientMsg) {
        use ClientMsg::*;
        match m {
            Ping => self.out.json(&AgentMsg::Pong),
            Hello { name } => state::hello(self.id, &name),
            VideoStart { display, max_w, fps, kbps } => {
                self.video = None;
                let sink = Arc::new(Sink::new(self.out.clone(), kbps));
                self.input.set_display(display);
                match platform::start_video(display, max_w, fps, sink.clone()) {
                    Ok(v) => { *self.cur.lock().unwrap() = Some(sink.clone()); self.video = Some((v, sink)); }
                    Err(error) => self.out.json(&AgentMsg::VideoStopped { error }),
                }
            }
            VideoStop => { self.video = None; *self.cur.lock().unwrap() = None; }
            VideoAck { seq } => if let Some((_, s)) = &self.video { s.ack(seq) },
            Move { x, y } => self.input.mv(x, y),
            Button { x, y, button, down, clicks, mods } => self.input.button(x, y, button, down, clicks, &mods),
            Wheel { dx, dy, mods } => self.input.wheel(dx, dy, &mods),
            Key { code, down, text, mods } => if let Some(vk) = keys::vk(&code) { self.input.key(vk, down, text.as_deref(), &mods) },
            ReleaseAll => self.input.release_all(),
            Clip { text } => platform::clip_set(&text),
            TermOpen { id, cols, rows } => if let Err(e) = self.term(id, cols, rows) {
                self.out.json(&AgentMsg::Error { msg: format!("terminal: {e}") });
                self.out.json(&AgentMsg::TermExit { id });
            },
            TermInput { id, data } => if let Some(t) = self.terms.lock().unwrap().get(&id) { let _ = t.input.send(data.into_bytes()); },
            TermResize { id, cols, rows } => if let Some(t) = self.terms.lock().unwrap().get(&id) {
                let _ = t.master.resize(PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 });
            },
            TermClose { id } => if let Some(mut t) = self.terms.lock().unwrap().remove(&id) { let _ = t.kill.kill(); },
            Ls { path } => self.ls(&path),
            Get { id, path } => self.get(id, expand(&path)),
            PutStart { id, dir, name } => {
                let d = if dir.is_empty() { home().join("Downloads") } else { expand(&dir) };
                match create_unique(&d, &name) {
                    Ok((file, path)) => { self.uploads.insert(id, Upload { file, path, got: 0, error: None }); }
                    Err(e) => self.out.json(&AgentMsg::PutDone { id, path: d.to_string_lossy().into(), error: Some(e.to_string()) }),
                }
            }
            PutEnd { id } => if let Some(u) = self.uploads.remove(&id) {
                if u.error.is_some() { let _ = std::fs::remove_file(&u.path); }
                self.out.json(&AgentMsg::PutDone { id, path: u.path.to_string_lossy().into(), error: u.error });
            },
            FileAck { id, bytes } => if let Some(w) = self.sends.lock().unwrap().get(&id) { w.acked.lock().unwrap().0 = bytes; w.cv.notify_all(); },
            FileCancel { id } => {
                if let Some(w) = self.sends.lock().unwrap().get(&id) { w.acked.lock().unwrap().1 = true; w.cv.notify_all(); }
                if let Some(u) = self.uploads.remove(&id) { drop(u.file); let _ = std::fs::remove_file(u.path); }
            }
            Projects { path } => {
                let o = self.out.clone();
                std::thread::spawn(move || o.json(&AgentMsg::Projects { items: xcode::find(&expand(&path)) }));
            }
            Schemes { project } => {
                let o = self.out.clone();
                std::thread::spawn(move || {
                    let (items, error) = match xcode::schemes(&project) { Ok(v) => (v, None), Err(e) => (vec![], Some(e)) };
                    o.json(&AgentMsg::Schemes { project, items, error });
                });
            }
            Build { project, scheme, config } => {
                let (o, r) = (self.out.clone(), self.build.clone());
                std::thread::spawn(move || {
                    let m = match xcode::build(&o, &r, &project, &scheme, &config) {
                        Ok((ipa, bundle)) => AgentMsg::BuildDone { ok: true, ipa, bundle, error: None },
                        Err(e) => AgentMsg::BuildDone { ok: false, ipa: "".into(), bundle: "".into(), error: Some(e) },
                    };
                    o.json(&m);
                });
            }
            BuildCancel => if let Some(c) = self.build.lock().unwrap().as_mut() { let _ = c.kill(); },
            Update => {
                let o = self.out.clone();
                std::thread::spawn(move || {
                    let r = crate::update();
                    let ok = r.is_ok();
                    o.json(&match r {
                        Ok(version) => AgentMsg::Updated { version, error: None },
                        Err(e) => AgentMsg::Updated { version: "".into(), error: Some(e) },
                    });
                    if ok { std::thread::sleep(Duration::from_secs(1)); crate::restart(); }
                });
            }
            Power { action } => self.power(&action),
        }
    }

    fn power(&self, action: &str) {
        let osa = |v: &str| vec!["osascript".to_string(), "-e".into(), format!("tell application \"System Events\" to {v}")];
        let cmd = match action {
            "restart" => osa("restart"),
            "shutdown" => osa("shut down"),
            "lock" => osa("keystroke \"q\" using {control down, command down}"),
            "display_off" => vec!["pmset".into(), "displaysleepnow".into()],
            "simulator" => vec!["open".into(), "-a".into(), "Simulator".into()],
            "xcode" => vec!["open".into(), "-a".into(), "Xcode".into()],
            _ => return,
        };
        let o = self.out.clone();
        std::thread::spawn(move || {
            let msg = match std::process::Command::new(&cmd[0]).args(&cmd[1..]).output() {
                Ok(r) if r.status.success() => return,
                Ok(r) => String::from_utf8_lossy(&r.stderr).trim().to_string(),
                Err(e) => format!("{}: {e}", cmd[0]),
            };
            o.json(&AgentMsg::Error { msg });
        });
    }

    fn term(&mut self, id: u32, cols: u16, rows: u16) -> Result<(), Box<dyn std::error::Error>> {
        let pair = native_pty_system().openpty(PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 })?;
        let shell = std::env::var("SHELL").unwrap_or(if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/bash" }.into());
        let mut c = CommandBuilder::new(shell);
        c.arg("-l");
        c.cwd(home());
        c.env("TERM", "xterm-256color");
        c.env("LANG", "en_US.UTF-8");
        let mut child = pair.slave.spawn_command(c)?;
        drop(pair.slave);
        let (mut rd, mut wr) = (pair.master.try_clone_reader()?, pair.master.take_writer()?);
        // Yazma ayrı iş parçacığında: dolu bir PTY tüm oturumu kilitlemesin.
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || for d in rx { if wr.write_all(&d).is_err() { break; } });
        self.terms.lock().unwrap().insert(id, Term { master: pair.master, input: tx, kill: child.clone_killer() });
        let (out, terms) = (self.out.clone(), self.terms.clone());
        std::thread::spawn(move || {
            let mut b = [0u8; 16384];
            while let Ok(n) = rd.read(&mut b) {
                if n == 0 || !out.bulk(K_TERM, id, &b[..n]) { break; }
            }
            let _ = child.wait();
            terms.lock().unwrap().remove(&id);
            out.bulk_json(&AgentMsg::TermExit { id });
        });
        Ok(())
    }

    fn ls(&self, path: &str) {
        let p = expand(path);
        let p = p.canonicalize().unwrap_or(p);
        match std::fs::read_dir(&p) {
            Ok(rd) => {
                let mut entries: Vec<Entry> = rd.flatten().filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') { return None; }
                    let m = std::fs::metadata(e.path()).ok()?;
                    Some(Entry { name, dir: m.is_dir(), size: m.len() })
                }).collect();
                entries.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
                self.out.json(&AgentMsg::Ls { path: p.to_string_lossy().into(), parent: p.parent().map(|x| x.to_string_lossy().into()), entries });
            }
            Err(e) => self.out.json(&AgentMsg::Error { msg: format!("{}: {e}", p.display()) }),
        }
    }

    fn get(&self, id: u32, path: PathBuf) {
        let w = Arc::new(Window::default());
        self.sends.lock().unwrap().insert(id, w.clone());
        let (out, sends) = (self.out.clone(), self.sends.clone());
        std::thread::spawn(move || {
            let r = (|| -> std::io::Result<()> {
                let mut f = File::open(&path)?;
                let md = f.metadata()?;
                if !md.is_file() { return Err(std::io::Error::other("yalnızca dosya indirilebilir (klasörü önce zip yapın)")); }
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                out.json(&AgentMsg::FileStart { id, name, size: md.len() });
                let (mut b, mut sent) = (vec![0u8; FILE_CHUNK], 0u64);
                loop {
                    let n = f.read(&mut b)?;
                    if n == 0 { return Ok(()); }
                    let mut a = w.acked.lock().unwrap();
                    while !a.1 && sent.saturating_sub(a.0) >= FILE_WINDOW { a = w.cv.wait(a).unwrap(); }
                    if a.1 { return Err(std::io::Error::other("iptal edildi")); }
                    drop(a);
                    if !out.bulk(K_FILE, id, &b[..n]) { return Err(std::io::Error::other("bağlantı koptu")); }
                    sent += n as u64;
                }
            })();
            sends.lock().unwrap().remove(&id);
            out.bulk_json(&AgentMsg::FileEnd { id, error: r.err().map(|e| e.to_string()) });
        });
    }

    fn chunk(&mut self, id: u32, b: &[u8]) {
        if let Some(u) = self.uploads.get_mut(&id) {
            if u.error.is_none() { if let Err(e) = u.file.write_all(b) { u.error = Some(e.to_string()); } }
            u.got += b.len() as u64;
            self.out.json(&AgentMsg::FileAck { id, bytes: u.got });
        }
    }
}
