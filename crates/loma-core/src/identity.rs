use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Error, Result, channel};

/// กุญแจสาธารณะ X25519 ของเครื่อง ใช้เป็นตัวตนตรง ๆ
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceId(pub [u8; 32]);

impl DeviceId {
    /// ป้ายสั้นสำหรับประกาศบน LAN ใช้หาเครื่องเท่านั้น ไม่ใช่หลักฐานยืนยันตัวตน
    pub fn tag(&self) -> String {
        data_encoding::HEXLOWER.encode(&self.0[..8])
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({})", self.tag())
    }
}

/// คู่กุญแจประจำเครื่อง แต่ละระบบต้องเก็บ [`Identity::to_bytes`] ในที่ปลอดภัย
#[derive(Clone)]
pub struct Identity {
    id: DeviceId,
    private: Zeroizing<[u8; 32]>,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let pair = channel::generate_keypair()?;
        let private = Zeroizing::new(pair.private);
        Self::from_parts(&private, &pair.public)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let (private, public) = bytes.split_at_checked(32).ok_or(Error::Malformed)?;
        Self::from_parts(private, public)
    }

    fn from_parts(private: &[u8], public: &[u8]) -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        if private.len() != 32 {
            return Err(Error::Malformed);
        }
        key.copy_from_slice(private);
        let id = DeviceId(public.try_into().map_err(|_| Error::Malformed)?);
        Ok(Self { id, private: key })
    }

    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(64));
        out.extend_from_slice(&*self.private);
        out.extend_from_slice(&self.id.0);
        out
    }

    pub fn id(&self) -> DeviceId {
        self.id
    }

    pub(crate) fn private(&self) -> &[u8; 32] {
        &self.private
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({:?})", self.id)
    }
}
