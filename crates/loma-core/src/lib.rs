//! แกนกลางของ Loma: ตัวตน จับคู่ การเชื่อมต่อเข้ารหัส และ Echo (ซิงก์คลิปบอร์ด)
//!
//! กติกา: ห้ามเขียนเนื้อหาคลิปบอร์ดลง log ข้อความผู้ใช้อยู่ใน [`ClipText`] ซึ่ง `Debug` ไม่แสดงเนื้อหา

mod channel;
mod echo;
mod identity;
mod invite;
mod message;
mod node;
mod pod;
mod sonar;

pub use echo::{CopyOutcome, MAX_TEXT_BYTES};
pub use identity::{DeviceId, Identity};
pub use invite::Invite;
pub use message::ClipText;
pub use node::{Config, DEFAULT_PORT, Node, NodeEvent, Timings};
pub use pod::{Peer, Pod};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network: {0}")]
    Io(#[from] std::io::Error),
    #[error("encryption: {0}")]
    Noise(#[from] snow::Error),
    #[error("malformed message")]
    Malformed,
    #[error("incompatible protocol version {0}")]
    Version(u16),
    #[error("invalid pairing code")]
    BadInvite,
    #[error("device is not paired")]
    NotPaired,
    #[error("timed out")]
    Timeout,
    #[error("connection closed")]
    Closed,
    #[error("no address reachable")]
    Unreachable,
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
