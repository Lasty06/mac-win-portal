//! Mac dışı sistemlerde geliştirme ve test için sahte platform: ffmpeg test görüntüsü yayınlar,
//! girdileri yalnızca günlüğe yazar.
use crate::video::Sink;
use proto::{Display, Mods};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub fn can_capture() -> bool { true }
pub fn can_input() -> bool { true }
pub fn ask_permissions() {}
pub fn displays() -> Vec<Display> {
    vec![Display { id: 1, w: 1280, h: 720, main: true }, Display { id: 2, w: 640, h: 360, main: false }]
}
pub struct Video(Arc<Sink>);
impl Drop for Video { fn drop(&mut self) { self.0.stop(); } }

pub fn start_video(display: u32, _max_w: u32, fps: u32, sink: Arc<Sink>) -> Result<Video, String> {
    let (w, h) = if display == 2 { (640, 360) } else { (1280, 720) };
    let mut c = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-re", "-f", "lavfi", "-i", &format!("testsrc2=size={w}x{h}:rate={fps}"),
            "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-profile:v", "baseline",
            "-pix_fmt", "yuv420p", "-x264-params", "aud=1:keyint=100000:scenecut=0", "-f", "h264", "-"])
        .stdout(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
    let s = sink.clone();
    std::thread::spawn(move || {
        let mut o = c.stdout.take().unwrap();
        let (mut buf, mut tmp, mut first) = (Vec::<u8>::new(), [0u8; 65536], true);
        const AUD: [u8; 5] = [0, 0, 0, 1, 9];
        'a: while let Ok(n) = o.read(&mut tmp) {
            if n == 0 { break; }
            buf.extend_from_slice(&tmp[..n]);
            while let Some(i) = buf.windows(5).skip(5).position(|x| x == AUD) {
                let f: Vec<u8> = buf.drain(..i + 5).collect();
                s.mark_dirty();
                if s.wait().is_none() { break 'a; }
                if first { s.config("avc1.42C01F".into(), w, h); }
                s.frame(first, &f);
                first = false;
            }
        }
        let _ = c.kill();
        let _ = c.wait();
    });
    Ok(Video(sink))
}

#[derive(Default)]
pub struct Input;
impl Input {
    pub fn set_display(&mut self, d: u32) { eprintln!("[sahte] ekran {d}"); }
    pub fn mv(&mut self, _x: f64, _y: f64) {}
    pub fn button(&mut self, x: f64, y: f64, b: u8, down: bool, clicks: i64, _m: &Mods) { eprintln!("[sahte] düğme {b} {down} x{clicks} {x:.2},{y:.2}"); }
    pub fn wheel(&mut self, dx: f64, dy: f64, _m: &Mods) { eprintln!("[sahte] tekerlek {dx} {dy}"); }
    pub fn key(&mut self, vk: u16, down: bool, text: Option<&str>, m: &Mods) {
        eprintln!("[sahte] tuş {vk:#x} {down} {text:?} cmd={} ctrl={} alt={} shift={}", m.cmd, m.ctrl, m.alt, m.shift);
    }
    pub fn release_all(&mut self) { eprintln!("[sahte] hepsini bırak"); }
}

static CLIP: Mutex<(isize, String)> = Mutex::new((0, String::new()));
pub fn clip_count() -> isize { CLIP.lock().unwrap().0 }
pub fn clip_get() -> Option<String> { Some(CLIP.lock().unwrap().1.clone()) }
pub fn clip_set(t: &str) { let mut c = CLIP.lock().unwrap(); c.0 += 1; c.1 = t.into(); eprintln!("[sahte] pano {t}"); }
