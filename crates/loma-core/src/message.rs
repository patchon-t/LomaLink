use std::fmt;

use serde::{Deserialize, Serialize};

use crate::DeviceId;

pub(crate) const PROTOCOL_VERSION: u16 = 1;

/// ข้อความจากคลิปบอร์ด `Debug` แสดงแค่ขนาด เพื่อไม่ให้หลุดลง log
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipText(pub String);

impl fmt::Debug for ClipText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ClipText({} bytes)", self.0.len())
    }
}

/// ลำดับรวมของทุกเหตุการณ์ใน Pod เทียบเวลาก่อน ถ้าเท่ากันใช้รหัสเครื่องตัดสิน
/// ทุกเครื่องจึงเลือกผู้ชนะคนเดียวกันเสมอ
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Stamp {
    /// นาฬิกาแบบ hybrid logical (มิลลิวินาที) เดินหน้าอย่างเดียว
    pub clock: u64,
    pub origin: DeviceId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Event {
    pub stamp: Stamp,
    pub text: ClipText,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Message {
    /// ข้อความแรกของทั้งสองฝั่งหลังจับมือ
    Hello {
        version: u16,
        name: String,
        port: u16,
    },
    Echo(Event),
    Ping,
    Pong,
    /// เครื่องนี้ถูกถอดออกจาก Pod
    Unpair,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_clipboard() {
        let event = Event {
            stamp: Stamp { clock: 1, origin: DeviceId([1; 32]) }, text: ClipText("ความลับมาก".into())
        };
        assert!(!format!("{:?}", Message::Echo(event)).contains("ความลับ"));
    }
}
