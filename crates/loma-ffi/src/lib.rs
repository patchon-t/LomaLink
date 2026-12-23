//! ตัวเชื่อมบาง ๆ จากแกนกลางไป Kotlin ตรรกะทั้งหมดอยู่ใน `loma-core`

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
};

use loma_core::{Config, DEFAULT_PORT, Error, Identity, Invite, Node, NodeEvent, Pod, Timings};
use tokio::runtime::Runtime;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum LomaError {
    #[error("bad pairing code")]
    BadCode,
    #[error("device unreachable")]
    Unreachable,
    #[error("pairing rejected")]
    Rejected,
    #[error("saved data is damaged")]
    Damaged,
    #[error("could not start: {reason}")]
    Start { reason: String },
}

#[derive(uniffi::Enum)]
pub enum CopyOutcome {
    Shared,
    Sensitive,
    Empty,
    TooLarge,
    Duplicate,
}

#[derive(uniffi::Record)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// ถูกเรียกจากเธรดของ Rust ทีละครั้งตามลำดับ ห้ามทำงานนานในนี้
#[uniffi::export(with_foreign)]
pub trait LomaListener: Send + Sync {
    fn on_clipboard(&self, text: String);
    /// ต้องบันทึกลงเครื่อง
    fn on_pod_changed(&self, pod: Vec<u8>);
    fn on_peers_changed(&self);
}

/// กุญแจลับประจำเครื่อง ผู้เรียกต้องเก็บในที่ปลอดภัย
#[uniffi::export]
pub fn generate_identity() -> Result<Vec<u8>, LomaError> {
    let identity = Identity::generate().map_err(|e| LomaError::Start { reason: e.to_string() })?;
    Ok(identity.to_bytes().to_vec())
}

#[derive(uniffi::Object)]
pub struct LomaNode {
    // ลำดับสำคัญ: node ต้องถูกทิ้งก่อน runtime
    node: Node,
    runtime: Runtime,
}

#[uniffi::export]
impl LomaNode {
    /// `pod` ว่างหมายถึงยังไม่เคยจับคู่
    #[uniffi::constructor]
    pub fn start(
        identity: Vec<u8>,
        pod: Vec<u8>,
        name: String,
        listener: Arc<dyn LomaListener>,
    ) -> Result<Arc<Self>, LomaError> {
        let start_error = |e: &dyn std::fmt::Display| LomaError::Start { reason: e.to_string() };
        let config = Config {
            identity: Identity::from_bytes(&identity).map_err(|_| LomaError::Damaged)?,
            name,
            pod: if pod.is_empty() { Pod::default() } else { Pod::from_bytes(&pod).map_err(|_| LomaError::Damaged)? },
            listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            // iOS ให้ใช้ multicast ได้เฉพาะแอปที่ Apple อนุญาต จึงต่อหาที่อยู่ล่าสุดแทน
            discovery: !cfg!(target_os = "ios"),
            timings: Timings::default(),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| start_error(&e))?;
        let (node, mut events) = runtime.block_on(Node::start(config)).map_err(|e| start_error(&e))?;
        runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    NodeEvent::Clipboard { text, .. } => listener.on_clipboard(text.0),
                    NodeEvent::PodChanged(pod) => {
                        listener.on_pod_changed(pod.to_bytes());
                        listener.on_peers_changed();
                    }
                    NodeEvent::Connected(_) | NodeEvent::Disconnected(_) => listener.on_peers_changed(),
                    NodeEvent::Paired(_) => {}
                }
            }
        });
        Ok(Arc::new(Self { node, runtime }))
    }

    /// รหัสสำหรับทำ QR ให้อีกเครื่องสแกน
    pub fn invite(&self) -> Result<String, LomaError> {
        // Tokio ต้องการบริบทของ runtime เพื่อจับเวลาหมดอายุ
        let _guard = self.runtime.enter();
        self.node.invite().map(|i| i.encode()).map_err(|_| LomaError::Unreachable)
    }

    /// จับคู่จาก QR ใช้เวลาได้หลายวินาที ห้ามเรียกจากเธรดหลัก คืนชื่อเครื่องที่จับคู่
    pub fn join(&self, code: String) -> Result<String, LomaError> {
        let invite = Invite::decode(&code).map_err(|_| LomaError::BadCode)?;
        let id = self.runtime.block_on(self.node.join(&invite)).map_err(|e| match e {
            Error::Unreachable => LomaError::Unreachable,
            Error::BadInvite => LomaError::BadCode,
            _ => LomaError::Rejected,
        })?;
        let pod = self.node.pod();
        Ok(pod.peers().iter().find(|p| p.id == id).map_or_else(|| id.tag(), |p| p.name.clone()))
    }

    pub fn copied(&self, text: String, sensitive: bool) -> CopyOutcome {
        match self.node.copied(text, sensitive) {
            loma_core::CopyOutcome::Shared => CopyOutcome::Shared,
            loma_core::CopyOutcome::Sensitive => CopyOutcome::Sensitive,
            loma_core::CopyOutcome::Empty => CopyOutcome::Empty,
            loma_core::CopyOutcome::TooLarge => CopyOutcome::TooLarge,
            loma_core::CopyOutcome::Duplicate => CopyOutcome::Duplicate,
        }
    }

    pub fn peers(&self) -> Vec<Peer> {
        let connected = self.node.connected();
        let pod = self.node.pod();
        pod.peers()
            .iter()
            .map(|p| Peer { id: p.id.tag(), name: p.name.clone(), connected: connected.contains(&p.id) })
            .collect()
    }

    pub fn remove_peer(&self, id: String) -> bool {
        let pod = self.node.pod();
        pod.peers().iter().find(|p| p.id.tag() == id).is_some_and(|p| self.node.remove_peer(p.id))
    }

    pub fn network_changed(&self) {
        self.node.network_changed();
    }
}
