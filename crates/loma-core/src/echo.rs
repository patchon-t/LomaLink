use std::collections::VecDeque;

use crate::{
    DeviceId,
    message::{ClipText, Event, Stamp},
};

/// จำกัดขนาดเพราะ Android ส่งข้อมูลข้ามโปรเซสได้จำกัด
pub const MAX_TEXT_BYTES: usize = 256 * 1024;

/// เวลาที่ยอมรับว่ารายงานจากคลิปบอร์ดคือเสียงสะท้อนของข้อความที่เราเพิ่งวาง
const ECHO_WINDOW_MS: u64 = 10_000;
/// กันนาฬิกาที่เพี้ยนหนักหรือค่าที่จงใจส่งมาให้ลำดับค้าง
const MAX_CLOCK_SKEW_MS: u64 = 365 * 24 * 3600 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOutcome {
    Shared,
    Sensitive,
    Empty,
    TooLarge,
    /// ตรงกับข้อความปัจจุบันหรือเป็นข้อความที่ Loma เพิ่งวางเอง
    Duplicate,
}

/// ตรรกะล้วนของ Echo ไม่ยุ่งกับเครือข่าย เก็บเหตุการณ์ล่าสุดในหน่วยความจำเท่านั้น
pub(crate) struct Echo {
    me: DeviceId,
    clock: u64,
    latest: Option<Event>,
    /// ข้อความที่สั่งวางไปแล้ว แต่ยังไม่เห็นรายงานกลับมา
    applied: VecDeque<(u64, ClipText)>,
}

impl Echo {
    pub fn new(me: DeviceId) -> Self {
        Self { me, clock: 0, latest: None, applied: VecDeque::new() }
    }

    pub fn latest(&self) -> Option<&Event> {
        self.latest.as_ref()
    }

    pub fn local_copy(&mut self, text: String, sensitive: bool, now: u64) -> (CopyOutcome, Option<Event>) {
        if sensitive {
            return (CopyOutcome::Sensitive, None);
        }
        if text.is_empty() {
            return (CopyOutcome::Empty, None);
        }
        if text.len() > MAX_TEXT_BYTES {
            return (CopyOutcome::TooLarge, None);
        }
        let text = ClipText(text);
        self.applied.retain(|(at, _)| now.saturating_sub(*at) <= ECHO_WINDOW_MS);
        if let Some(i) = self.applied.iter().position(|(_, t)| *t == text) {
            // รายงานมาตามลำดับ ตัวที่เก่ากว่านี้จึงไม่มาแล้ว
            self.applied.drain(..=i);
            return (CopyOutcome::Duplicate, None);
        }
        if self.latest.as_ref().is_some_and(|e| e.text == text) {
            return (CopyOutcome::Duplicate, None);
        }
        // ผู้ใช้ก๊อปเองแล้ว รายงานของข้อความก่อนหน้าจะไม่มาอีก
        self.applied.clear();
        self.clock = now.max(self.clock + 1);
        let event = Event { stamp: Stamp { clock: self.clock, origin: self.me }, text };
        self.latest = Some(event.clone());
        (CopyOutcome::Shared, Some(event))
    }

    /// คืนข้อความที่ต้องวาง ถ้าเหตุการณ์นี้ใหม่กว่าที่มีอยู่
    pub fn remote(&mut self, event: Event, now: u64) -> Option<ClipText> {
        let Event { stamp, ref text } = event;
        if text.0.is_empty()
            || text.0.len() > MAX_TEXT_BYTES
            || stamp.clock > now.saturating_add(MAX_CLOCK_SKEW_MS)
            || self.latest.as_ref().is_some_and(|e| e.stamp >= stamp)
        {
            return None;
        }
        self.clock = self.clock.max(stamp.clock);
        let same = self.latest.as_ref().is_some_and(|e| e.text == *text);
        let text = text.clone();
        self.latest = Some(event);
        if same {
            return None;
        }
        self.applied.push_back((now, text.clone()));
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);

    fn copy(e: &mut Echo, text: &str, now: u64) -> Event {
        let (outcome, event) = e.local_copy(text.into(), false, now);
        assert_eq!(outcome, CopyOutcome::Shared);
        event.unwrap()
    }

    fn outcome(e: &mut Echo, text: &str, now: u64) -> CopyOutcome {
        e.local_copy(text.into(), false, now).0
    }

    #[test]
    fn pasted_text_is_not_sent_back() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        let ev = copy(&mut a, "สวัสดี 🐬", 100);
        assert_eq!(b.remote(ev, 100).unwrap().0, "สวัสดี 🐬");
        assert_eq!(outcome(&mut b, "สวัสดี 🐬", 150), CopyOutcome::Duplicate);
        assert_eq!(outcome(&mut b, "สวัสดี 🐬", 90_000), CopyOutcome::Duplicate);
    }

    #[test]
    fn late_reports_of_two_quick_pastes_are_ignored() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        let (x, y) = (copy(&mut a, "x", 100), copy(&mut a, "y", 101));
        b.remote(x, 100);
        b.remote(y, 101);
        assert_eq!(outcome(&mut b, "x", 102), CopyOutcome::Duplicate);
        assert_eq!(outcome(&mut b, "y", 103), CopyOutcome::Duplicate);
        assert_eq!(b.latest().unwrap().text.0, "y");
    }

    #[test]
    fn user_can_copy_an_older_text_again() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        b.remote(copy(&mut a, "x", 100), 100);
        // ระบบที่ไม่รายงานข้อความที่วางเอง เช่น Android
        copy(&mut b, "y", 200);
        copy(&mut b, "x", 300);
    }

    #[test]
    fn simultaneous_copies_converge() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        let (ea, eb) = (copy(&mut a, "from a", 100), copy(&mut b, "from b", 100));
        a.remote(eb, 101);
        b.remote(ea, 101);
        assert_eq!(a.latest(), b.latest());
    }

    #[test]
    fn slow_clock_can_still_win_after_seeing_newer_event() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        b.remote(copy(&mut a, "x", 1_000_000), 10);
        let reply = copy(&mut b, "y", 20);
        assert_eq!(a.remote(reply, 1_000_001).unwrap().0, "y");
    }

    #[test]
    fn old_and_repeated_events_are_ignored() {
        let (mut a, mut b) = (Echo::new(A), Echo::new(B));
        let (x, y) = (copy(&mut a, "x", 100), copy(&mut a, "y", 200));
        assert!(b.remote(y.clone(), 200).is_some());
        assert!(b.remote(y, 201).is_none());
        assert!(b.remote(x, 202).is_none());
    }

    #[test]
    fn absurd_clock_is_rejected() {
        let mut b = Echo::new(B);
        let event = Event { stamp: Stamp { clock: u64::MAX, origin: A }, text: ClipText("x".into()) };
        assert!(b.remote(event, 100).is_none());
        copy(&mut b, "y", 200);
    }

    #[test]
    fn sensitive_empty_and_oversized_stay_local() {
        let mut a = Echo::new(A);
        assert_eq!(a.local_copy("รหัสผ่าน".into(), true, 1), (CopyOutcome::Sensitive, None));
        assert_eq!(outcome(&mut a, "", 1), CopyOutcome::Empty);
        assert_eq!(outcome(&mut a, &"x".repeat(MAX_TEXT_BYTES + 1), 1), CopyOutcome::TooLarge);
        assert!(a.latest().is_none());
        copy(&mut a, &"x".repeat(MAX_TEXT_BYTES), 1);
    }
}
