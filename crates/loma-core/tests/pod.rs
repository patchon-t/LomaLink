//! ทดสอบหลายเครื่องผ่าน TCP จริงบน loopback

use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use loma_core::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc::UnboundedReceiver, watch},
    time::{sleep, timeout},
};

const WAIT: Duration = Duration::from_secs(8);
/// นานพอให้ข้อความที่ไม่ควรมามีโอกาสมาถึง
const QUIET: Duration = Duration::from_millis(400);

struct Device {
    node: Node,
    events: UnboundedReceiver<NodeEvent>,
}

fn timings() -> Timings {
    Timings {
        handshake: Duration::from_secs(1),
        ping: Duration::from_millis(100),
        dead_after: Duration::from_millis(500),
        retry_min: Duration::from_millis(50),
        retry_max: Duration::from_millis(200),
        invite_ttl: Duration::from_secs(60),
    }
}

async fn device_with(ip: &str, identity: Identity, pod: Pod, timings: Timings, discovery: bool) -> Device {
    let listen = format!("{ip}:0").parse().unwrap();
    let config = Config { identity, name: format!("เครื่อง {ip}"), pod, listen, discovery, timings };
    let (node, events) = Node::start(config).await.unwrap();
    Device { node, events }
}

async fn device(ip: &str) -> Device {
    device_with(ip, Identity::generate().unwrap(), Pod::default(), timings(), false).await
}

impl Device {
    async fn wait<T>(&mut self, mut pick: impl FnMut(NodeEvent) -> Option<T>) -> T {
        timeout(WAIT, async {
            loop {
                if let Some(found) = pick(self.events.recv().await.expect("node stopped")) {
                    return found;
                }
            }
        })
        .await
        .expect("event did not arrive")
    }

    async fn clipboard(&mut self) -> String {
        self.wait(|e| match e {
            NodeEvent::Clipboard { text, .. } => Some(text.0),
            _ => None,
        })
        .await
    }

    async fn until(&mut self, wanted: NodeEvent) {
        self.wait(|e| (e == wanted).then_some(())).await
    }

    async fn no_clipboard(&mut self) {
        let until = tokio::time::Instant::now() + QUIET;
        while let Ok(event) = tokio::time::timeout_at(until, self.events.recv()).await {
            assert!(!matches!(event, Some(NodeEvent::Clipboard { .. })), "unexpected clipboard");
        }
    }

    fn copy(&self, text: &str) {
        assert_eq!(self.node.copied(text.into(), false), CopyOutcome::Shared);
    }
}

async fn pair() -> (Device, Device) {
    let (mut a, mut b) = (device("127.0.0.1").await, device("127.0.0.1").await);
    let invite = Invite::decode(&a.node.invite().unwrap().encode()).unwrap();
    assert_eq!(b.node.join(&invite).await.unwrap(), a.node.id());
    a.until(NodeEvent::Paired(b.node.id())).await;
    a.until(NodeEvent::Connected(b.node.id())).await;
    b.until(NodeEvent::Connected(a.node.id())).await;
    (a, b)
}

#[tokio::test]
async fn text_flows_both_ways_quickly() {
    let (mut a, mut b) = pair().await;
    for text in ["สวัสดีครับ ก๊อปแล้ววาง", "🐬👨‍👩‍👧🇹🇭", "line 1\r\nline 2\ttab\0nul"]
    {
        let start = Instant::now();
        a.copy(text);
        assert_eq!(b.clipboard().await, text);
        let reply = format!("{text} ตอบ");
        b.copy(&reply);
        assert_eq!(a.clipboard().await, reply);
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}

#[tokio::test]
async fn largest_text_arrives_intact() {
    let (a, mut b) = pair().await;
    let text: String = "ก".repeat(MAX_TEXT_BYTES / 3);
    a.copy(&text);
    assert!(b.clipboard().await == text);
}

#[tokio::test]
async fn private_text_and_echoes_are_not_sent() {
    let (mut a, mut b) = pair().await;
    assert_eq!(a.node.copied("รหัสผ่าน".into(), true), CopyOutcome::Sensitive);
    b.no_clipboard().await;
    a.copy("ปกติ");
    let got = b.clipboard().await;
    assert_eq!(b.node.copied(got, false), CopyOutcome::Duplicate);
    a.no_clipboard().await;
}

#[tokio::test]
async fn unpaired_device_cannot_connect() {
    let mut a = device("127.0.0.1").await;
    let stranger = Identity::generate().unwrap();
    // คนแปลกหน้ารู้กุญแจสาธารณะและที่อยู่ของ a และอ้างว่าเคยจับคู่แล้ว
    let mut helper = device_with("127.0.0.1", stranger.clone(), Pod::default(), timings(), false).await;
    let _ = helper.node.join(&a.node.invite().unwrap()).await.unwrap();
    let pod = helper.node.pod();
    a.until(NodeEvent::Connected(stranger.id())).await;
    assert!(a.node.remove_peer(stranger.id()));
    helper.until(NodeEvent::Disconnected(a.node.id())).await;
    assert!(helper.node.pod().peers().is_empty(), "removal should reach the other device");
    drop(helper);

    let mut stranger = device_with("127.0.0.1", stranger, pod, timings(), false).await;
    a.copy("ห้ามเห็น");
    stranger.no_clipboard().await;
    assert!(stranger.node.connected().is_empty() && a.node.connected().is_empty());
}

#[tokio::test]
async fn invite_is_single_use_and_replaceable() {
    let a = device("127.0.0.1").await;
    let (b, c) = (device("127.0.0.1").await, device("127.0.0.1").await);
    let old = a.node.invite().unwrap();
    let current = a.node.invite().unwrap();
    assert!(b.node.join(&old).await.is_err(), "replaced invite");
    b.node.join(&current).await.unwrap();
    assert!(c.node.join(&current).await.is_err(), "used invite");
    let cancelled = a.node.invite().unwrap();
    a.node.cancel_invite();
    assert!(c.node.join(&cancelled).await.is_err(), "cancelled invite");
    assert_eq!(a.node.pod().peers().len(), 1);
    assert!(c.node.pod().peers().is_empty());
}

#[tokio::test]
async fn invite_expires() {
    let short = Timings { invite_ttl: Duration::from_millis(50), ..timings() };
    let a = device_with("127.0.0.1", Identity::generate().unwrap(), Pod::default(), short, false).await;
    let b = device("127.0.0.1").await;
    let invite = a.node.invite().unwrap();
    sleep(Duration::from_millis(100)).await;
    assert!(b.node.join(&invite).await.is_err());
}

#[tokio::test]
async fn garbage_and_silent_connections_do_no_harm() {
    let (a, mut b) = pair().await;
    let mut open = Vec::new();
    for bytes in [&b""[..], b"\x00", b"\x00\x00\x04abcd", b"\x01\xff\xff", b"GET / HTTP/1.1\r\n\r\n"] {
        let mut s = TcpStream::connect(a.node.local_addr()).await.unwrap();
        s.write_all(bytes).await.unwrap();
        open.push(s);
    }
    a.copy("ยังทำงาน");
    assert_eq!(b.clipboard().await, "ยังทำงาน");
    for mut s in open {
        // ทุกเส้นต้องถูกปิดเอง โดยไม่ตอบข้อมูลใด ๆ
        let n = timeout(WAIT, s.read(&mut [0; 16])).await.expect("left open").unwrap_or(0);
        assert_eq!(n, 0);
    }
}

#[tokio::test]
async fn pod_survives_restart() {
    let id_a = Identity::generate().unwrap();
    let mut a = device_with("127.0.0.1", id_a.clone(), Pod::default(), timings(), false).await;
    let mut b = device("127.0.0.1").await;
    b.node.join(&a.node.invite().unwrap()).await.unwrap();
    a.until(NodeEvent::Connected(b.node.id())).await;
    let saved = a.node.pod().to_bytes();
    drop(a);
    b.until(NodeEvent::Disconnected(Identity::from_bytes(&id_a.to_bytes()).unwrap().id())).await;

    // a เปิดใหม่ด้วยพอร์ตใหม่ แล้วต่อหา b จากที่อยู่ล่าสุดที่บันทึกไว้
    let id_a = Identity::from_bytes(&id_a.to_bytes()).unwrap();
    let a = device_with("127.0.0.1", id_a, Pod::from_bytes(&saved).unwrap(), timings(), false).await;
    b.until(NodeEvent::Connected(a.node.id())).await;
    a.copy("กลับมาแล้ว");
    assert_eq!(b.clipboard().await, "กลับมาแล้ว");
}

/// ตัวกลางที่จำลอง Wi-Fi: เมื่อปิด ข้อมูลหยุดไหลเงียบ ๆ โดยไม่มีใครได้รับแจ้งว่าเส้นขาด
async fn wifi(listen: SocketAddr, target: SocketAddr) -> watch::Sender<bool> {
    let listener = TcpListener::bind(listen).await.unwrap();
    let (up, seen) = watch::channel(true);
    tokio::spawn(async move {
        loop {
            let (inbound, _) = listener.accept().await.unwrap();
            if !*seen.borrow() {
                tokio::spawn(async move {
                    sleep(WAIT).await;
                    drop(inbound);
                });
                continue;
            }
            let outbound = TcpStream::connect(target).await.unwrap();
            let (ir, iw) = inbound.into_split();
            let (or, ow) = outbound.into_split();
            for (mut r, mut w) in [(ir, ow), (or, iw)] {
                let seen = Arc::new(seen.clone());
                tokio::spawn(async move {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = r.read(&mut buf).await {
                        if *seen.borrow() && w.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                });
            }
        }
    });
    up
}

#[tokio::test]
async fn reconnects_after_wifi_drop_and_catches_up() {
    // b เห็น a ผ่าน 127.0.0.3 เท่านั้น ส่วน a ต่อหา b ตรง ๆ ไม่ได้
    let (mut a, mut b) = (device("127.0.0.2").await, device("127.0.0.4").await);
    let route = SocketAddr::new("127.0.0.3".parse().unwrap(), a.node.local_addr().port());
    let up = wifi(route, a.node.local_addr()).await;
    let mut invite = a.node.invite().unwrap();
    invite.addrs = vec![route];
    b.node.join(&invite).await.unwrap();
    a.copy("ก่อนหลุด");
    assert_eq!(b.clipboard().await, "ก่อนหลุด");

    up.send(false).unwrap();
    a.until(NodeEvent::Disconnected(b.node.id())).await;
    b.until(NodeEvent::Disconnected(a.node.id())).await;
    a.copy("ระหว่างหลุด 1");
    a.copy("ระหว่างหลุด 2");
    b.no_clipboard().await;

    up.send(true).unwrap();
    assert_eq!(b.clipboard().await, "ระหว่างหลุด 2");
    b.copy("ใช้ได้สองทาง");
    assert_eq!(a.clipboard().await, "ใช้ได้สองทาง");
}

#[tokio::test]
async fn network_change_reconnects() {
    let (mut a, mut b) = pair().await;
    b.node.network_changed();
    b.until(NodeEvent::Disconnected(a.node.id())).await;
    b.until(NodeEvent::Connected(a.node.id())).await;
    a.copy("ต่อใหม่");
    assert_eq!(b.clipboard().await, "ต่อใหม่");
    b.copy("กลับ");
    assert_eq!(a.clipboard().await, "กลับ");
}

#[tokio::test]
async fn simultaneous_copies_converge() {
    let (mut a, mut b) = pair().await;
    for i in 0..20 {
        a.copy(&format!("a{i}"));
        b.copy(&format!("b{i}"));
    }
    // หลังนิ่งแล้ว ก๊อปใหม่ต้องชนะทั้งสองฝั่งเสมอ
    sleep(QUIET).await;
    a.copy("สุดท้าย");
    b.wait(|e| matches!(e, NodeEvent::Clipboard { text, .. } if text.0 == "สุดท้าย").then_some(())).await;
    b.copy("สุดท้ายจริง");
    a.wait(|e| matches!(e, NodeEvent::Clipboard { text, .. } if text.0 == "สุดท้ายจริง").then_some(())).await;
}

/// ใช้ multicast จริง จึงรันเมื่อเครือข่ายอนุญาตเท่านั้น: cargo test -- --ignored
#[tokio::test]
#[ignore = "needs multicast"]
async fn finds_peer_by_mdns_after_address_change() {
    let (ia, ib) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let a = device_with("0.0.0.0", ia.clone(), Pod::default(), timings(), false).await;
    let b = device_with("0.0.0.0", ib.clone(), Pod::default(), timings(), false).await;
    b.node.join(&a.node.invite().unwrap()).await.unwrap();
    let (pa, pb) = (a.node.pod(), b.node.pod());
    drop((a, b));
    // พอร์ตใหม่ทั้งคู่ ที่อยู่ล่าสุดจึงใช้ไม่ได้
    let a = device_with("0.0.0.0", ia, pa, timings(), true).await;
    let mut b = device_with("0.0.0.0", ib, pb, timings(), true).await;
    b.until(NodeEvent::Connected(a.node.id())).await;
}
