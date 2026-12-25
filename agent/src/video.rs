//! Akış denetimi: istemci her çözdüğü kareyi onaylar. Onay gecikirse yeni kare kodlanmaz,
//! böylece yavaş bağlantıda görüntü birikip geride kalmaz.
use proto::*;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const MAX_INFLIGHT: usize = 6;

struct St {
    inflight: VecDeque<(u32, Instant)>,
    seq: u32,
    min_lat: Duration,
    kbps: u32,
    max_kbps: u32,
    changed: Instant,
    dirty: bool,
    stop: bool,
}
pub struct Sink { out: Outbox, st: Mutex<St>, cv: Condvar }

impl Sink {
    pub fn new(out: Outbox, kbps: u32) -> Self {
        let kbps = kbps.clamp(300, 100_000);
        Sink {
            out,
            cv: Condvar::new(),
            st: Mutex::new(St {
                inflight: VecDeque::new(), seq: 0, min_lat: Duration::from_secs(9), kbps, max_kbps: kbps,
                changed: Instant::now(), dirty: false, stop: false,
            }),
        }
    }
    pub fn config(&self, codec: String, w: u32, h: u32) { self.out.json(&AgentMsg::VideoConfig { codec, w, h }); }
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn stopped(&self, error: String) { self.out.json(&AgentMsg::VideoStopped { error }); self.stop(); }
    pub fn frame(&self, key: bool, data: &[u8]) {
        let mut s = self.st.lock().unwrap();
        s.seq = s.seq.wrapping_add(1);
        let seq = s.seq;
        s.inflight.push_back((seq, Instant::now()));
        let mut v = Vec::with_capacity(data.len() + 5);
        v.extend_from_slice(&seq.to_be_bytes());
        v.push(key as u8);
        v.extend_from_slice(data);
        // Kilit altında gönder: kareler sıra numarasıyla aynı sırada çıkmalı.
        self.out.send(K_VIDEO, v);
    }
    pub fn ack(&self, seq: u32) {
        let mut s = self.st.lock().unwrap();
        let mut lat = None;
        while let Some(&(q, at)) = s.inflight.front() {
            if q > seq { break; }
            lat = Some(at.elapsed());
            s.inflight.pop_front();
        }
        if let Some(l) = lat {
            s.min_lat = s.min_lat.min(l);
            let extra = l - s.min_lat;
            if extra > Duration::from_millis(120) && s.changed.elapsed() > Duration::from_millis(400) {
                s.kbps = (s.kbps * 7 / 10).max(300);
                s.changed = Instant::now();
            } else if extra < Duration::from_millis(40) && s.kbps < s.max_kbps && s.changed.elapsed() > Duration::from_secs(2) {
                s.kbps = (s.kbps * 115 / 100).min(s.max_kbps);
                s.changed = Instant::now();
            }
        }
        self.cv.notify_all();
    }
    pub fn mark_dirty(&self) { self.st.lock().unwrap().dirty = true; self.cv.notify_all(); }
    /// Yeni görüntü var ve hat boş olana dek bekler. Durdurulduysa None, yoksa hedef kbps.
    pub fn wait(&self) -> Option<u32> {
        let mut s = self.st.lock().unwrap();
        loop {
            if s.stop { return None; }
            if s.dirty && s.inflight.len() < MAX_INFLIGHT { s.dirty = false; return Some(s.kbps); }
            s = self.cv.wait(s).unwrap();
        }
    }
    pub fn stop(&self) { self.st.lock().unwrap().stop = true; self.cv.notify_all(); }
    pub fn kbps(&self) -> u32 { self.st.lock().unwrap().kbps }
}

/// AVCC (4 bayt uzunluk önekli) NAL'leri Annex-B'ye çevirir.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn avcc_to_annexb(mut d: &[u8], out: &mut Vec<u8>) {
    while d.len() > 4 {
        let n = u32::from_be_bytes(d[..4].try_into().unwrap()) as usize;
        d = &d[4..];
        if n > d.len() { break; }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&d[..n]);
        d = &d[n..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annexb() {
        let mut o = vec![];
        avcc_to_annexb(&[0, 0, 0, 2, 9, 8, 0, 0, 0, 1, 7], &mut o);
        assert_eq!(o, [0, 0, 0, 1, 9, 8, 0, 0, 0, 1, 7]);
        avcc_to_annexb(&[0, 0, 0, 99, 1], &mut o); // bozuk uzunluk çökmemeli
    }
    #[test]
    fn backpressure() {
        let s = std::sync::Arc::new(Sink::new(Outbox::default(), 5000));
        for _ in 0..MAX_INFLIGHT { s.mark_dirty(); assert!(s.wait().is_some()); s.frame(false, &[]); }
        s.mark_dirty();
        let s2 = s.clone();
        let t = std::thread::spawn(move || s2.wait());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!t.is_finished());
        s.ack(1);
        assert!(t.join().unwrap().is_some());
        s.stop();
        assert!(s.wait().is_none());
    }
}
