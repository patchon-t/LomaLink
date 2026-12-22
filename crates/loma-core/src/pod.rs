use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::{DeviceId, Error, Result};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: DeviceId,
    pub name: String,
    /// ที่อยู่ล่าสุดที่คุยกันได้ ใช้เมื่อหาผ่าน mDNS ไม่เจอ
    pub last_addr: Option<SocketAddr>,
}

/// รายชื่อเครื่องที่จับคู่แล้ว ตัวแอปเป็นผู้บันทึกลงเครื่องเมื่อได้รับ `NodeEvent::PodChanged`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pod {
    peers: Vec<Peer>,
}

impl Pod {
    pub fn peers(&self) -> &[Peer] {
        &self.peers
    }

    pub fn contains(&self, id: DeviceId) -> bool {
        self.peers.iter().any(|p| p.id == id)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("pod always serializes")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        postcard::from_bytes(bytes).map_err(|_| Error::Malformed)
    }

    /// คืน true เมื่อมีอะไรเปลี่ยน
    pub(crate) fn upsert(&mut self, peer: Peer) -> bool {
        match self.peers.iter_mut().find(|p| p.id == peer.id) {
            Some(old) if *old == peer => false,
            Some(old) => {
                *old = peer;
                true
            }
            None => {
                self.peers.push(peer);
                true
            }
        }
    }

    pub(crate) fn remove(&mut self, id: DeviceId) -> bool {
        let before = self.peers.len();
        self.peers.retain(|p| p.id != id);
        self.peers.len() != before
    }
}
