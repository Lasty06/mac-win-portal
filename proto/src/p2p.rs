//! Adres, port yönlendirme veya ek program gerektirmeyen bağlantı (iroh).
//! Bağlantı kodundan ajanın ağ kimliği türetilir; istemci Mac'i bu kimlikle bulur. İki uç önce
//! doğrudan bağlanmayı dener, olmazsa şifreli trafiği çözemeyen bir aktarma sunucusu kullanılır.
//! Üstte yine Noise çalışır (bkz. `secure`).
use crate::Secret;
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ALPN: &[u8] = b"macwinportal/2";
fn err(e: impl std::fmt::Display) -> io::Error { io::Error::other(e.to_string()) }

/// 0 bilinmiyor, 1 doğrudan, 2 aktarma sunucusu üzerinden
pub type Route = Arc<AtomicU8>;

/// `port`: yönlendirme yapılabilsin diye sabit UDP portu; 0 rastgele seçer.
pub async fn listen(s: &Secret, port: u16) -> io::Result<Endpoint> {
    Endpoint::builder(presets::N0).secret_key(SecretKey::from_bytes(&s.node)).alpns(vec![ALPN.to_vec()])
        .bind_addr((Ipv4Addr::UNSPECIFIED, port)).map_err(err)?.bind().await.map_err(err)
}

/// Gelen her bağlantıyı yerel bir TCP ucu olarak `on` işlevine verir.
pub async fn serve(ep: Endpoint, on: impl Fn(std::net::TcpStream, String) + Send + Sync + 'static) {
    let on = Arc::new(on);
    while let Some(inc) = ep.accept().await {
        let on = on.clone();
        tokio::spawn(async move {
            let r = tokio::time::timeout(Duration::from_secs(20), async {
                let c = inc.accept().map_err(err)?.await.map_err(err)?;
                let (tx, rx) = c.accept_bi().await.map_err(err)?;
                io::Result::Ok((c, tx, rx))
            }).await;
            if let Ok(Ok((c, tx, rx))) = r {
                let who = c.remote_id().to_string();
                if let Ok((s, _)) = bridge(c, tx, rx).await { on(s, who); }
            }
        });
    }
}

pub async fn client() -> io::Result<Endpoint> { Endpoint::bind(presets::N0).await.map_err(err) }

/// `hint`: Mac'in bilinen dış adresi. Keşif yine çalışır; adres yanlışsa bağlantı onsuz kurulur.
fn target(s: &Secret, hint: Option<SocketAddr>) -> EndpointAddr {
    let a = EndpointAddr::from(SecretKey::from_bytes(&s.node).public());
    match hint { Some(h) => a.with_ip_addr(h), None => a }
}
pub async fn dial(ep: &Endpoint, s: &Secret, hint: Option<SocketAddr>) -> io::Result<(std::net::TcpStream, Route)> {
    dial_addr(ep, target(s, hint)).await
}
/// Ajan çalışıyor ve ulaşılabiliyor mu? Oturum açmaz; Mac'in geçmişine yazılmaz.
pub async fn reachable(ep: &Endpoint, s: &Secret, hint: Option<SocketAddr>) -> bool {
    match tokio::time::timeout(Duration::from_secs(15), ep.connect(target(s, hint), ALPN)).await {
        Ok(Ok(c)) => { c.close(0u32.into(), b"durum"); true }
        _ => false,
    }
}
async fn dial_addr(ep: &Endpoint, a: EndpointAddr) -> io::Result<(std::net::TcpStream, Route)> {
    let c = tokio::time::timeout(Duration::from_secs(20), ep.connect(a, ALPN)).await.map_err(|_| err("zaman aşımı"))?.map_err(err)?;
    let (tx, rx) = c.open_bi().await.map_err(err)?;
    bridge(c, tx, rx).await
}

/// QUIC akışını, eşzamanlı (blocking) kodun kullandığı bir TCP soketine bağlar.
async fn bridge(c: Connection, mut tx: SendStream, mut rx: RecvStream) -> io::Result<(std::net::TcpStream, Route)> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let a = TcpStream::connect(l.local_addr()?).await?;
    let me: SocketAddr = a.local_addr()?;
    // Aynı bilgisayardaki başka bir program araya girmesin: yalnızca kendi ucumuzu kabul et.
    let b = loop { let (b, peer) = l.accept().await?; if peer == me { break b; } };
    b.set_nodelay(true)?;
    let (mut br, mut bw) = b.into_split();
    let route = Route::default();
    let r = route.clone();
    tokio::spawn(async move {
        let up = async { let mut buf = vec![0u8; 65536]; loop { match br.read(&mut buf).await { Ok(n) if n > 0 => if tx.write_all(&buf[..n]).await.is_err() { break }, _ => break } } };
        let down = async { let _ = tokio::io::copy(&mut rx, &mut bw).await; let _ = bw.shutdown().await; };
        let watch = async { loop {
            if let Some(relay) = c.paths().iter().find(|p| p.is_selected()).map(|p| p.is_relay()) { r.store(if relay { 2 } else { 1 }, Ordering::Relaxed); }
            tokio::time::sleep(Duration::from_secs(1)).await;
        } };
        tokio::select! { _ = up => {}, _ = down => {}, _ = watch => {} }
        c.close(0u32.into(), b"bitti");
    });
    let a = a.into_std()?;
    a.set_nonblocking(false)?;
    Ok((a, route))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_code, secure};
    #[tokio::test(flavor = "multi_thread")]
    async fn over_quic() {
        // Dış ağ gerekmez: aktarma ve keşif kapalı, yerel adresle.
        let s = parse_code(&crate::new_code()).unwrap();
        let a = Endpoint::builder(presets::Minimal).secret_key(SecretKey::from_bytes(&s.node)).alpns(vec![ALPN.to_vec()]).bind().await.unwrap();
        let port = a.bound_sockets().iter().find(|x| x.is_ipv4()).unwrap().port();
        let hint = Some(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let psk = s.psk;
        tokio::spawn(serve(a, move |t, _| { std::thread::spawn(move || {
            let (mut r, mut w) = secure(t, &psk, false).unwrap();
            while let Ok((k, d)) = r.recv() { w.send(k, &d).unwrap(); }
        }); }));
        let c = Endpoint::builder(presets::Minimal).bind().await.unwrap();
        // Keşif kapalıyken yalnızca elle verilen adresle bulunmalı; durum sorgusu oturum açmamalı.
        assert!(reachable(&c, &s, hint).await);
        assert!(!reachable(&c, &parse_code(&crate::new_code()).unwrap(), hint).await);
        let (t, route) = dial(&c, &s, hint).await.unwrap();
        let big = vec![7u8; 3_000_000];
        let b2 = big.clone();
        tokio::task::spawn_blocking(move || {
            let (mut r, mut w) = secure(t, &psk, true).unwrap();
            w.send(1, &b2).unwrap();
            assert_eq!(r.recv().unwrap(), (1, b2));
        }).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert_eq!(route.load(Ordering::Relaxed), 1);
    }
}
