use std::{fmt, net::SocketAddr};

use data_encoding::BASE64URL_NOPAD;
use serde::{Deserialize, Serialize};

use crate::{DeviceId, Error, Result};

const PREFIX: &str = "LOMA1:";

/// เนื้อหาใน QR ใครเห็น QR ก่อนหมดอายุก็เข้า Pod ได้ จึงใช้ได้ครั้งเดียวและอายุสั้น
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub host: DeviceId,
    pub addrs: Vec<SocketAddr>,
    pub(crate) secret: [u8; 32],
}

impl Invite {
    pub(crate) fn new(host: DeviceId, addrs: Vec<SocketAddr>) -> Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(std::io::Error::other)?;
        Ok(Self { host, addrs, secret })
    }

    pub fn encode(&self) -> String {
        let bytes = postcard::to_stdvec(self).expect("invite always serializes");
        format!("{PREFIX}{}", BASE64URL_NOPAD.encode(&bytes))
    }

    pub fn decode(code: &str) -> Result<Self> {
        let body = code.trim().strip_prefix(PREFIX).ok_or(Error::BadInvite)?;
        let bytes = BASE64URL_NOPAD.decode(body.as_bytes()).map_err(|_| Error::BadInvite)?;
        postcard::from_bytes(&bytes).map_err(|_| Error::BadInvite)
    }
}

impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invite({:?})", self.host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_hides_secret() {
        let addrs = vec!["192.168.1.5:47823".parse().unwrap()];
        let invite = Invite::new(DeviceId([7; 32]), addrs).unwrap();
        assert_eq!(Invite::decode(&invite.encode()).unwrap(), invite);
        assert!(!format!("{invite:?}").contains("secret"));
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["", "hello", "LOMA1:", "LOMA1:!!!", "LOMA1:AAAA", "https://example.com"] {
            assert!(Invite::decode(bad).is_err(), "{bad}");
        }
    }
}
