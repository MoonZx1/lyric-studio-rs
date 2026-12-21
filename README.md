# Lyric Studio RS (`lyric-studio-rs`)

เวอร์ชันเขียนใหม่ด้วย **Rust** จาก `discord-lyric-status` — เป็น **Single Binary** ที่เบา ประหยัดแบต ไม่ต้องลง Node.js หรือไลบรารีระบบเพิ่ม รองรับ **Windows 11, Linux และ macOS** พร้อม **Ratatui TUI (Retro-Future)** และ **Web Dashboard (`Lyric Studio`)** ที่ฝังมาในไฟล์เดียว

> **Disclaimer:** โหมด `LOCAL RPC` ใช้งานผ่าน Discord IPC อย่างเป็นทางการโดยไม่ต้องใช้ User Token ส่วนโหมด `STABLE` / `DIRECT` / `HYBRID` ใช้ Discord User Token เพื่อการศึกษาและใช้งานส่วนตัว โปรดใช้งานอย่างระมัดระวังเนื่องจาก selfbot ไม่ได้อยู่ภายใต้การรองรับอย่างเป็นทางการของ Discord Terms of Service

---

## ✨ ฟีเจอร์หลัก

- **จับเพลงและคุมเพลงข้าม OS (Windows 11 / Linux / macOS):**
  - **Windows 11:** ใช้ WinRT SMTC (`GlobalSystemMediaTransportControls`) รองรับ Spotify, Apple Music, YouTube Music, Chrome, Edge, Brave, Firefox พร้อมคำนวณตำแหน่งเวลาแบบ smooth interpolation
  - **Linux:** ใช้ MPRIS2 ผ่าน D-Bus (`zbus` pure Rust) รองรับ Spotify, Cider, YouTube/YT Music บนเบราว์เซอร์, VLC, mpv
  - **macOS:** รองรับ Apple Music, Spotify, YouTube Music App, เบราว์เซอร์ (Chrome / Brave / Edge / Arc / Safari) และ MediaRemote
- **4 โหมดการซิงค์ Discord (Dual Backend):**
  - **`LOCAL RPC` (ไม่ต้องใช้ Token):** เชื่อมต่อ Discord Desktop App ผ่าน IPC แสดงการ์ด `Listening to ...` พร้อมปกอัลบั้มและแถบเวลา
  - **`STABLE` (`STATUS`):** ซิงค์เนื้อเพลงขึ้น Custom Status
  - **`DIRECT` (`EXTREME`):** ซิงค์ขึ้น Rich Presence (`LISTENING`) ผ่าน Discord Gateway
  - **`HYBRID`:** แสดงทั้งการ์ด Rich Presence และเนื้อเพลงบน Custom Status พร้อมกัน
- **เนื้อเพลง & แคช SQLite ในตัว:** ดึงจาก **LRCLIB** (fallback ไป **Genius API**) + แคชใน `lyrics_cache.db` (bundled SQLite)
- **แปลไทย & Offline Romaji:** แปลเนื้อเพลงเป็นภาษาไทยแบบ chunk-aligned และแปลง Kanji/Kana ญี่ปุ่นเป็น Romaji แบบออฟไลน์ด้วย `lindera` (ฝังพจนานุกรม IPADIC ในตัว) + `wana_kana`
- **Smart Vibe, Emoji Engine & ตัดคำไทย:** วิเคราะห์อารมณ์เพลง 6 แบบ (`dark`, `sad`, `romantic`, `hype`, `dreamy`, `chill`) รองรับ EN / TH / JP / KR + ตัดคำไทยด้วย `icu_segmenter` (แทรก ZWSP ให้ขึ้นบรรทัดสวยบน Discord)
- **แต่งข้อความครบชุด:** ฟอนต์ Unicode 10 แบบ (ค่าเริ่มต้น `Soft Italic`) + สไตล์ท่อนดนตรี Intro/Solo/Outro 5 แบบ (`Auto`, `Cat`, `Wave`, `Dark`, `Vinyl`)
- **Ratatui TUI (ไม่กระพริบ) & Embedded Web Dashboard (`http://localhost:3000`):** ดูดสีธีมจากปกอัลบั้มอัตโนมัติ, Cover/Vinyl/YouTube Embed, ปรับ Sync Offset (`-5s` ถึง `+5s`), คุมเพลง Play/Pause/Prev/Next ผ่าน WebSocket

---

## 🚀 วิธีติดตั้งและรัน

### วิธีที่ 1: สคริปต์ติดตั้งอัตโนมัติ (แนะนำสำหรับผู้ใช้ทั่วไป)
- **Windows 11 (PowerShell):**
  ```powershell
  irm https://raw.githubusercontent.com/MoonZx1/lyric-studio-rs/main/scripts/install.ps1 | iex
  ```
  *(ดาวน์โหลด `.exe` จาก Releases หรือ build อัตโนมัติ, ช่วยสร้าง `.env`, และสร้างปุ่ม `Start Lyric Studio.bat` บน Desktop)*
- **macOS / Linux:**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/MoonZx1/lyric-studio-rs/main/scripts/install.sh | bash
  ```

### วิธีที่ 2: คอมไพล์เองจากซอร์สโค้ด
1. ตั้งค่าไฟล์ `.env` (ไม่บังคับถ้าใช้โหมด `LOCAL RPC`):
   ```bash
   cp .env.example .env
   ```

| ตัวแปร | จำเป็น | คำอธิบาย |
| :--- | :---: | :--- |
| `DISCORD_TOKEN` | ไม่จำเป็น* | Discord User Token (*จำเป็นเฉพาะโหมด `STABLE` / `DIRECT` / `HYBRID`; หากไม่ใส่จะใช้โหมด `LOCAL RPC` ได้เลย) |
| `DISCORD_APP_ID` | ไม่จำเป็น | Discord Application ID สำหรับ Rich Presence / Local RPC (ค่าเริ่มต้น `1584533572256268310`) |
| `GENIUS_ACCESS_TOKEN` | ไม่จำเป็น | Genius API Token สำหรับ fallback เมื่อหาใน LRCLIB ไม่พบ |
| `LYRIC_OFFSET` | ไม่จำเป็น | ค่าชดเชยเวลาเนื้อเพลงเริ่มต้น (ms, ค่าเริ่มต้น `0`) |
| `WEB_PORT` | ไม่จำเป็น | พอร์ตของ Web Dashboard (ค่าเริ่มต้น `3000`) |

2. คอมไพล์และรัน (ได้ไฟล์เดี่ยวที่ `target/release/lyric-studio-rs` หรือ `.exe` บน Windows):
   ```bash
   cargo build --release
   cargo run --release
   ```
   *(หมายเหตุสำหรับผู้พัฒนาบน **Windows 11 ARM64**: หาก build จากซอร์สเองต้องมี `LLVM` (`winget install LLVM.LLVM`) คู่กับ VS C++ Build Tools เพื่อให้ `ring` / `aws-lc-sys` คอมไพล์ ARM64 crypto ได้)*

### 3. CLI Flags (ตัวเลือกเสริม)
```bash
# เริ่มโหมด Local RPC ทันทีโดยไม่ต้องกดเลือกหน้าแรก
lyric-studio-rs --mode rpc

# รันโหมด Hybrid บนพอร์ต 3030 พร้อมตั้ง offset +200ms
lyric-studio-rs --mode hybrid --port 3030 --offset 200

# รันแบบไม่มี TUI (แสดง log ธรรมดา) และปิดแจ้งเตือนเดสก์ท็อป
lyric-studio-rs --mode rpc --headless --no-notify
```

*(บน macOS หากใช้ YouTube บน Safari ให้เปิด `Safari > Develop > Allow JavaScript from Apple Events`)*

---

## 📋 ประวัติการเปลี่ยนแปลง & บั๊กที่แก้ไข

ดูรายละเอียดทั้งหมดได้ใน [CHANGELOG.md](./CHANGELOG.md)

---

## ⌨️ คีย์ลัดใน Terminal (รองรับแป้นไทยเกดมณี)

| ปุ่ม | การทำงาน |
| :--- | :--- |
| `1` / `2` / `3` / `4` (หรือ `ๅ` / `/` / `-` / `ภ`) | เลือกโหมดตอนเริ่มต้น (`STABLE` / `DIRECT` / `HYBRID` / `LOCAL RPC`) |
| `M` หรือ `ท` | สลับโหมดการซิงค์ระหว่างทำงาน |
| `+` / `-` (หรือ `ช` / `ข`) | ปรับ Lyric Offset ทีละ `±100ms` |
| `Q` หรือ `ๆ` หรือ `Esc` / `Ctrl+C` | ออกจากโปรแกรมอย่างปลอดภัย |

---

## 🧪 ทดสอบโค้ด

```bash
cargo test
```
