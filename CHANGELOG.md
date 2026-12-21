# Changelog

บันทึกการเปลี่ยนแปลง ฟีเจอร์ใหม่ และบั๊กที่พบพร้อมวิธีแก้ไขทั้งหมดของ `lyric-studio-rs`

---

## [1.0.2] — 2026-12-21

### ✨ Changed & Improved
- **Official Project Discord App ID:** เปลี่ยนค่าเริ่มต้น `DISCORD_APP_ID` เป็น Application ID ของโปรเจกต์ `lyric-studio-rs` เอง (`1584533572256268310`) ให้การ์ดโหมด `LOCAL RPC` แสดงชื่อแอปของเราเองแทนชื่อแอปเดิม
- **Web Dashboard Resilient Binding (`src/web/mod.rs`):**
  - รองรับ dual-stack loopback ทั้ง IPv4 (`127.0.0.1`) และ IPv6 (`[::1]`) เพื่อไม่ให้ `http://localhost:3000` บน Windows 11 Chrome/Edge ติดปัญหา IPv6/IPv4
  - เพิ่ม auto-fallback port (`port..=port+10`) พร้อมแสดงพอร์ตจริง (หรือแจ้ง error ชัดเจน) บน TUI เมื่อพอร์ต `3000` ถูกใช้งานอยู่

---

## [1.0.1] — 2026-12-21

### ✨ Added
- **Windows 11 Verification & Build:** ทดสอบคอมไพล์ `cargo test` (`21/21 passed`) และ build เป็น Single Executable (`lyric-studio-rs.exe`, 57.7 MB) พร้อมทดสอบรันจริงบน Windows 11 ARM64 (24H2) สำเร็จครบถ้วน (Web Dashboard, Local RPC, Offline Romaji IPADIC)
- **Setup Scripts (`scripts/`):**
  - `scripts/install.ps1` — ตัวช่วยติดตั้งบน Windows 11 อัตโนมัติ (ดาวน์โหลด `.exe` จาก GitHub Releases หรือ build จากซอร์ส, ช่วยสร้างไฟล์ `.env` ทีละขั้น, และสร้างปุ่ม `Start Lyric Studio.bat` บน Desktop)
  - `scripts/install.sh` — ตัวช่วยติดตั้งบน macOS / Linux อัตโนมัติพร้อม wizard ตั้งค่า `.env`
- **Security Hardening:**
  - ป้องกัน **CSWSH (Cross-Site WebSocket Hijacking)** บน endpoint `/ws` ด้วยการตรวจ `Origin` header ให้รับเฉพาะ `localhost` / `127.0.0.1` / `[::1]` พร้อม unit test (`test_ws_origin_blocks_cswsh`)
  - ลดสิทธิ์ GitHub Actions ใน `.github/workflows/release.yml` แบบ Least Privilege (`contents: read` ระดับ workflow, `contents: write` เฉพาะ job `release`)
  - ตรวจ `http(s)://` และ escape URL ก่อนใส่ใน CSS `backgroundImage` บน `assets/index.html`
  - ซ่อนค่า `DISCORD_TOKEN` และ `GENIUS_ACCESS_TOKEN` เป็น `[REDACTED]` ใน `Debug` ของ `AppConfig`
  - เพิ่ม `.env.*` และ `!.env.example` ใน `.gitignore`

### 🐛 Bugs Found & Fixed
- **Windows 11 (`Cargo.toml` — `windows` crate):**
  - *อาการ:* คอมไพล์ฝั่ง Windows ไม่ผ่าน `E0599: no method named GetSessions found for GlobalSystemMediaTransportControlsSessionManager`
  - *สาเหตุ:* ขาด feature `"Foundation_Collections"` ใน dependency `windows` (`IVectorView`)
  - *วิธีแก้:* เพิ่ม `"Foundation_Collections"` ใน `[target.'cfg(target_os = "windows")'.dependencies]` — แก้แล้ว `cargo test` ผ่าน **21/21** และ build release `.exe` ผ่าน 0 warnings
- **Windows ARM64 Build Requirement (Documentation):**
  - *อาการ:* บน Windows 11 ARM64 การคอมไพล์จากซอร์สติด error ของ `aws-lc-sys` / `ring` เพราะ MSVC `cl.exe` ไม่รองรับ ARM64 `.S` assembly
  - *วิธีแก้:* ระบุหมายเหตุใน `README.md` และ `scripts/install.ps1` ให้ลง `LLVM` (`clang` / `clang-cl`) เมื่อคอมไพล์จากซอร์สบน Windows ARM64 (ผู้ใช้ทั่วไปที่โหลด `.exe` สำเร็จรูปไม่ต้องติดตั้งอะไรเพิ่ม)
- **macOS Browser Detection (`src/media/macos.rs`):**
  - *อาการ:* เปิดเพลง YouTube ใน Safari / Chromium บน macOS แล้ว TUI ขึ้น `SYSTEM IDLE`
  - *สาเหตุ:* `BROWSER_JS` ไม่ได้ escape เครื่องหมาย `\` เป็น `\\` ก่อนฝังเข้าสตริง AppleScript ทำให้ regex `/^\(\d+\)\s*/` เกิด AppleScript syntax error และ `System Events` อาจไม่ได้รับสิทธิ์ Automation
  - *วิธีแก้:* เพิ่ม `escape_applescript_string()` (escape ทั้ง `\` และ `"` พร้อม unit test), เปลี่ยนการเช็กแอปเป็น `ps -axo comm` จับ `/{App}.app/` แม่นยำไม่ต้องขอสิทธิ์ `System Events`, เพิ่มรองรับ `YouTube Music` บนเว็บ และเพิ่มคำสั่งควบคุม Play/Pause/Prev/Next ให้ Safari
- **Thai Negated-Love Emoji Anti-Repeat (`src/styling/emoji_engine.rs`):**
  - *อาการ:* ประโยคอกหักภาษาไทยอย่าง `"ฉันไม่รักเธอแล้ว"` เมื่อเล่นต่อจากท่อนอกหักถูกระบบ anti-repeat (เกณฑ์ 75%) สลับไปเลือก `❤️` แทน `💔`
  - *สาเหตุ:* คำว่า `"รักเธอ"` (11) + `"รัก"` (6) รวมกันได้ 17 คะแนน ซึ่งเกิน 75% ของกฎ `"ไม่รัก"` เดิม
  - *วิธีแก้:* แยกกฎปฏิเสธความรักภาษาไทย (`ไม่รัก|หมดรัก|ไม่เคยรัก`) ให้มีน้ำหนัก `25.0` พร้อม unit test (`test_negation_beats_love`)

---

## [1.0.0] — 2026-12-21

### 🚀 Initial Release (Rust Rewrite from `discord-lyric-status`)
- เขียนใหม่ทั้งหมดด้วย **Rust (Edition 2024)** เป็น Single Binary (ฝัง Web Dashboard HTML, SQLite3, IPADIC, ICU4X ไว้ในไฟล์เดียว)
- รองรับ Media Backend ครบ 3 OS: **Windows 11** (WinRT SMTC + smooth position interpolation), **Linux** (MPRIS2 over D-Bus via `zbus`), **macOS** (AppleScript + MediaRemote control)
- **Dual Discord Backend:** รองรับทั้งโหมด `LOCAL RPC` (Official IPC ไม่ต้องใช้ Token) และโหมดเดิม `STABLE` / `DIRECT` / `HYBRID`
- **Ratatui TUI (Retro-Future):** ไม่กระพริบ, 6 ASCII animations, คีย์ลัดแป้นพิมพ์ไทยเกดมณี, และ CLI flags (`--mode`, `--port`, `--offset`, `--headless`, `--no-notify`)
- **Web Dashboard (`Lyric Studio`):** `axum` + Native WebSocket (`/ws`), ดูดสีปกอัลบั้มแบบ pure Rust (HSL Vibrant), Cover/Vinyl/YouTube Embed, Sync Offset, แปลไทย chunk-aligned, Offline Romaji (`lindera` + `wana_kana`), ตัดคำไทย ZWSP (`icu_segmenter`), ฟอนต์ Unicode 10 แบบ, และ Break Styles 5 แบบ
