# Ringkasan Pengembangan AptiScan v2 (Rust + Angular 22)

Dokumen ini merangkum seluruh pekerjaan yang telah diselesaikan pada repositori **AptiScan** (branch `aptiscan`) — mulai dari rewrite arsitektur `baarai/artex` ke **Rust (Tokio + Axum 0.8 + Embedded SQLite WAL)** dan **Angular 22.3 (2025 style guide, Zoneless, Signals, tanpa suffix `.component`/`.service`)**, hingga implementasi penuh **AptiScan v2 (6 Fitur Utama + UI Modern Light/Dark + Interactive Live Browser + Stabilitas Multi-LLM)**.

---

## 1. Arsitektur Inti (AptiScan v1 → v2)

```text
[Angular 22.3 UI (:8787)]  ◄── REST + SSE Live Stream ──►  [Axum 0.8 + Tokio Rust Engine]
   ├── Overview (Progress 0–100%, KPI, Severity, SSE)          ├── Dual-Graph SQLite WAL (Asset + Exploration)
   ├── Scans & Browser Studio                                  ├── Multi-LLM Pool (Failover + Rotation + Cooldown)
   │    ├── 🗺️ Visual Dual-Graph + Hint                        ├── 5 Trust Boundaries (Nonce, Argv Gate, Scope,
   │    ├── 🖥️ Interactive Playwright Live Browser             │     Egress Noise Governor, AES-256-GCM Vault)
   │    ├── 🔑 Multi-Role Test Accounts & Access Matrix        ├── Recording Proxy (:8788) + Evidence Store + Replay
   │    ├── 🔌 Dev Server SSH (Path-Jailed Greybox)            ├── Wire & Race Engine (Raw HTTP/1.1 + Last-Byte Sync)
   │    └── 📜 Live Activity (Total Count + Timestamps)        ├── Playwright Browser Sidecar (:8789)
   ├── Results, Code Patches & Safety                          └── Pure-Rust SSH/SFTP Client (russh + similar)
   │    ├── 🛡️ Findings + GitLab-Style Red/Green Diff
   │    │     (Unified & Split + Accept/Retest/Rollback)
   │    ├── 🌐 HTTP Traffic & Replay
   │    └── 🔐 Approvals & Safety Rules
   └── Skills & Setup
        ├── 📚 10 OWASP WSTG v4.2 / BSSN + Custom Skills
        ├── 🤖 AI Engine (Groq / Gemini / OpenRouter / Ollama)
        ├── 🚦 Scan Speed (Egress Noise Profile)
        └── 🧪 Pro Lab (Raw HTTP & Race Condition)
```

---

## 2. Daftar 6 Fitur Utama AptiScan v2 yang Selesai Dibangun

### Fitur 1 — Vault Kredensial Testing Multi-Role (`task_credentials`)
- **Backend**: Tabel SQLite `task_credentials` dengan enkripsi **AES-256-GCM** per kolom (`password`, `auth_header`, `cookies`) menggunakan AAD terikat (`src/db/mod.rs`).
- **REST API**: `GET/POST /api/tasks/{id}/credentials`, `DELETE /api/credentials/{id}`.
- **Tool Agent**: `list_task_credentials` (tanpa membocorkan password mentah ke LLM) & `auth_login` (login otomatis form/JSON dan menyimpan session cookie / Bearer token terenkripsi).
- **UI**: **Scans & Browser → Tab 🔑 Test Accounts** (`Admin`, `Operator`, `User A`, `User B`, dst.).

### Fitur 2 — Autonomous Playwright / Chromium Browser + Interactive Take-Over
- **Sidecar Playwright**: `browser-agent/server.mjs` (`playwright-core`) dengan auto-detect Google Chrome / Microsoft Edge lokal + client Rust `src/browser/mod.rs` (auto-spawn pada port `127.0.0.1:8789`).
- **Tool Agent**: `browser_navigate` (otomatis *auto-harvest* endpoint XHR/Fetch SPA ke **Asset Graph**), `browser_snapshot` (ringkasan elemen interaktif `[e1]..[eN]` hemat token), `browser_click`, dan `browser_fill` (mendukung `credential_id` agar password tidak tampil ke LLM).
- **Interactive Live Browser UI & Take-Over**:
  - **Klik, scroll, ketik teks, `Enter`/`Tab`/`Backspace`, dan tombol `←` `→` `↻`** langsung pada layar Chromium di UI (`POST /api/tasks/{id}/browser/interact`).
  - **✋ Pause AI / Take-Over**: menjeda kendali AI agar operator bisa berinteraksi langsung (misal login manual / OTP / CAPTCHA).
  - **🪟 Buka Jendela Chrome Asli** (`POST /api/tasks/{id}/browser/headed`): membuka jendela Chrome Desktop Windows sungguhan dengan sesi/cookie yang tersinkron ke AI!

### Fitur 3 — Detektor Otomatis Role Bypass & IDOR (`identity_diff`)
- **Backend**: `run_identity_diff_for_task` (`src/agent/tools.rs`) + endpoint `POST /api/tasks/{id}/identity-diff`.
- **Cara Kerja**: Mengirim 1 endpoint target sekaligus sebagai **Guest (tanpa login)** dan seluruh **Role Terdaftar**, lalu membandingkan HTTP status, ukuran body, dan SHA-256 hash respons untuk mendeteksi kebocoran Guest (`200 OK`) atau respon identik lintas role (indikasi BOLA/IDOR/BFLA).
- **UI**: **Access Control Matrix** dengan badge warna status di Tab **🔑 Test Accounts**.

### Fitur 4 — 10 Standar OWASP WSTG v4.2 / BSSN Skills + Custom Skills Manager
- **10 Modul Standar** di folder `skills/` (otomatis ter-seed ke SQLite saat startup):
  1. `01-recon-info-gathering.md` — Reconnaissance & Information Gathering
  2. `02-config-deployment.md` — Configuration, Headers & Deployment Security
  3. `03-auth-session.md` — Authentication & Session Management
  4. `04-access-control-idor.md` — Authorization, IDOR/BOLA & Privilege Escalation
  5. `05-injection-sqli-cmdi.md` — Server-Side Injection (SQLi, CMDi, SSTI, XXE)
  6. `06-xss-client-side.md` — Cross-Site Scripting (XSS) & Client-Side Security
  7. `07-file-upload-path.md` — File Upload & Path Traversal / LFI
  8. `08-api-security.md` — REST/GraphQL API Security (OWASP API Top 10)
  9. `09-business-logic-race.md` — Business Logic & Race Conditions (`race_http`)
  10. `10-cryptography-wire.md` — Cryptography, TLS & HTTP Wire Smuggling
- **UI Custom Skills Manager**: **Skills & Setup → 📚 Skills & Playbooks** — tambah skill baru, edit Markdown, filter kategori, aktifkan/nonaktifkan, atau hapus. Worker membaca panduan lewat tool `read_skill`.

### Fitur 5 — Remote Dev Server SSH/SFTP Greybox Code Scanner
- **Pure-Rust SSH/SFTP** (`russh` + `russh-sftp` + `similar` di `src/ssh/mod.rs`): tanpa dependensi binary SSH eksternal.
- **Keamanan Berlapis**:
  - Kredensial SSH (`password` atau `private_key`) terenkripsi **AES-256-GCM**.
  - **Strict Path Jail** (`sanitize_remote_path`): mengunci seluruh baca/tulis hanya di dalam `app_root_path` (memblokir `..`, null byte, dan path escape).
  - **AI Remediation Agent** (`src/agent/remediation.rs`): hanya diberi tool *read-only* (`remote_search_code`, `remote_read_file`, `propose_code_patch`) — **tidak pernah** mengubah file tanpa klik persetujuan programmer.
- **UI**: **Scans & Browser → Tab 🔌 Dev Server SSH** (+ tombol **🧪 Tes Koneksi SSH**).

### Fitur 6 — GitLab-Style Red/Green Code Diff + 1-Klik Accept, Auto-Retest & Rollback
- **Visual Diff Viewer** di **Results & Patches → 🛡️ Findings & Code Patches** (`findings.html`, `styles.css`):
  - Mendukung mode **Unified** dan **Split (Side-by-Side)** lengkap nomor baris lama/baru dengan warna latar **merah (`-`)** untuk kode lama dan **hijau (`+`)** untuk perbaikan.
- **Aksi 1-Klik**:
  - **🔧 Analisis Kode & Buat Patch (SSH)** (`POST /api/findings/{id}/generate-patch`)
  - **✅ Accept & Apply** (`POST /api/patches/{id}/apply`) — otomatis membuat backup `*.aptiscan.bak` dan opsional Git branch `aptiscan/fix-*` sebelum menerapkan patch.
  - **🧪 Auto-Retest** (`POST /api/patches/{id}/retest`) — memutar ulang traffic PoC terikat; jika kini ditolak (`HTTP 4xx`), status temuan otomatis diperbarui menjadi `fixed` (`verified_fixed`).
  - **↩ Rollback** (`POST /api/patches/{id}/rollback`) — mengembalikan file asli dari backup.
  - **📋 Copy Diff** — menyalin unified diff ke clipboard.

---

## 3. Perombakan UI/UX & Observabilitas

- **Light / Dark Mode Toggle** (`☀️ Light` / `🌙 Dark`) persisten di sidebar (`styles.css`, `app.ts`) dengan variabel CSS kontras tinggi.
- **Real Scan Progress (`0%–100%`) & Fase Audit** (`compute_task_progress` di `src/db/mod.rs`) tampil di **Overview**, kartu **Daftar Scan**, dan banner detail scan.
- **Navigasi Sederhana (4 Menu Utama)** ramah pemula namun mendukung seluruh fitur Pro:
  1. `Overview` (`/dashboard`)
  2. `Scans & Browser` (`/tasks`)
  3. `Results & Patches` (`/findings`)
  4. `Skills & Setup` (`/settings`)
- **Live Activity Total + Timestamp**: menampilkan jumlah total seluruh aktivitas di SQLite (tidak lagi mentok di angka `200`), nomor `#ID`, dan jam `HH:mm:ss` lokal.
- **Goal Templates 1-Klik** + **Edit/Delete Scan** + **Edit/Delete AI Provider** + **Fetch Models** otomatis.

---

## 4. Perbaikan Bug Penting Selama Pengujian Nyata

1. **Auto-Resume Running Tasks on Startup** (`src/agent/engine.rs`, `src/main.rs`): task yang berstatus `running` saat daemon restart kini otomatis dilanjutkan loop Planner/Worker-nya, dan error rate-limit sementara (`429`/`503`) mengembalikan intent ke antrean `open` (tidak lagi `blocked` permanen).
2. **Windows `bash_exec` Fix** (`src/agent/tools.rs`, `src/agent/prompts.rs`): otomatis mendeteksi dan memakai **Git Bash** di Windows (`C:\Program Files\Git\bin\bash.exe`) sehingga perintah `curl`, `&&`, `/tmp`, dan pipe tidak lagi error PowerShell `Invoke-WebRequest`; fallback PowerShell melepas alias `curl`. Worker juga diarahkan mengutamakan `web_fetch`/`browser_navigate`.
3. **OpenAI Harmony / `gpt-oss` Tool Name Fix** (`src/llm/mod.rs`): menyertakan field `"name"` pada setiap pesan `role: "tool"` sehingga `openai/gpt-oss-20b` dan `openai/gpt-oss-120b` berjalan mulus tanpa `HarmonyError: Tools should have a name!`.
4. **Gemini `thought_signature` & Groq Strict Schema** (`src/llm/mod.rs`, `src/agent/tools.rs`): mempertahankan `extra_content` untuk Gemini dan tipe nullable (`["integer","null"]`) untuk validasi tool Groq.
5. **Penghematan Token (Anti-413 & Anti-429 ITPM)** (`src/agent/tools.rs`, `src/agent/engine.rs`, `src/llm/mod.rs`): Smart HTML stripper (menghapus `<style>`/`<svg>` + mengekstrak endpoint `/api/*` dari JS SPA), kompresi pesan otomatis (`6.500` chars), serta pool-wide wait-retry & failover multi-provider.
6. **Playwright Sidecar Path Fix** (`src/browser/mod.rs`): memperbaiki spawn `node server.mjs` dari dalam direktori `browser-agent/` agar tidak terjadi double-path error 500.
7. **Script Daemon Windows**: ditambahkan `start-aptiscan.bat` dan `start-aptiscan.ps1` untuk memudahkan menjalankan AptiScan secara mandiri.

---

## 5. Hasil Pengujian & Verifikasi

- **Rust Unit & Integration Tests (`cargo test`)**: **18/18 lulus**, 0 gagal, 0 warning (termasuk `test_path_jail_blocks_traversal`, `test_gitlab_diff_builder`, `test_smart_html_strips_style_and_extracts_scripts`, `test_smart_js_extracts_api_endpoints`, `test_dual_graph_and_coverage`, `test_secret_box_roundtrip_and_aad_binding`).
- **Rust Release Build (`cargo build --release`)**: sukses bersih.
- **Angular 22.3 Tests & Production Build (`npm test` & `npm run build`)**: **2/2 lulus**, bundle produksi tersaji di `web/dist/web/browser/`.
- **Live E2E Verification**:
  - `/api/health`, `/api/skills` (10 modul), `/api/tasks` (dengan `progress.percent`), `/api/tasks/{id}/activity` (dengan `total`) → HTTP `200`.
  - Playwright Live Browser (`navigate` → `takeover` → `interact click/scroll` → `resume`) → screenshot PNG real-time & aksi terverifikasi.
  - Multi-LLM Failover Pool (Groq `qwen3.8-27b`, `gpt-oss-20b`, `gpt-oss-120b` + `local-ollama` `gemma4:e2b-it-qat`) → otomatis berpindah saat provider kena limit atau blokir jaringan.

---

## 6. Cara Menjalankan AptiScan

```powershell
# 1. Install dependensi Playwright sidecar (sekali saja)
cd aptiscan\browser-agent
npm install

# 2. Build Frontend Angular 22 (jika ada perubahan UI)
cd ..\web
npm install
npm run build

# 3. Build & jalankan daemon AptiScan
cd ..
.\start-aptiscan.ps1 -Background
```

Buka panel web di **http://127.0.0.1:8787** (dan Recording Proxy di `http://127.0.0.1:8788`).
