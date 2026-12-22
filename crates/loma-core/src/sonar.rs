//! Sonar: หาเครื่องใน LAN ด้วย mDNS ประกาศแค่ป้ายสั้นกับพอร์ต ไม่มีชื่อเครื่อง
//! ผลจาก mDNS ปลอมได้ จึงใช้เป็นแค่ที่อยู่ให้ลองต่อ การยืนยันตัวตนอยู่ที่ Noise

use std::net::{IpAddr, SocketAddr};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo, instance_name_unescaped};

use crate::DeviceId;

const SERVICE: &str = "_loma._tcp.local.";

pub(crate) struct Sonar {
    daemon: ServiceDaemon,
    events: mdns_sd::Receiver<ServiceEvent>,
}

impl Sonar {
    pub fn start(me: DeviceId, port: u16) -> mdns_sd::Result<Self> {
        let daemon = ServiceDaemon::new()?;
        let tag = me.tag();
        let none: Option<std::collections::HashMap<String, String>> = None;
        let info = ServiceInfo::new(SERVICE, &tag, &format!("loma-{tag}.local."), "", port, none)?.enable_addr_auto();
        daemon.register(info)?;
        let events = daemon.browse(SERVICE)?;
        Ok(Self { daemon, events })
    }

    /// คืน (ป้าย, ที่อยู่) ของเครื่องที่พบถัดไป หรือ None เมื่อบริการหยุด
    pub async fn next(&self) -> Option<(String, Vec<SocketAddr>)> {
        loop {
            let ServiceEvent::ServiceResolved(s) = self.events.recv_async().await.ok()? else { continue };
            let addrs: Vec<_> =
                s.get_addresses_v4().into_iter().map(|ip| SocketAddr::new(IpAddr::V4(ip), s.get_port())).collect();
            if !addrs.is_empty() {
                return Some((instance_name_unescaped(s.get_fullname()), addrs));
            }
        }
    }
}

impl Drop for Sonar {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}
