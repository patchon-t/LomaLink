use std::{
    collections::BTreeSet,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, anyhow};
use loma_core::{Config, CopyOutcome, DeviceId, Error, Identity, Invite, Node, NodeEvent, Pod, Timings};
use tokio::{
    net::UnixStream,
    signal::unix::{SignalKind, signal},
    sync::{broadcast, mpsc},
    time::interval,
};
use tracing::{info, warn};

use crate::{
    clipboard::{Clipboard, Copied},
    ipc::{Connection, Listener, PeerStatus, Reply, Request},
    store::Store,
};

/// พอร์ตคงที่เพื่อให้ตั้งไฟร์วอลล์ได้
const PORT: u16 = 47823;

pub async fn run() -> Result<()> {
    let listener = Listener::bind().await?;
    let store = Store::open()?;
    let (clipboard, mut copies) = Clipboard::start()?;
    let name = rustix::system::uname().nodename().to_string_lossy().into_owned();
    let (node, mut events) = start_node(store.identity()?, name.clone(), store.pod()?).await?;
    let node = Arc::new(node);
    let (paired, _) = broadcast::channel(4);
    info!("ready on port {}", node.local_addr().port());

    let mut terminate = signal(SignalKind::terminate())?;
    let mut watch = interval(Duration::from_secs(5));
    let mut network = Network::now();
    loop {
        tokio::select! {
            copied = copies.recv() => match copied {
                Some(Copied { text, sensitive }) => {
                    let bytes = text.len();
                    let outcome = node.copied(text, sensitive);
                    match outcome {
                        CopyOutcome::Shared => info!("shared {bytes} bytes"),
                        CopyOutcome::TooLarge => warn!("not shared: text is over the size limit"),
                        _ => tracing::debug!("not shared: {outcome:?}"),
                    }
                }
                // ออกพร้อมรหัสผิดพลาด ให้ systemd เปิดใหม่เมื่อเดสก์ท็อปกลับมา
                None => return Err(anyhow!("การเชื่อมต่อกับ Wayland หลุด")),
            },
            Some(event) = events.recv() => match event {
                NodeEvent::Clipboard { text, .. } => {
                    info!("received {} bytes", text.0.len());
                    clipboard.set(text.0);
                }
                NodeEvent::PodChanged(pod) => {
                    if let Err(e) = store.save_pod(&pod) {
                        warn!("could not save pod: {e:#}");
                    }
                }
                NodeEvent::Paired(id) => drop(paired.send(id)),
                NodeEvent::Connected(_) | NodeEvent::Disconnected(_) => {}
            },
            accepted = listener.accept() => match accepted {
                Ok(stream) => {
                    tokio::spawn(serve(stream, node.clone(), name.clone(), paired.subscribe()));
                }
                Err(e) => warn!("ipc accept failed: {e}"),
            },
            _ = watch.tick() => {
                let current = Network::now();
                if current.differs_from(&network) {
                    info!("network changed or resumed from sleep, reconnecting");
                    node.network_changed();
                }
                network = current;
            }
            _ = terminate.recv() => return Ok(()),
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

async fn start_node(identity: Identity, name: String, pod: Pod) -> Result<(Node, mpsc::UnboundedReceiver<NodeEvent>)> {
    let config = |port| Config {
        identity: identity.clone(),
        name: name.clone(),
        pod: pod.clone(),
        listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        discovery: true,
        timings: Timings::default(),
    };
    match Node::start(config(PORT)).await {
        Err(Error::Io(e)) if e.kind() == ErrorKind::AddrInUse => {
            warn!("port {PORT} is in use, picking another one");
            Ok(Node::start(config(0)).await?)
        }
        result => result.context("เปิดพอร์ตเครือข่ายไม่ได้"),
    }
}

/// ภาพรวมเครือข่าย ณ ขณะหนึ่ง ใช้จับการเปลี่ยน Wi-Fi และการตื่นจากโหมดสลีป
struct Network {
    addresses: BTreeSet<std::net::IpAddr>,
    awake: Instant,
    wall: SystemTime,
}

impl Network {
    fn now() -> Self {
        let addresses = if_addrs::get_if_addrs().unwrap_or_default().into_iter().map(|i| i.ip());
        Self {
            addresses: addresses.filter(|ip| ip.is_ipv4() && !ip.is_loopback()).collect(),
            awake: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn differs_from(&self, earlier: &Self) -> bool {
        // Instant ไม่เดินระหว่างสลีป แต่นาฬิกาจริงเดิน
        let slept = self
            .wall
            .duration_since(earlier.wall)
            .is_ok_and(|wall| wall > self.awake.duration_since(earlier.awake) + Duration::from_secs(5));
        slept || self.addresses != earlier.addresses
    }
}

async fn serve(stream: UnixStream, node: Arc<Node>, name: String, paired: broadcast::Receiver<DeviceId>) {
    let mut connection = Connection::new(stream);
    let Ok(request) = connection.next().await else { return };
    let reply = match answer(request, &mut connection, &node, name, paired).await {
        Ok(Some(reply)) => reply,
        Ok(None) => return,
        Err(e) => Reply::Error { message: format!("{e:#}") },
    };
    let _ = connection.send(&reply).await;
}

/// คืน None เมื่อผู้เรียกออกไปก่อน
async fn answer(
    request: Request,
    connection: &mut Connection,
    node: &Node,
    name: String,
    mut paired: broadcast::Receiver<DeviceId>,
) -> Result<Option<Reply>> {
    Ok(Some(match request {
        Request::Status => {
            let connected = node.connected();
            let pod = node.pod();
            let peers = pod.peers().iter().map(|p| PeerStatus {
                id: p.id.tag(),
                name: p.name.clone(),
                connected: connected.contains(&p.id),
            });
            Reply::Status { name, port: node.local_addr().port(), peers: peers.collect() }
        }
        Request::Remove { id } => {
            let pod = node.pod();
            let peer = pod.peers().iter().find(|p| p.id.tag() == id).ok_or_else(|| anyhow!("ไม่พบเครื่องรหัส {id}"))?;
            node.remove_peer(peer.id);
            Reply::Done
        }
        Request::Join { code } => {
            let invite = Invite::decode(&code).map_err(|_| anyhow!("รหัสจับคู่ไม่ถูกต้อง"))?;
            let id = node.join(&invite).await.map_err(|e| match e {
                Error::Unreachable => anyhow!("ต่ออีกเครื่องไม่ได้ เช็กว่าอยู่ Wi-Fi เดียวกันและไฟร์วอลล์เปิดพอร์ต {PORT}"),
                e => anyhow!("จับคู่ไม่สำเร็จ รหัสอาจหมดอายุหรือถูกใช้แล้ว ({e})"),
            })?;
            Reply::Paired { name: peer_name(node, id) }
        }
        Request::Pair => {
            let ttl = Timings::default().invite_ttl;
            let code = node.invite()?.encode();
            connection.send(&Reply::Invite { code, seconds: ttl.as_secs() }).await?;
            tokio::select! {
                id = paired.recv() => Reply::Paired { name: peer_name(node, id?) },
                _ = connection.closed() => {
                    node.cancel_invite();
                    return Ok(None);
                }
                _ = tokio::time::sleep(ttl) => return Err(anyhow!("QR หมดอายุแล้ว ลอง loma pair อีกครั้ง")),
            }
        }
    }))
}

fn peer_name(node: &Node, id: DeviceId) -> String {
    node.pod().peers().iter().find(|p| p.id == id).map_or_else(|| id.tag(), |p| p.name.clone())
}
