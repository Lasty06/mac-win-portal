//! Çalışan bir ajanı dener: probe <bağlantı kodu> [tcp:adres:port | dış adres:port]
use proto::*;
use std::time::{Duration, Instant};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let sec = parse_code(&a[1]).expect("kod");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (s, route) = match a.get(2).and_then(|x| x.strip_prefix("tcp:")) {
        Some(addr) => (std::net::TcpStream::connect(addr).expect("bağlanamadı"), Default::default()),
        None => rt.block_on(async { let ep = p2p::client().await.unwrap(); { let h = a.get(2).map(|x| x.parse().expect("adres")); assert!(p2p::reachable(&ep, &sec, h).await, "durum sorgusu"); println!("durum: aktif"); p2p::dial(&ep, &sec, h).await }.map(|r| { std::mem::forget(ep); r }) }).expect("internetten bağlanamadı"),
    };
    let (mut r, w) = secure(s, &sec.psk, true).expect("el sıkışma");
    let o = Outbox::spawn(w);
    let (t, mut frames, mut bytes, mut term, mut asked) = (Instant::now(), 0, 0, String::new(), false);
    o.json(&ClientMsg::TermOpen { id: 1, cols: 80, rows: 24 });
    o.json(&ClientMsg::TermInput { id: 1, data: "echo prob-$((40+2))\n".into() });
    while t.elapsed() < Duration::from_secs(12) {
        o.json(&ClientMsg::Ping);
        let (k, d) = r.recv().expect("ajan bağlantıyı kapattı");
        match k {
            K_VIDEO => { frames += 1; bytes += d.len(); o.json(&ClientMsg::VideoAck { seq: split_id(&d).unwrap().0 }); }
            K_TERM => term += &String::from_utf8_lossy(&d[4..]),
            K_JSON => match serde_json::from_slice::<AgentMsg>(&d).expect("mesaj") {
                AgentMsg::Pong => std::thread::sleep(Duration::from_millis(5)),
                AgentMsg::Info { displays, os, can_capture, can_input, .. } => {
                    println!("{os} yakalama={can_capture} girdi={can_input} {displays:?}");
                    if !asked { asked = true; o.json(&ClientMsg::VideoStart { display: displays.first().map_or(0, |d| d.id), max_w: 1280, fps: 30, kbps: 5000 }); }
                    o.json(&ClientMsg::Move { x: 0.5, y: 0.5 });
                    o.json(&ClientMsg::Clip { text: "ğüş".into() });
                }
                m => println!("{m:?}"),
            },
            _ => {}
        }
    }
    println!("kare={frames} bayt={bytes} yol={route:?} (1 doğrudan, 2 aktarma)");
    assert!(term.contains("prob-42"), "terminal yanıt vermedi: {term}");
}
