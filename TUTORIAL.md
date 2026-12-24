# Tutorial Lengkap & Bedah Arsitektur: ARTEX (Go) → AptiScan (Rust + Angular 22)

Dokumen ini berisi:
1. **Bedah Mendalam Arsitektur `baarai/artex`** (hasil analisis langsung dari repositori `artex/`).
2. **Perbandingan ARTEX (Go + Next.js) vs AptiScan (Rust + Angular 22)**.
3. **Panduan Instalasi, Konfigurasi, dan Tutorial Penggunaan AptiScan langkah demi langkah**.

---

## 1. Bedah Mendalam Project `baarai/artex`

**ARTEX** (*Autonomous penetration testing that keeps its receipts*) adalah platform penetration testing otonom berbasis multi-agent LLM. ARTEX bukan sekadar *chat wrapper* di atas scanner, melainkan sebuah **closed-loop event-driven engine** yang menjaga bukti (*receipts*) di setiap temuan.

### A. Arsitektur Dual-Graph (Dua Graf Terhubung via Anchor)
ARTEX memisahkan **pengetahuan tentang target** dari **progres pengujian** ke dalam dua graf terpisah:
1. **Asset Graph (Global / Lintas Task)**
   - Menyimpan *source of truth*: `root_domain`, `subdomain`, `ip`, `service`, `app`, `endpoint`, serta aturan scope (`company_scope` / `task_scope`).
   - Deduplikasi dihitung secara deterministik oleh program (`dedup_key`), bukan mengandalkan LLM.
2. **Exploration Graph (Per-Task / Jejak Audit)**
   - Menyimpan node penalaran: `begin`, `goal`, `intent`, `fact`, `finding`, `hint`, `digest`.
   - Dihubungkan dengan edge berarah: `spawns`, `derived_from`, `yields`, `proves`, `covers`.
3. **Exploration Anchors (`exploration_anchors(node_id, asset_id)`)**
   - Mengaitkan setiap `intent`, `fact`, dan `finding` ke aset konkret untuk menghitung **Asset Coverage** (aset mana yang sudah dan belum diuji).

### B. Event-Driven Closed-Loop Orchestration
```text
Graph Change (debounced) ──▶ Planner (memeriksa overview, coverage, stagnation, todos)
                                │
                                ├──▶ dispatch 0..N intent ke Frontier Queue
                                │
                         N Concurrent Workers (claim 1 intent)
                                │
                                ├──▶ Eksekusi tools (Shell, WebFetch, RawHTTP, RaceHTTP, OOB)
                                ├──▶ Melewati Security Gate (Scope + Intercept + Noise Governor)
                                ├──▶ Write-back Assets, Facts (dengan source), Findings (+ Traffic Evidence)
                                └──▶ Memicu Planner wake-up berikutnya hingga `prove_goal` menutup semua goal
```

### C. Lima Trust Boundaries Utama (ADR-001 s.d. ADR-003)
1. **Untrusted-Output Boundary (ADR-001)**: Semua hasil tool eksternal (HTTP response, output shell, traffic) dibungkus dengan tag nonce acak (`<<<UNTRUSTED_OUTPUT nonce=...>>>`), sehingga *prompt injection* dari server target tidak dapat membajak goal atau memperluas scope.
2. **Strict Bash Argv-Prefix & Interception Gate**: Aturan `allow`/`deny`/`ask` berbasis `string`, `regex`, atau **`argv` JSON array** (contoh `["git","push"]`). Parser `argv` menolak pipe (`|`), redirect (`>`), subshell, substitusi (`$(...)`), wrapper (`env`, `sudo`, `eval`, `exec`), serta flag sebelum subcommand (`git -C /repo push`).
3. **Target Scope Gate + Turbo Mode**: Memblokir permintaan ke host/IP/CIDR di luar scope yang disetujui operator. **Turbo Mode** dapat menyetujui aturan `ask` dalam scope secara otomatis (`decided_by: turbo`), namun **tidak pernah** melewati aturan `deny` atau memperluas scope secara otomatis.
4. **Egress Noise Governor + Anti-Poll / Fail-Loop Guard + Hierarchical Budget**:
   - Token bucket per-host, jitter, concurrency cap, backoff `429/503`, dan cache GET (`off`, `quiet`, `balanced`, `aggressive`).
   - Deteksi otomatis *polling loop* (mengulang call read-only + `sleep` dengan output sama 3x) dan *failure loop*.
   - Budget berjenjang (Task → Intent) dalam token, turn, dan biaya USD dengan cadangan *wrap-up margin*.
5. **Secrets at Rest (ADR-003)**: Semua API key, kredensial, dan header sensitif pada evidence dienkripsi menggunakan **AES-256-GCM** dengan nonce acak per nilai dan AAD `<table>.<column>` (`enc:v1:...`), serta *fail-closed secret redaction* pada log/DSN.

---

## 2. Perbandingan ARTEX (Go) vs AptiScan (Rust + Angular 22)

| Aspek | ARTEX (Upstream) | AptiScan (Rewrite) |
| --- | --- | --- |
| **Backend** | Go (~440k LOC) | **Rust (Tokio + Axum 0.8)** |
| **Frontend** | Next.js 16 + React 19 | **Angular 22.3** (2025 style guide tanpa `.component`, Zoneless, Signals, `@if`/`@for`) |
| **Database** | Eksternal PostgreSQL | **Embedded SQLite (WAL mode, `rusqlite` bundled)** — 0 dependensi eksternal |
| **Dual-Graph & Coverage** | Asset + Exploration Graph + Anchors | Identik (`src/db/mod.rs`) |
| **Multi-LLM Pool** | Anthropic, OpenAI, Responses, Ollama + failover & rotation | Identik (`src/llm/mod.rs`) |
| **Trust Boundaries** | Nonce boundary, Argv gate, Scope gate, Turbo, Anti-poll, Budget, AES-256-GCM | Identik (`src/security/`, `src/crypto.rs`) |
| **Traffic & Evidence** | Recording Proxy `:8788`, SHA-256 blobs, Replay, Verbatim Quote Verification | Identik (`src/traffic/mod.rs`) |
| **Wire & Race Attacks** | Raw HTTP/1.1 + Last-Byte Sync Race (`last_byte_h1`) | Identik (`src/wire/mod.rs`) + UI **Wire & Race Lab** |
| **OOB Callbacks** | Task-scoped OOB HTTP listener | Identik (`src/oob/mod.rs`) |
| **Deliverable Reports** | Markdown, CSV, JSON (heading-injection safe) | Identik (`src/report/mod.rs`) |

---

## 3. Struktur Folder Project

```text
.
├── artex/                   # Repo asli baarai/artex (referensi Go + Next.js)
├── TUTORIAL.md              # Panduan & bedah arsitektur ini
└── aptiscan/                # Implementasi Rust + Angular 22
    ├── Cargo.toml
    ├── src/
    │   ├── main.rs          # CLI (serve, init-config, new-task, add-llm, report)
    │   ├── config.rs        # Loader aptiscan.json + env + fail-closed DSN redactor
    │   ├── crypto.rs        # AES-256-GCM (AAD) + HS256 JWT
    │   ├── db/mod.rs        # Dual-Graph SQLite WAL persistence
    │   ├── llm/mod.rs       # Multi-provider LLM Pool (Anthropic/OpenAI/Responses/Ollama)
    │   ├── security/        # boundary.rs, argv.rs, intercept.rs, antipoll.rs, budget.rs
    │   ├── egress/mod.rs    # Noise Governor (off/quiet/balanced/aggressive)
    │   ├── traffic/mod.rs   # Recording HTTP Proxy (:8788) + Evidence Store + Replay
    │   ├── wire/mod.rs      # Raw HTTP/1.1 + Last-Byte Sync Race Engine
    │   ├── oob/mod.rs       # Task-scoped Out-of-Band Callback Listener
    │   ├── agent/           # prompts.rs, tools.rs, engine.rs (Planner + N Workers)
    │   ├── report/mod.rs    # Markdown / CSV / JSON report generator
    │   └── server/mod.rs    # Axum REST API + SSE + static Angular bundle server
    └── web/                 # Frontend Angular 22 (tanpa .component suffix)
        └── src/app/
            ├── app.ts / app.html / app.css
            ├── api/aptiscan-api.ts
            └── pages/
                ├── dashboard/    (dashboard.ts, dashboard.html)
                ├── tasks/        (tasks.ts, tasks.html)
                ├── findings/     (findings.ts, findings.html)
                ├── traffic/      (traffic.ts, traffic.html)
                ├── approvals/    (approvals.ts, approvals.html)
                ├── wire-lab/     (wire-lab.ts, wire-lab.html)
                └── settings/     (settings.ts, settings.html)
```

---

## 4. Prasyarat & Cara Build

Pastikan sudah terpasang:
- **Rust** (`rustc` + `cargo` ≥ 1.80)
- **Node.js** ≥ 22 dan **npm** (untuk build frontend Angular 22)

### Langkah 1 — Build Frontend Angular 22 (Produksi)
```powershell
cd aptiscan\web
npm install
npm run build
```
Output produksi akan terbentuk di `aptiscan/web/dist/web/browser/` yang otomatis dilayani oleh server Rust!

### Langkah 2 — Build & Test Backend Rust
```powershell
cd aptiscan
cargo test
cargo build --release
```
Binary tunggal akan tersedia di `aptiscan/target/release/aptiscan.exe` (atau `./target/release/aptiscan` di Linux/macOS).

---

## 5. Tutorial Penggunaan Langkah demi Langkah

### Mode A — Menjalankan Full-Stack Satu Server (Direkomendasikan)
Jalankan dari folder `aptiscan/`:
```powershell
cargo run --release -- serve
```
AptiScan akan langsung menjalankan:
- **Web Panel Angular 22 + REST API**: `http://127.0.0.1:8787`
- **Recording HTTP Proxy**: `http://127.0.0.1:8788`
- **SQLite Database + Enkripsi Kunci**: otomatis dibuat di `./data/aptiscan.db` dan `./keys/secret.key`

### Mode B — Mode Development (Hot-Reload Angular + Rust)
Terminal 1 (Rust API + Proxy):
```powershell
cd aptiscan
cargo run -- serve
```
Terminal 2 (Angular 22 Dev Server di port `4200`, otomatis mengarah ke Rust API `:8787`):
```powershell
cd aptiscan\web
npm start
```
Buka browser ke `http://localhost:4200`.

---

### Langkah 1: Konfigurasi LLM Provider (Anthropic / OpenAI / Ollama)

Anda bisa mengkonfigurasi LLM melalui **Web UI** (`http://127.0.0.1:8787/settings`) **ATAU** lewat CLI / Environment Variable:

#### Pilihan 1 — Via Web UI (**LLM & Egress**)
1. Buka menu **LLM & Egress** di sidebar kiri.
2. Pilih **Provider Format**:
   - **OpenAI / OpenAI-Compatible**: Base URL `https://api.openai.com/v1` (atau URL relay/gateway Anda yang berakhiran `/v1`), masukkan model (misal `gpt-4o`) dan API Key.
   - **Anthropic**: Base URL `https://api.anthropic.com` (**tanpa** `/v1`), model `claude-sonnet-4-20250514`, dan API Key.
   - **Ollama (Lokal tanpa API Key)**: Base URL `http://127.0.0.1:11434/v1`, model lokal Anda (misal `qwen2.5-coder:14b`), kosongkan API Key.
3. Klik **Save Profile** (API key langsung dienkripsi AES-256-GCM sebelum disimpan ke SQLite).
4. Klik **Test** untuk memverifikasi koneksi.

#### Pilihan 2 — Via CLI
```powershell
# Contoh Ollama lokal (tanpa API key)
cargo run -- add-llm --name local-ollama --format ollama --base-url http://127.0.0.1:11434/v1 --model qwen2.5-coder:14b --default

# Contoh OpenAI
cargo run -- add-llm --name openai-main --format openai --base-url https://api.openai.com/v1 --model gpt-4o --api-key sk-... --default

# Contoh Anthropic
cargo run -- add-llm --name claude-main --format anthropic --base-url https://api.anthropic.com --model claude-sonnet-4-20250514 --api-key sk-ant-... --default
```

#### Pilihan 3 — Via Environment Variables (Otomatis Seed saat Start)
```powershell
$env:OPENAI_API_KEY="sk-..."
# atau
$env:ANTHROPIC_API_KEY="sk-ant-..."
# atau Ollama
$env:APTISCAN_LLM_PROVIDER="ollama"
$env:APTISCAN_LLM_MODEL="qwen2.5-coder:14b"
$env:APTISCAN_LLM_BASE_URL="http://127.0.0.1:11434/v1"
```

---

### Langkah 2: Atur Interception Rules & Keamanan (Opsional namun Disarankan)
Buka menu **Approvals & Rules**:
1. Buat aturan **`deny`** untuk memblokir perintah berbahaya menggunakan mode **`argv`**, contoh:
   - Rule Name: `Blokir rm`
   - Tool: `bash_exec`
   - Match Type: `argv`
   - Pattern: `["rm"]`
   - Action: `deny`
   - Priority: `200`
2. Buat aturan **`ask`** bila ingin meninjau perintah tertentu (misal `["sqlmap"]`) secara *human-in-the-loop*. Saat worker memanggil perintah tersebut, eksekusi akan berhenti menunggu Anda menekan **Approve** atau **Deny** di panel ini!

---

### Langkah 3: Atur Egress Noise Profile (Agar Tidak Terlalu Agresif ke Target)
Di menu **LLM & Egress → Egress Noise Governor**, pilih profil:
- `off`: tanpa batas kecepatan (*passthrough*).
- `quiet`: 2 req/detik per host, burst 4, maksimal 1 request *in-flight* per host, jitter aktif, cache GET 60 detik.
- `balanced`: 5 req/detik per host, burst 10, 2 *in-flight*.
- `aggressive`: 20 req/detik per host, burst 40, 4 *in-flight*.

---

### Langkah 4: Buat & Jalankan Task Pentest Otonom
Buka menu **Tasks & Dual-Graph**:
1. Isi form **New Penetration Test Task**:
   - **Title**: misal `Audit Staging Web App`
   - **Goal**: tujuan spesifik yang terukur, misal `Temukan celah autentikasi, IDOR, atau XSS pada aplikasi staging`
   - **Authorized Scope**: masukkan domain/URL/CIDR yang diizinkan (misal `staging.example.com, 10.10.0.0/24`)
   - **Target Scope Gate**: centang **ON** agar agent dilarang menyentuh host di luar scope.
   - **Turbo Mode**: centang hanya jika Anda ingin aturan `ask` dalam scope disetujui otomatis (aturan `deny` dan target luar scope tetap diblokir!).
   - **Multi-LLM Rotate**: centang jika Anda punya ≥ 2 LLM profile dan ingin worker merotasi provider secara round-robin.
2. Klik **Create Task**.
3. Klik **Inspect** pada task untuk melihat:
   - **Exploration Graph Nodes**: Goal hasil dekomposisi, Intent yang dibagikan Planner ke Worker, Fact yang dicatat Worker, serta Finding.
   - **Activity Trace**: seluruh panggilan tool, hasil, dan token.
   - **Send Hint**: ketik petunjuk strategis (misal *"Fokus cek endpoint /api/v2/invoices dengan parameter user_id"*) untuk langsung membangunkan dan mengarahkan Planner tanpa menghentikan task.

---

### Langkah 5: Inspeksi Traffic, Replay & Wire/Race Condition Lab
- **Recording Proxy (`http://127.0.0.1:8788`)**: Arahkan `curl` atau browser ke proxy ini:
  ```powershell
  curl.exe -x http://127.0.0.1:8788 http://example.com
  ```
  Semua request/response langsung terekam di menu **Traffic & Replay** dengan body tersimpan content-addressed (SHA-256), lengkap dengan tombol **Replay Request**.
- **Wire & Race Lab**: Buka menu **Wire & Race Lab** untuk:
  - Mengirim **Raw HTTP/1.1** dengan urutan header persis/duplikat atau payload `raw_wire` (untuk pengujian *HTTP Request Smuggling / Framing Anomaly*).
  - Menjalankan **Last-Byte Sync Race Condition** (`2–32` soket TCP paralel yang melepaskan byte terakhir secara serentak via `tokio::sync::Barrier`) untuk menguji celah *race condition* (misal kupon ganda, transfer saldo ganda).

---

### Langkah 6: Mengaktifkan OOB Callback Listener (Blind SSRF / XXE / RCE)
Jika Anda memiliki alamat/IP yang dapat dijangkau target:
```powershell
$env:APTISCAN_OOB_HTTP_ADDR="0.0.0.0:9000"
$env:APTISCAN_OOB_PUBLIC_BASE_URL="http://your-public-ip:9000"
cargo run --release -- serve
```
Worker akan otomatis memiliki tool `oob_allocate` (membuat URL unik `/cb/oob_<hex>` terisolasi per task) dan `oob_poll` untuk memeriksa callback masuk.

---

### Langkah 7: Triage Findings & Export Laporan Pentest
1. Buka menu **Findings** untuk meninjau temuan, melihat status verifikasi (`verified` jika bukti traffic cocok secara verbatim), dan mengubah status triage (`Confirm`, `Fixed`, `FP`).
2. Ekspor laporan dari halaman **Tasks** (tombol **Export Markdown / CSV / JSON**) atau via CLI:
   ```powershell
   cargo run -- report --task-id 1 --format md --output laporan-pentest.md
   cargo run -- report --task-id 1 --format csv --output findings.csv
   cargo run -- report --task-id 1 --format json --output laporan.json
   ```

---

## 6. Referensi Environment Variables Lengkap

| Variable | Default | Fungsi |
| --- | --- | --- |
| `APTISCAN_ADDR` | `127.0.0.1:8787` | Alamat server REST API & UI Angular |
| `APTISCAN_PROXY_ADDR` | `127.0.0.1:8788` | Alamat Recording HTTP Proxy |
| `APTISCAN_DATA_DIR` | `./data` | Direktori SQLite & blob traffic/evidence |
| `APTISCAN_KEY_DIR` | `./keys` | Direktori `secret.key` (AES-256-GCM) & `jwt.key` |
| `APTISCAN_SECRET_KEY` | *(auto-generate)* | Kunci master 32-byte (hex/base64) |
| `APTISCAN_WORKERS` | `3` | Jumlah worker paralel per task |
| `APTISCAN_NOISE_PROFILE` | `off` | `off`, `quiet`, `balanced`, `aggressive` |
| `APTISCAN_UNTRUSTED_BOUNDARY` | `true` | `0`/`false` untuk menonaktifkan tag nonce |
| `APTISCAN_TASK_BUDGET_TOKENS` | `0` (unlimited) | Batas total token per task |
| `APTISCAN_TASK_BUDGET_TURNS` | `0` (unlimited) | Batas total LLM turn per task |
| `APTISCAN_INTENT_BUDGET_TURNS` | `0` (unlimited) | Batas turn per worker intent |
| `APTISCAN_OOB_HTTP_ADDR` | *(off)* | Alamat bind listener OOB (misal `0.0.0.0:9000`) |
| `APTISCAN_OOB_PUBLIC_BASE_URL` | *(off)* | URL publik callback OOB |

> **Peringatan Etika & Legal**: Gunakan AptiScan **hanya** pada sistem, jaringan, dan aplikasi yang Anda miliki atau memiliki izin tertulis resmi untuk diuji (*authorized penetration testing*).


---

## 9. Fitur Baru AptiScan v2 (Enterprise Pentest + Greybox Code Patch)

AptiScan v2 melengkapi engine dengan 6 modul utama untuk audit aplikasi nyata (termasuk aplikasi SPA Angular/React/Vue dan standar audit OWASP WSTG v4.2 / BSSN):

1. **📚 Standard OWASP WSTG v4.2 / BSSN Skills + Custom Skills Manager**
   - 10 modul playbook standar otomatis dimuat dari folder `aptiscan/skills/` ke SQLite saat startup (`01-recon-info-gathering.md` hingga `10-cryptography-wire.md`).
   - Buka menu **Skills & Setup → 📚 Skills & Playbooks** untuk mengaktifkan/menonaktifkan modul, mengedit checklist Markdown, atau menambahkan **Custom Skill** mandiri sesuai standar aplikasi internal Anda.
2. **🔑 Multi-Role Test Credentials Vault & Access Control Matrix (`identity_diff`)**
   - Buka **Scans & Browser → Pilih Scan → Tab 🔑 Test Accounts**.
   - Tambahkan akun uji multi-role (misal: `Admin`, `Operator`, `User A`, `User B`) dengan username/password, Bearer token, atau session cookie — seluruh rahasia terenkripsi **AES-256-GCM**.
   - Gunakan **Uji Access Control Matrix (Identity Diff)** untuk mengetes 1 endpoint sekaligus sebagai `Guest` + semua Role terdaftar guna mendeteksi IDOR/BOLA/BFLA secara deterministik.
3. **🖥️ Autonomous Playwright / Chromium Browser Agent + Live View & Take-Over**
   - Dijalankan otomatis oleh sidecar `aptiscan/browser-agent/server.mjs` (menggunakan Chrome/Edge yang sudah terpasang).
   - Buka **Scans & Browser → Tab 🖥️ Live Browser** untuk melihat screenshot layar Chromium secara real-time, riwayat aksi klik/ketik AI, daftar XHR/Fetch API yang otomatis tertangkap, serta tombol **✋ Pause / Take-Over** bila Anda ingin mengambil alih browser sementara (misal untuk melewati login OTP/SSO).
4. **🔌 Dev Server SSH Greybox Scanner + GitLab-Style Red/Green Diff + 1-Klik Fix**
   - Buka **Scans & Browser → Tab 🔌 Dev Server SSH** untuk memasukkan Host, Port, Username, Password / Private Key (terenkripsi AES-256-GCM), dan `app_root_path` (Path Jail ketat — traversal `..` diblokir di level Rust).
   - Setelah temuan muncul di **Results & Patches → 🛡️ Findings & Code Patches**, klik **🔧 Analisis Kode & Buat Patch (SSH)**.
   - Review **GitLab-Style Diff** (baris lama berlatar **merah**, baris perbaikan berlatar **hijau**), lalu klik:
     - **✅ Accept & Apply**: membuat backup otomatis `*.aptiscan.bak` (dan opsional git branch `aptiscan/fix-*`) lalu menulis perbaikan.
     - **🧪 Auto-Retest**: memutar ulang traffic PoC untuk memverifikasi celah sudah tertutup.
     - **↩ Rollback**: mengembalikan file ke versi asli kapan saja.
5. **📊 Real-Time Scan Progress (`0%–100%`) & Fase Audit**
   - Setiap kartu scan di **Overview** dan **Scans & Browser** menampilkan persentase progres nyata (`0%–100%`) beserta nama fase saat ini (`Menyiapkan`, `Discovery`, `Testing Aktif`, `Verifikasi`, `Selesai`).
6. **☀️ Light / 🌙 Dark Mode Toggle**
   - Klik tombol tema di bagian bawah sidebar untuk beralih mulus antara mode Gelap dan Terang (tersimpan otomatis di `localStorage`).
