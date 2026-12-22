//! เครื่องหนึ่งใน Pod: รับและต่อการเชื่อมต่อ ต่อใหม่เมื่อหลุด และกระจาย Echo
//!
//! สองเครื่องอาจต่อหากันพร้อมกันจนมีสองเส้น ซึ่งไม่เป็นไร เพราะ Echo ทิ้งเหตุการณ์ซ้ำ
//! ส่วนเส้นที่ตายแล้วจะถูกตัดเมื่อไม่ได้ยินเสียงตามเวลา

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Notify, Semaphore, mpsc},
    task::{AbortHandle, JoinSet},
    time::{Instant, sleep, timeout},
};
use tracing::{debug, info, warn};

use crate::{
    ClipText, CopyOutcome, DeviceId, Error, Identity, Invite, Peer, Pod, Result,
    channel::{self, Channel, read_frame},
    echo::Echo,
    message::{Message, PROTOCOL_VERSION},
    sonar::Sonar,
    unix_ms,
};

/// พอร์ตคงที่เพื่อให้ตั้งไฟร์วอลล์ได้
pub const DEFAULT_PORT: u16 = 47823;

const MAX_PENDING_HANDSHAKES: usize = 16;
const MAX_LINKS_PER_PEER: usize = 4;
const OUTBOX: usize = 32;
const MAX_NAME_CHARS: usize = 64;

#[derive(Clone, Debug)]
pub struct Timings {
    pub handshake: Duration,
    pub ping: Duration,
    /// ไม่ได้ยินอะไรเลยนานเท่านี้ถือว่าหลุด
    pub dead_after: Duration,
    pub retry_min: Duration,
    pub retry_max: Duration,
    pub invite_ttl: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            handshake: Duration::from_secs(5),
            ping: Duration::from_secs(10),
            dead_after: Duration::from_secs(25),
            retry_min: Duration::from_secs(1),
            retry_max: Duration::from_secs(30),
            invite_ttl: Duration::from_secs(120),
        }
    }
}

pub struct Config {
    pub identity: Identity,
    pub name: String,
    pub pod: Pod,
    /// ถ้าพอร์ตนี้ไม่ว่างจะเลือกพอร์ตอื่นให้
    pub listen: SocketAddr,
    /// เปิด mDNS
    pub discovery: bool,
    pub timings: Timings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeEvent {
    /// ให้วางข้อความนี้ลงคลิปบอร์ดของเครื่อง
    Clipboard {
        from: DeviceId,
        text: ClipText,
    },
    /// ให้บันทึกรายชื่อนี้ลงเครื่อง
    PodChanged(Pod),
    /// มีเครื่องใช้ QR ของเราจับคู่สำเร็จ
    Paired(DeviceId),
    Connected(DeviceId),
    Disconnected(DeviceId),
}

struct Link {
    serial: u64,
    outbox: mpsc::Sender<Message>,
}

struct ActiveInvite {
    secret: [u8; 32],
    expires: Instant,
}

struct State {
    pod: Pod,
    echo: Echo,
    links: HashMap<DeviceId, Vec<Link>>,
    dialing: HashSet<DeviceId>,
    found: HashMap<String, Vec<SocketAddr>>,
    invite: Option<ActiveInvite>,
    next_serial: u64,
    closed: bool,
}

struct Shared {
    identity: Identity,
    name: String,
    port: u16,
    timings: Timings,
    state: Mutex<State>,
    events: mpsc::UnboundedSender<NodeEvent>,
    redial: Notify,
}

/// บทบาทของการเชื่อมต่อ กำหนดว่าใครพูดก่อนและลงทะเบียนอย่างไร
enum Role {
    Dialed,
    Joining,
    Accepted,
    Hosting([u8; 32]),
}

pub struct Node {
    shared: Arc<Shared>,
    addr: SocketAddr,
    tasks: Vec<AbortHandle>,
}

impl Node {
    pub async fn start(config: Config) -> Result<(Self, mpsc::UnboundedReceiver<NodeEvent>)> {
        let listener = match TcpListener::bind(config.listen).await {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                warn!("port {} is in use, picking another one", config.listen.port());
                TcpListener::bind(SocketAddr::new(config.listen.ip(), 0)).await?
            }
            result => result?,
        };
        let addr = listener.local_addr()?;
        let (events, receiver) = mpsc::unbounded_channel();
        let me = config.identity.id();
        let shared = Arc::new(Shared {
            identity: config.identity,
            name: config.name,
            port: addr.port(),
            timings: config.timings,
            state: Mutex::new(State {
                pod: config.pod,
                echo: Echo::new(me),
                links: HashMap::new(),
                dialing: HashSet::new(),
                found: HashMap::new(),
                invite: None,
                next_serial: 0,
                closed: false,
            }),
            events,
            redial: Notify::new(),
        });
        let mut tasks = vec![
            tokio::spawn(accept_loop(shared.clone(), listener)).abort_handle(),
            tokio::spawn(dial_loop(shared.clone())).abort_handle(),
        ];
        if config.discovery {
            match Sonar::start(me, addr.port()) {
                Ok(sonar) => tasks.push(tokio::spawn(sonar_loop(shared.clone(), sonar)).abort_handle()),
                Err(e) => warn!("mDNS unavailable, using last known addresses only: {e}"),
            }
        }
        Ok((Self { shared, addr, tasks }, receiver))
    }

    pub fn id(&self) -> DeviceId {
        self.shared.identity.id()
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn pod(&self) -> Pod {
        self.shared.lock().pod.clone()
    }

    pub fn connected(&self) -> Vec<DeviceId> {
        self.shared.lock().links.keys().copied().collect()
    }

    /// สร้าง QR ใหม่ อันเก่าใช้ไม่ได้ทันที
    pub fn invite(&self) -> Result<Invite> {
        let ips = if self.addr.ip().is_unspecified() { lan_addresses()? } else { vec![self.addr.ip()] };
        let addrs = ips.into_iter().map(|ip| SocketAddr::new(ip, self.addr.port())).collect();
        let invite = Invite::new(self.id(), addrs)?;
        self.shared.lock().invite =
            Some(ActiveInvite { secret: invite.secret, expires: Instant::now() + self.shared.timings.invite_ttl });
        Ok(invite)
    }

    pub fn cancel_invite(&self) {
        self.shared.lock().invite = None;
    }

    /// เข้าร่วม Pod จาก QR ที่สแกนได้ คืนเมื่อจับคู่และเชื่อมต่อสำเร็จ
    pub async fn join(&self, invite: &Invite) -> Result<DeviceId> {
        if invite.host == self.id() {
            return Err(Error::BadInvite);
        }
        let shared = &self.shared;
        let (stream, channel) = connect(shared, invite.host, &invite.addrs, Some(&invite.secret)).await?;
        let link = open(shared, stream, channel, invite.host, Role::Joining).await?;
        tokio::spawn(link.run(shared.clone()));
        Ok(invite.host)
    }

    /// แจ้งว่าคลิปบอร์ดของเครื่องเปลี่ยน เรียกซ้ำด้วยข้อความที่ Loma วางเองได้ จะไม่ถูกส่งวน
    pub fn copied(&self, text: String, sensitive: bool) -> CopyOutcome {
        let mut state = self.shared.lock();
        let (outcome, event) = state.echo.local_copy(text, sensitive, unix_ms());
        if let Some(event) = event {
            state.broadcast(&Message::Echo(event));
        }
        outcome
    }

    /// ถอดเครื่องออกจาก Pod และตัดการเชื่อมต่อทันที
    pub fn remove_peer(&self, id: DeviceId) -> bool {
        let mut state = self.shared.lock();
        let removed = state.pod.remove(id);
        if removed {
            for link in state.links.get(&id).into_iter().flatten() {
                let _ = link.outbox.try_send(Message::Unpair);
            }
            self.shared.forget(&mut state, id);
        }
        removed
    }

    /// เรียกเมื่อเครือข่ายเปลี่ยน ทิ้งเส้นเดิมที่อาจตายแล้วและต่อใหม่ทันที
    pub fn network_changed(&self) {
        let mut state = self.shared.lock();
        for (id, _) in state.links.drain() {
            self.shared.emit(NodeEvent::Disconnected(id));
        }
        drop(state);
        self.shared.redial.notify_one();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.tasks.iter().for_each(AbortHandle::abort);
        let mut state = self.shared.lock();
        state.closed = true;
        state.links.clear(); // outbox ปิด ทุกเส้นจึงจบเอง
    }
}

impl State {
    fn broadcast(&mut self, message: &Message) {
        for links in self.links.values_mut() {
            // outbox เต็มแปลว่าอีกฝั่งไม่รับแล้ว ทิ้งเส้นนี้ให้ต่อใหม่
            links.retain(|l| l.outbox.try_send(message.clone()).is_ok());
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, event: NodeEvent) {
        let _ = self.events.send(event);
    }

    /// ตัดเส้นทั้งหมดของเครื่องที่ถูกถอดออกแล้ว
    fn forget(&self, state: &mut State, id: DeviceId) {
        self.emit(NodeEvent::PodChanged(state.pod.clone()));
        if state.links.remove(&id).is_some() {
            self.emit(NodeEvent::Disconnected(id));
        }
    }

    fn hello(&self) -> Message {
        Message::Hello { version: PROTOCOL_VERSION, name: self.name.clone(), port: self.port }
    }

    /// จุดเดียวที่เครื่องเข้า Pod และเริ่มใช้เส้นได้ ตรวจสิทธิ์และลงทะเบียนภายใต้ lock เดียวกัน
    fn register(&self, peer: Peer, role: &Role) -> Result<(u64, mpsc::Receiver<Message>)> {
        let id = peer.id;
        let mut state = self.lock();
        if state.closed {
            return Err(Error::Closed);
        }
        match role {
            Role::Dialed | Role::Accepted if !state.pod.contains(id) => return Err(Error::NotPaired),
            Role::Hosting(secret) => {
                // ใช้ได้ครั้งเดียว และต้องยังเป็นใบเดิมที่ไม่หมดอายุ
                state.invite.take_if(|i| i.secret == *secret && i.expires > Instant::now()).ok_or(Error::BadInvite)?;
            }
            _ => {}
        }
        if state.pod.upsert(peer) {
            self.emit(NodeEvent::PodChanged(state.pod.clone()));
        }
        if matches!(role, Role::Hosting(_)) {
            self.emit(NodeEvent::Paired(id));
        }
        let (outbox, inbox) = mpsc::channel(OUTBOX);
        if let Some(event) = state.echo.latest() {
            let _ = outbox.try_send(Message::Echo(event.clone()));
        }
        let serial = state.next_serial;
        state.next_serial += 1;
        let links = state.links.entry(id).or_default();
        let first = links.is_empty();
        if links.len() >= MAX_LINKS_PER_PEER {
            links.remove(0);
        }
        links.push(Link { serial, outbox });
        if first {
            info!(peer = ?id, "connected");
            self.emit(NodeEvent::Connected(id));
        }
        Ok((serial, inbox))
    }

    fn unregister(&self, id: DeviceId, serial: u64) {
        let mut state = self.lock();
        let Some(links) = state.links.get_mut(&id) else { return };
        links.retain(|l| l.serial != serial);
        if links.is_empty() {
            state.links.remove(&id);
            info!(peer = ?id, "disconnected");
            self.emit(NodeEvent::Disconnected(id));
            self.redial.notify_one();
        }
    }

    /// จัดการข้อความหนึ่งข้อความ คืนคำตอบถ้าต้องตอบกลับ
    fn handle(&self, from: DeviceId, message: Message) -> Option<Message> {
        match message {
            Message::Ping => return Some(Message::Pong),
            Message::Pong | Message::Hello { .. } => {}
            Message::Echo(event) => {
                let mut state = self.lock();
                let origin = event.stamp.origin;
                let known = origin == self.identity.id() || state.pod.contains(origin);
                // ตรวจ from ซ้ำ เพราะอาจเพิ่งถูกถอดออกระหว่างที่ข้อความค้างอยู่
                if known
                    && state.pod.contains(from)
                    && let Some(text) = state.echo.remote(event, unix_ms())
                {
                    self.emit(NodeEvent::Clipboard { from: origin, text });
                }
            }
            Message::Unpair => {
                let mut state = self.lock();
                if state.pod.remove(from) {
                    self.forget(&mut state, from);
                }
            }
        }
        None
    }
}

struct OpenLink {
    stream: TcpStream,
    channel: Channel,
    peer: DeviceId,
    serial: u64,
    inbox: mpsc::Receiver<Message>,
}

/// แลก Hello แล้วลงทะเบียน ฝั่งที่ต่อออกพูดก่อน ฝั่งรับจึงรู้ว่าอีกฝั่งมีกุญแจจริง ไม่ใช่การเล่นซ้ำ
async fn open(
    shared: &Shared,
    mut stream: TcpStream,
    mut channel: Channel,
    id: DeviceId,
    role: Role,
) -> Result<OpenLink> {
    let limit = shared.timings.handshake;
    timeout(limit, async {
        let speaks_first = matches!(role, Role::Dialed | Role::Joining);
        if speaks_first {
            channel.send(&mut stream, &shared.hello()).await?;
        }
        let hello = channel.receive(&read_frame(&mut stream).await?)?;
        let Some(Message::Hello { version, name, port }) = hello else { return Err(Error::Malformed) };
        if version != PROTOCOL_VERSION {
            return Err(Error::Version(version));
        }
        let peer = Peer {
            id,
            name: name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect(),
            last_addr: Some(SocketAddr::new(stream.peer_addr()?.ip(), port)),
        };
        let (serial, inbox) = shared.register(peer, &role)?;
        if !speaks_first && let Err(e) = channel.send(&mut stream, &shared.hello()).await {
            shared.unregister(id, serial);
            return Err(e);
        }
        Ok(OpenLink { stream, channel, peer: id, serial, inbox })
    })
    .await
    .map_err(|_| Error::Timeout)?
}

impl OpenLink {
    async fn run(self, shared: Arc<Shared>) {
        let (peer, serial) = (self.peer, self.serial);
        if let Err(e) = self.pump(&shared).await {
            debug!(?peer, "link ended: {e}");
        }
        shared.unregister(peer, serial);
    }

    async fn pump(mut self, shared: &Shared) -> Result<()> {
        let timings = &shared.timings;
        let (mut reader, mut writer) = self.stream.into_split();
        // อ่านแยกงาน เพราะการอ่านที่ถูกยกเลิกกลางเฟรมจะทำให้ข้อมูลเพี้ยน
        let (frames_tx, mut frames) = mpsc::channel(64);
        let mut reading = JoinSet::new();
        reading.spawn(async move {
            while let Ok(frame) = read_frame(&mut reader).await {
                if frames_tx.send(frame).await.is_err() {
                    break;
                }
            }
        });
        let mut ping = tokio::time::interval(timings.ping);
        let mut heard = Instant::now();
        loop {
            let outgoing = tokio::select! {
                frame = frames.recv() => {
                    let frame = frame.ok_or(Error::Closed)?;
                    heard = Instant::now();
                    match self.channel.receive(&frame)? {
                        Some(message) => shared.handle(self.peer, message),
                        None => None,
                    }
                }
                message = self.inbox.recv() => match message {
                    Some(message) => Some(message),
                    None => return Ok(()),
                },
                _ = ping.tick() => {
                    if heard.elapsed() > timings.dead_after {
                        return Err(Error::Timeout);
                    }
                    Some(Message::Ping)
                }
            };
            if let Some(message) = outgoing {
                timeout(timings.dead_after, self.channel.send(&mut writer, &message))
                    .await
                    .map_err(|_| Error::Timeout)??;
            }
        }
    }
}

/// ลองทุกที่อยู่พร้อมกัน แล้วใช้ตัวแรกที่จับมือผ่าน
async fn connect(
    shared: &Shared,
    peer: DeviceId,
    addrs: &[SocketAddr],
    secret: Option<&[u8; 32]>,
) -> Result<(TcpStream, Channel)> {
    let limit = shared.timings.handshake;
    let mut attempts = JoinSet::new();
    for addr in addrs.iter().copied().collect::<HashSet<_>>() {
        attempts.spawn(timeout(limit, TcpStream::connect(addr)));
    }
    let mut last = Error::Unreachable;
    while let Some(attempt) = attempts.join_next().await {
        let Ok(Ok(Ok(mut stream))) = attempt else { continue };
        stream.set_nodelay(true)?;
        match timeout(limit, channel::initiate(&mut stream, &shared.identity, peer, secret)).await {
            Ok(Ok(channel)) => return Ok((stream, channel)),
            Ok(Err(e)) => last = e,
            Err(_) => last = Error::Timeout,
        }
    }
    Err(last)
}

async fn accept_loop(shared: Arc<Shared>, listener: TcpListener) {
    let pending = Arc::new(Semaphore::new(MAX_PENDING_HANDSHAKES));
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(e) => {
                warn!("accept failed: {e}");
                sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Ok(permit) = pending.clone().try_acquire_owned() else { continue };
        let shared = shared.clone();
        tokio::spawn(async move {
            let link = accept(&shared, stream).await;
            drop(permit);
            match link {
                Ok(link) => link.run(shared).await,
                Err(e) => debug!("rejected connection: {e}"),
            }
        });
    }
}

async fn accept(shared: &Shared, mut stream: TcpStream) -> Result<OpenLink> {
    stream.set_nodelay(true)?;
    let handshake = channel::respond(
        &mut stream,
        &shared.identity,
        || shared.lock().invite.as_ref().filter(|i| i.expires > Instant::now()).map(|i| i.secret),
        |id| shared.lock().pod.contains(id),
    );
    let (channel, id, secret) = timeout(shared.timings.handshake, handshake).await.map_err(|_| Error::Timeout)??;
    let role = secret.map_or(Role::Accepted, Role::Hosting);
    open(shared, stream, channel, id, role).await
}

async fn dial_loop(shared: Arc<Shared>) {
    let mut wait = shared.timings.retry_min;
    loop {
        let targets: Vec<(DeviceId, Vec<SocketAddr>)> = {
            let mut state = shared.lock();
            let State { pod, links, dialing, found, .. } = &mut *state;
            pod.peers()
                .iter()
                .filter(|p| !links.contains_key(&p.id))
                .filter_map(|p| {
                    let addrs: Vec<_> =
                        found.get(&p.id.tag()).into_iter().flatten().copied().chain(p.last_addr).collect();
                    (!addrs.is_empty() && dialing.insert(p.id)).then_some((p.id, addrs))
                })
                .collect()
        };
        for (id, addrs) in targets {
            let shared = shared.clone();
            tokio::spawn(async move {
                let link = async {
                    let (stream, channel) = connect(&shared, id, &addrs, None).await?;
                    open(&shared, stream, channel, id, Role::Dialed).await
                }
                .await;
                shared.lock().dialing.remove(&id);
                match link {
                    Ok(link) => link.run(shared).await,
                    Err(e) => debug!(peer = ?id, "dial failed: {e}"),
                }
            });
        }
        // มีเบาะแสใหม่ก็ลองทันที ไม่งั้นเว้นห่างขึ้นเรื่อย ๆ เพื่อประหยัดแบตเตอรี่
        tokio::select! {
            _ = shared.redial.notified() => {
                wait = shared.timings.retry_min;
                sleep(wait.min(Duration::from_millis(200))).await;
            }
            _ = sleep(wait) => wait = (wait * 2).min(shared.timings.retry_max),
        }
    }
}

async fn sonar_loop(shared: Arc<Shared>, sonar: Sonar) {
    while let Some((tag, addrs)) = sonar.next().await {
        let mut state = shared.lock();
        // เก็บเฉพาะเครื่องใน Pod ไม่ให้คนอื่นบน LAN ทำให้หน่วยความจำโต
        if state.pod.peers().iter().any(|p| p.id.tag() == tag) {
            state.found.insert(tag, addrs);
            shared.redial.notify_one();
        }
    }
}

fn lan_addresses() -> Result<Vec<IpAddr>> {
    Ok(if_addrs::get_if_addrs()?.into_iter().map(|i| i.ip()).filter(|ip| ip.is_ipv4() && !ip.is_loopback()).collect())
}
