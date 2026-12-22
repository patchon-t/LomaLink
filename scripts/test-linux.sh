#!/bin/bash
# ทดสอบ loma สองเครื่องจำลองกับ KWin จริงแบบไม่มีจอ
# ต้องมี kwin_wayland, dbus-run-session และ wl-copy/wl-paste
#   CHROOT=/path     ใช้ KWin จาก root อื่น (เพื่อทดสอบ Plasma คนละรุ่น)
#   WL=/path/bin     ใช้ wl-copy/wl-paste ชุดอื่น (Plasma 6.5+ ต้องใช้ตัวที่รองรับ ext-data-control)
set -u
CHROOT=${CHROOT:-}
WL=${WL:-/usr/bin}
LOMA=$(realpath "${LOMA:-target/debug/loma}")
ROOT=$(mktemp -d "$CHROOT/tmp/loma-e2e.XXXXXX")
PIDS=()
trap 'kill "${PIDS[@]}" 2>/dev/null; wait 2>/dev/null; rm -rf "$ROOT"' EXIT
FAILED=0

side() { # side a คำสั่ง...  รันในสภาพแวดล้อมของเครื่อง a
    local dir=$ROOT/$1; shift
    env -u DISPLAY XDG_RUNTIME_DIR="$dir/run" XDG_DATA_HOME="$dir/data" WAYLAND_DISPLAY=wayland-0 LOMA_LOG=debug,mdns_sd=error "$@"
}
check() { # check ชื่อ ค่าที่ได้ ค่าที่ควรได้
    if [ "$2" == "$3" ]; then echo "ผ่าน     $1"; else echo "ไม่ผ่าน  $1: ได้ '${2:0:80}' ควรเป็น '${3:0:80}'"; FAILED=1; fi
}
until_ok() { for _ in $(seq 100); do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; done; echo "รอนานเกิน: $*"; return 1; }
paste_is() { [ "$(side "$1" timeout 2 "$WL/wl-paste" -n 2>/dev/null)" == "$2" ]; }
arrives() { # arrives ชื่อ เครื่อง ข้อความ
    local start=$(date +%s%3N)
    if until_ok paste_is "$2" "$3"; then echo "ผ่าน     $1 ($(($(date +%s%3N) - start)) ms)"; else echo "ไม่ผ่าน  $1"; FAILED=1; fi
}
daemon() { side "$1" "$LOMA" run 2>>"$ROOT/$1.log" & PIDS+=($!); eval "PID_$1=$!"; until_ok side "$1" "$LOMA" status; }

for s in a b; do
    mkdir -p "$ROOT/$s/run" "$ROOT/$s/data"; chmod 700 "$ROOT/$s/run"
    inner=${ROOT#"$CHROOT"}/$s/run
    ${CHROOT:+chroot "$CHROOT"} env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$inner" QT_QPA_PLATFORM= \
        dbus-run-session -- kwin_wayland --virtual --no-lockscreen --socket wayland-0 >"$ROOT/$s.kwin.log" 2>&1 &
    PIDS+=($!)
done
for s in a b; do until_ok test -S "$ROOT/$s/run/wayland-0" || { tail "$ROOT/$s.kwin.log"; exit 1; }; done
daemon a || { cat "$ROOT/a.log"; exit 1; }
daemon b || { cat "$ROOT/b.log"; exit 1; }
grep -oh "clipboard protocol: .*" "$ROOT/a.log" | head -1

side a "$LOMA" pair >"$ROOT/pair" 2>&1 & PAIR=$!
until_ok grep -q "^LOMA1:" "$ROOT/pair"
grep "^LOMA1:" "$ROOT/pair" | side b "$LOMA" join >/dev/null 2>&1
wait $PAIR; check "จับคู่" "$?" 0

copy() { local s=$1; shift; side "$s" "$WL/wl-copy" "$@"; }
copy a -- "สวัสดีครับ 🐬👨‍👩‍👧"; arrives "ก๊อป a วาง b" b "สวัสดีครับ 🐬👨‍👩‍👧"
copy b -- "ตอบกลับ 🇹🇭"; arrives "ก๊อป b วาง a" a "ตอบกลับ 🇹🇭"
big=$(printf 'ก%.0s' $(seq 80000)); printf %s "$big" | side a "$WL/wl-copy"; arrives "ข้อความยาว 240 KB" b "$big"

copy a -- "ก่อนความลับ"; until_ok paste_is b "ก่อนความลับ"
printf secret | side a "$WL/wl-copy" --type x-kde-passwordManagerHint; sleep 0.7
check "ข้ามความลับ" "$(side b "$WL/wl-paste" -n)" "ก่อนความลับ"
check "a เห็นว่าเป็นความลับ" "$(grep -c 'not shared: Sensitive' "$ROOT/a.log")" 1
shares() { cat "$ROOT"/[ab].log | grep -c "shared [0-9]* bytes"; }
check "ไม่ส่งวน (ก๊อป 4 ครั้ง ส่ง 4 ครั้ง)" "$(shares)" 4

kill "$PID_b"; sleep 0.3; copy a -- "ตอน b ปิด"; daemon b; arrives "เปิด b ใหม่แล้วตามทัน" b "ตอน b ปิด"
check "ไม่มีเนื้อหาใน log" "$(cat "$ROOT"/[ab].log | grep -cE 'สวัสดี|ตอบกลับ|ความลับ|secret')" 0
check "ไฟล์กุญแจอ่านได้คนเดียว" "$(stat -c %a "$ROOT/a/data/loma/identity")" 600
check "ไม่มีคลิปบอร์ดบนดิสก์" "$(grep -rlE 'สวัสดี|ตอบกลับ|ตอน b ปิด' "$ROOT"/[ab]/data | wc -l)" 0

ID=$(side a "$LOMA" status | awk '/^[0-9a-f]{16} /{print $1}'); side a "$LOMA" remove "$ID" >/dev/null; sleep 0.5
copy a -- "หลังถอดเครื่อง"; sleep 0.7
check "ถอดเครื่องแล้วไม่ได้รับ" "$(side b "$WL/wl-paste" -n)" "ตอน b ปิด"
[ $FAILED == 0 ] || { echo "--- a"; tail -15 "$ROOT/a.log"; echo "--- b"; tail -15 "$ROOT/b.log"; }
exit $FAILED
