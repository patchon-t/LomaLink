//! คลิปบอร์ดของ Wayland ผ่านโปรโตคอล data-control ซึ่งไม่ต้องมีหน้าต่างหรือโฟกัส
//!
//! ใช้ `ext-data-control-v1` ก่อน (Plasma รุ่นใหม่) แล้วค่อย `wlr-data-control` (รุ่นเก่า)
//! ทั้งสองเหมือนกันทุกอย่างยกเว้นชื่อ จึงสร้างโค้ดจาก macro เดียว

use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex, mpsc as std_mpsc},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    pipe::{PipeFlags, pipe_with},
};
use tokio::sync::mpsc;
use tracing::{debug, warn};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols::ext::data_control::v1::client as ext;
use wayland_protocols_wlr::data_control::v1::client as wlr;

/// ชนิดที่รับได้ เรียงตามที่อยากได้ก่อน
const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "TEXT", "STRING"];
/// ป้ายว่า Loma เป็นคนวาง ใช้กันวนกลับ
const OWN_MIME: &str = "application/x-loma";
const SECRET_MIME: &str = "x-kde-passwordManagerHint";
const FILES_MIME: &str = "text/uri-list";
/// แอปที่ค้างต้องไม่ทำให้ Loma ค้างตาม
const TRANSFER_LIMIT: Duration = Duration::from_secs(3);

pub struct Copied {
    /// ว่างเสมอเมื่อเป็นความลับ
    pub text: String,
    pub sensitive: bool,
}

pub struct Clipboard {
    texts: std_mpsc::Sender<String>,
    wake: Arc<OwnedFd>,
}

impl Clipboard {
    /// ช่องรับจะปิดเมื่อการเชื่อมต่อกับ compositor หลุด
    pub fn start() -> Result<(Self, mpsc::UnboundedReceiver<Copied>)> {
        let connection = Connection::connect_to_env().context("ต่อ Wayland ไม่ได้ ให้รันในเซสชัน KDE Wayland")?;
        let (copies, receiver) = mpsc::unbounded_channel();
        let (texts, inbox) = std_mpsc::channel();
        let wake = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).context("ไม่พบ seat")?;
        let device = if let Ok(manager) =
            globals.bind::<ext::ext_data_control_manager_v1::ExtDataControlManagerV1, _, _>(&qh, 1..=1, ())
        {
            Device::Ext(manager.get_data_device(&seat, &qh, ()), manager)
        } else if let Ok(manager) =
            globals.bind::<wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1, _, _>(&qh, 1..=2, ())
        {
            Device::Wlr(manager.get_data_device(&seat, &qh, ()), manager)
        } else {
            bail!("เดสก์ท็อปนี้ไม่รองรับการเฝ้าคลิปบอร์ด (ไม่มี ext-data-control หรือ wlr-data-control)");
        };
        debug!("clipboard protocol: {}", if matches!(device, Device::Ext(..)) { "ext" } else { "wlr" });
        let mut state = State {
            copies,
            offers: HashMap::new(),
            generation: Arc::new(Mutex::new(0)),
            started: false,
            finished: false,
        };
        // compositor ส่งคลิปบอร์ดปัจจุบันมาก่อน ของเก่านี้ไม่ใช่การก๊อปใหม่ จึงไม่ส่งต่อ
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        state.started = true;
        let wake_reader = wake.clone();
        std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            if let Err(e) = pump(&mut queue, &mut state, &device, &inbox, &wake_reader) {
                warn!("clipboard stopped: {e:#}");
            }
        })?;
        Ok((Self { texts, wake }, receiver))
    }

    pub fn set(&self, text: String) {
        let _ = self.texts.send(text);
        let _ = rustix::io::write(&*self.wake, &1u64.to_ne_bytes());
    }
}

enum Device {
    Ext(
        ext::ext_data_control_device_v1::ExtDataControlDeviceV1,
        ext::ext_data_control_manager_v1::ExtDataControlManagerV1,
    ),
    Wlr(
        wlr::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
        wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    ),
}

impl Device {
    fn set(&self, text: String, qh: &QueueHandle<State>) {
        let text: Arc<str> = text.into();
        match self {
            Device::Ext(device, manager) => {
                let source = manager.create_data_source(qh, text);
                TEXT_MIMES.iter().chain([&OWN_MIME]).for_each(|m| source.offer(m.to_string()));
                device.set_selection(Some(&source));
            }
            Device::Wlr(device, manager) => {
                let source = manager.create_data_source(qh, text);
                TEXT_MIMES.iter().chain([&OWN_MIME]).for_each(|m| source.offer(m.to_string()));
                device.set_selection(Some(&source));
            }
        }
    }
}

struct State {
    copies: mpsc::UnboundedSender<Copied>,
    /// ชนิดข้อมูลของแต่ละข้อเสนอที่ยังไม่รู้ว่าเป็นคลิปบอร์ดหรือการลากคลุม
    offers: HashMap<ObjectId, Vec<String>>,
    /// เลขของคลิปบอร์ดล่าสุด การอ่านที่เสร็จหลังมีของใหม่แล้วจะถูกทิ้ง
    generation: Arc<Mutex<u64>>,
    started: bool,
    finished: bool,
}

fn pump(
    queue: &mut EventQueue<State>,
    state: &mut State,
    device: &Device,
    inbox: &std_mpsc::Receiver<String>,
    wake: &OwnedFd,
) -> Result<()> {
    let qh = queue.handle();
    while !state.finished {
        // ถ้าค้างหลายข้อความ ใช้แค่อันล่าสุด
        if let Some(text) = inbox.try_iter().last() {
            device.set(text, &qh);
        }
        queue.dispatch_pending(state)?;
        queue.flush()?;
        let Some(guard) = queue.prepare_read() else { continue };
        let fd = guard.connection_fd();
        let mut fds = [PollFd::new(&fd, PollFlags::IN), PollFd::new(wake, PollFlags::IN)];
        match poll(&mut fds, None) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
        let (wayland, woken) = (!fds[0].revents().is_empty(), !fds[1].revents().is_empty());
        if woken {
            let _ = rustix::io::read(wake, &mut [0; 8]);
        }
        if wayland {
            guard.read()?;
        }
    }
    bail!("compositor closed the clipboard device")
}

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Ignore,
    Secret,
    Read { mime: &'static str, files: bool },
}

fn plan(mimes: &[String]) -> Plan {
    let has = |wanted: &str| mimes.iter().any(|m| m == wanted);
    if has(OWN_MIME) {
        return Plan::Ignore;
    }
    if has(SECRET_MIME) {
        return Plan::Secret;
    }
    match TEXT_MIMES.into_iter().find(|m| has(m)) {
        Some(mime) => Plan::Read { mime, files: has(FILES_MIME) },
        None => Plan::Ignore,
    }
}

impl State {
    /// `receive` สั่งให้เจ้าของคลิปบอร์ดเขียนข้อมูลลง fd
    fn selection(&mut self, mimes: Option<Vec<String>>, receive: impl FnOnce(&'static str, &OwnedFd)) {
        let generation = {
            let mut latest = self.generation.lock().unwrap();
            *latest += 1;
            *latest
        };
        let Some(mimes) = mimes else { return };
        if !self.started {
            return;
        }
        let (mime, files) = match plan(&mimes) {
            Plan::Ignore => return,
            Plan::Secret => {
                let _ = self.copies.send(Copied { text: String::new(), sensitive: true });
                return;
            }
            Plan::Read { mime, files } => (mime, files),
        };
        let (read_end, write_end) = match pipe_with(PipeFlags::CLOEXEC) {
            Ok(ends) => ends,
            Err(e) => return warn!("pipe failed: {e}"),
        };
        receive(mime, &write_end);
        let (copies, latest) = (self.copies.clone(), self.generation.clone());
        // เธรดแยก เพราะแอปเจ้าของข้อมูลอาจช้า
        std::thread::spawn(move || match read_text(read_end) {
            Ok(text) if files && looks_like_files(&text) => {}
            Ok(text) => {
                let latest = latest.lock().unwrap();
                if *latest == generation {
                    let _ = copies.send(Copied { text, sensitive: false });
                }
            }
            Err(e) => debug!("could not read clipboard: {e}"),
        });
    }
}

/// โปรแกรมจัดการไฟล์ใส่ที่อยู่ไฟล์มาเป็นข้อความด้วย รุ่น 0.1 ยังไม่ส่งไฟล์จึงข้าม
fn looks_like_files(text: &str) -> bool {
    text.starts_with('/') || text.starts_with("file://")
}

fn wait(fd: impl AsFd, flags: PollFlags, deadline: Instant) -> std::io::Result<()> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let left = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos() as i64 };
        match poll(&mut [PollFd::new(&fd, flags)], Some(&left)) {
            Ok(0) => return Err(std::io::ErrorKind::TimedOut.into()),
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

fn read_text(fd: OwnedFd) -> std::io::Result<String> {
    let deadline = Instant::now() + TRANSFER_LIMIT;
    let mut file = File::from(fd);
    let (mut bytes, mut buf) = (Vec::new(), [0; 16 * 1024]);
    loop {
        wait(&file, PollFlags::IN, deadline)?;
        match file.read(&mut buf)? {
            0 => break,
            n => bytes.extend_from_slice(&buf[..n]),
        }
        if bytes.len() > loma_core::MAX_TEXT_BYTES {
            // หยุดอ่าน แกนกลางจะบอกเองว่าใหญ่เกิน จึงไม่ต้องแปลงให้ตรงขอบตัวอักษร
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    // บางแอปรุ่นเก่าปิดท้ายด้วย NUL
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    String::from_utf8(bytes).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "not UTF-8"))
}

fn write_text(fd: OwnedFd, text: Arc<str>) {
    std::thread::spawn(move || {
        let result = (|| {
            rustix::io::ioctl_fionbio(&fd, true)?;
            let deadline = Instant::now() + TRANSFER_LIMIT;
            let mut file = File::from(fd);
            let mut rest = text.as_bytes();
            while !rest.is_empty() {
                match file.write(rest) {
                    Ok(n) => rest = &rest[n..],
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => wait(&file, PollFlags::OUT, deadline)?,
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            debug!("could not hand over clipboard: {e}");
        }
    });
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

macro_rules! data_control {
    ($manager:path, $device:path, $device_mod:path, $offer:path, $offer_mod:path, $source:path, $source_mod:path) => {
        const _: () = {
            use $device_mod as device;
            use $offer_mod as offer;
            use $source_mod as source;

            impl Dispatch<$manager, ()> for State {
                fn event(
                    _: &mut Self,
                    _: &$manager,
                    _: <$manager as Proxy>::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                }
            }

            impl Dispatch<$device, ()> for State {
                fn event(
                    state: &mut Self,
                    _: &$device,
                    event: device::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        device::Event::DataOffer { id } => {
                            state.offers.insert(id.id(), Vec::new());
                        }
                        device::Event::Selection { id } => {
                            let mimes = id.as_ref().and_then(|o| state.offers.remove(&o.id()));
                            state.selection(mimes, |mime, fd| {
                                if let Some(offer) = &id {
                                    offer.receive(mime.into(), fd.as_fd());
                                }
                            });
                            if let Some(offer) = id {
                                offer.destroy();
                            }
                        }
                        // การลากคลุมข้อความไม่ใช่การก๊อป
                        device::Event::PrimarySelection { id: Some(offer) } => {
                            state.offers.remove(&offer.id());
                            offer.destroy();
                        }
                        device::Event::Finished => state.finished = true,
                        _ => {}
                    }
                }

                event_created_child!(State, $device, [device::EVT_DATA_OFFER_OPCODE => ($offer, ())]);
            }

            impl Dispatch<$offer, ()> for State {
                fn event(
                    state: &mut Self,
                    offer: &$offer,
                    event: offer::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    if let offer::Event::Offer { mime_type } = event
                        && let Some(mimes) = state.offers.get_mut(&offer.id())
                    {
                        mimes.push(mime_type);
                    }
                }
            }

            impl Dispatch<$source, Arc<str>> for State {
                fn event(
                    _: &mut Self,
                    source: &$source,
                    event: source::Event,
                    text: &Arc<str>,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        source::Event::Send { mime_type, fd } if mime_type != OWN_MIME => write_text(fd, text.clone()),
                        source::Event::Cancelled => source.destroy(),
                        _ => {}
                    }
                }
            }
        };
    };
}

data_control!(
    ext::ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext::ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext::ext_data_control_device_v1,
    ext::ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext::ext_data_control_offer_v1,
    ext::ext_data_control_source_v1::ExtDataControlSourceV1,
    ext::ext_data_control_source_v1
);
data_control!(
    wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    wlr::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    wlr::zwlr_data_control_device_v1,
    wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    wlr::zwlr_data_control_offer_v1,
    wlr::zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    wlr::zwlr_data_control_source_v1
);

#[cfg(test)]
mod tests {
    use super::*;

    fn plan_of(mimes: &[&str]) -> Plan {
        plan(&mimes.iter().map(|m| m.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn picks_utf8_text_first() {
        assert_eq!(
            plan_of(&["STRING", "text/html", "text/plain;charset=utf-8"]),
            Plan::Read { mime: "text/plain;charset=utf-8", files: false }
        );
        assert_eq!(plan_of(&["image/png"]), Plan::Ignore);
        assert_eq!(plan_of(&[]), Plan::Ignore);
    }

    #[test]
    fn secrets_and_own_text_are_never_read() {
        assert_eq!(plan_of(&["text/plain", SECRET_MIME]), Plan::Secret);
        assert_eq!(plan_of(&["text/plain", OWN_MIME]), Plan::Ignore);
    }

    #[test]
    fn copied_files_are_recognised() {
        assert!(looks_like_files("file:///home/a/รูป.png") && looks_like_files("/home/a/b"));
        assert!(!looks_like_files("https://example.com/"));
    }
}
