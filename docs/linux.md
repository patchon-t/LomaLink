# Loma บน Ubuntu (KDE Plasma, Wayland)

## ติดตั้ง
ลงในโฟลเดอร์ของผู้ใช้ ไม่ต้องใช้ sudo รันในโฟลเดอร์ที่มีไฟล์ `loma` และ `loma.service`

    install -Dm755 loma ~/.local/bin/loma
    install -Dm644 loma.service ~/.config/systemd/user/loma.service
    systemctl --user daemon-reload
    systemctl --user enable --now loma

สร้างเองจากโค้ด: `cargo build --release -p loma-linux` ได้ไฟล์ที่ `target/release/loma` ส่วน `loma.service` อยู่ใน `crates/loma-linux/`

## ใช้งาน
- `loma pair` แสดง QR ให้อีกเครื่องสแกน
- `loma status` ดูเครื่องใน Pod
- `loma remove <รหัส>` ถอดเครื่อง
- `journalctl --user -u loma -f` ดูการทำงาน บันทึกเฉพาะขนาดข้อความ ไม่มีเนื้อหา

ถ้าเปิดไฟร์วอลล์ ufw ไว้ ต้องเปิดพอร์ตให้เครื่องใน LAN: TCP 47823 และ UDP 5353 (mDNS)

## ถอนการติดตั้ง
    systemctl --user disable --now loma
    rm ~/.local/bin/loma ~/.config/systemd/user/loma.service

กุญแจและรายชื่อ Pod อยู่ที่ `~/.local/share/loma` ลบด้วยถ้าไม่ใช้แล้ว

## พฤติกรรมที่ควรรู้
- ไม่ส่งข้อความที่โปรแกรมเก็บรหัสผ่านติดป้าย `x-kde-passwordManagerHint` และไม่อ่านเนื้อหาเลย
- ไม่ส่งไฟล์หรือรูป ก๊อปไฟล์ใน Dolphin จึงไม่เกิดอะไร
- สิ่งที่อยู่ในคลิปบอร์ดก่อนเปิดโปรแกรมจะไม่ถูกส่ง
- รองรับเฉพาะเดสก์ท็อปที่มี `ext-data-control-v1` หรือ `wlr-data-control` GNOME ใช้ไม่ได้

## ทดสอบ
`scripts/test-linux.sh` จำลองสองเครื่องกับ KWin จริงแบบไม่มีจอ ผ่านแล้วกับ KWin 5.27 (wlr) และ 6.6.4 (ext)
ยังไม่ได้ทดสอบร่วมกับ Klipper ซึ่งทำงานใน plasmashell
