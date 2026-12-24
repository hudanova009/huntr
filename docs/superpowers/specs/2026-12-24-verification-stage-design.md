# Design — Mandatory Browser Verification Stage (AptiScan)

Tanggal: 2026-12-24 · Branch: `aptiscan` · Pendekatan terpilih: **D (Hybrid)**

## 1. Maksud & Alasan (why)

Operator ingin AptiScan, **setiap kali selesai scanning**, menjalankan satu
pemeriksaan tambahan yang **wajib**: membuka browser sungguhan (Playwright),
login memakai kredensial tiap role dari Vault, lalu membuka ulang halaman tiap
temuan dan mengkonfirmasinya secara visual — "klik-klik sendiri" seperti seorang
pentester manusia yang memverifikasi laporannya.

Dua masalah yang ini pecahkan:

1. **Kepercayaan hasil.** Temuan yang dihasilkan lewat HTTP mentah belum tentu
   benar-benar dapat direproduksi di sesi terautentikasi nyata. Tahap ini
   menjadikan setiap temuan berstatus `verified` atau `disputed` dengan bukti.
2. **Tab Live Browser terasa "mati".** Hari ini AI nyaris tak pernah memanggil
   tool browser (prompt worker mengutamakan `web_fetch`/`raw_http`), sehingga
   halaman Playwright tetap `about:blank`. Tahap ini membuat browser bergerak
   nyata di akhir tiap scan.

## 2. Goals / Non-Goals / Anti-Goals

**Goals**
- Verification Stage berjalan **otomatis dan tak bisa dilewati** di akhir setiap
  scan (dipicu engine, bukan kehendak LLM).
- Login via browser untuk tiap kredensial role, buka ulang URL/PoC tiap temuan,
  konfirmasi visual, catat hasil terstruktur per temuan.
- Degradasi mulus: tanpa kredensial / tanpa temuan / tanpa LLM → tetap jalan
  dengan cakupan yang sesuai, tak pernah menggantung scan.
- Tetap dalam scope (gate interceptor yang sudah ada) dan tak pernah membocorkan
  password ke LLM (hanya lewat `credential_id`).

**Non-Goals**
- Bukan mengganti worker loop yang sudah ada; ini tahap terminal terpisah.
- Bukan menambah kelas serangan baru; hanya memverifikasi temuan yang ada
  (plus smoke-test login bila belum ada temuan).
- Redesign UI penuh dibahas di dokumen terpisah; di sini hanya ditetapkan *data*
  apa yang dihasilkan untuk ditampilkan.

**Anti-Goals (gagal walau "jalan")**
- Tahap ini membuat scan menggantung / tak pernah `achieved`.
- Menghabiskan seluruh budget utama sehingga tahap verifikasi sendiri tak
  kebagian kuota.
- "Memverifikasi" tanpa bukti nyata (menandai `verified` tanpa response/aksi).

## 3. Constraints

- Harus jalan walau budget scan utama (`ledger`) sudah habis → butuh budget
  verifikasi terpisah.
- Satu sesi Playwright per `task_id` dipakai bersama worker & operator UI
  (lihat [browser/mod.rs](../../../src/browser/mod.rs)); verifier memakai
  `task_id` yang sama agar tampil di Live Browser.
- Jika operator sedang Take-Over (`takeover=true`), tool browser mengembalikan
  HTTP 423. Verifier harus menangani ini sebagai "ditunda", bukan error fatal.
- Scope & intercept gate sudah diterapkan di dalam `run_agent_turns`, jadi
  verifier otomatis terbatas pada target yang diizinkan.

## 4. Approaches (yang dipertimbangkan)

- **A — Skill saja.** Tambah playbook + ubah prompt worker. Ditolak: tak bisa
  dijamin wajib; LLM bisa melewatinya.
- **B — Tool + goal wajib yang disuntik.** Lebih terarah tapi masih bergantung
  kepatuhan LLM untuk benar-benar menuntaskannya.
- **C — Tahap deterministik murni.** Engine login & klik-ulang secara prosedural.
  Dijamin wajib tapi kaku pada form login non-standar.
- **D — Hybrid (TERPILIH).** Engine **selalu** memicu tahap terminal (jaminan
  wajib), tetapi tahap itu menjalankan *mini-agent browser khusus* dengan
  toolset sempit + skill verifikasi (adaptif pada form login nyata). Memenuhi
  "wajib" sekaligus tetap cerdas, dan menghidupkan Live Browser secara alami.

## 5. Desain (bagian yang sudah diputuskan)

### 5.1 Alur status task
Transisi baru di antara "semua goal terbukti" dan `achieved`:

```
running --(semua goal proven / planner selesai)--> verifying --(stage selesai)--> achieved
```

- `prove_goal` **tidak lagi** langsung men-set `achieved`. Saat semua goal met ia
  men-set `verifying` (atau menandai "siap verifikasi"); penanda status final
  jadi tanggung jawab engine setelah stage selesai. (Keputusan builder: boleh
  juga `prove_goal` tetap set `achieved` dan engine menyisipkan stage sebelum
  `break` pada loop planner — pilih yang paling sedikit mengubah perilaku; lihat
  §8.)
- Engine juga memicu stage saat scan berakhir "natural" tanpa goal terbukti
  (tak ada intent terbuka & planner idle) sehingga verifikasi tetap **wajib**.
- Idempoten: dijalankan **sekali per scan**, dijaga kolom `verification_status`
  pada task. Rescan mereset ke `pending`.

### 5.2 Perubahan database
Tabel `tasks` — kolom baru:
- `verification_status TEXT NOT NULL DEFAULT 'pending'`
  (`pending | running | done | skipped`)
- `verification_summary TEXT NOT NULL DEFAULT ''`
- `verified_at TEXT`

Tabel baru `finding_verifications`:
```
id            INTEGER PK
finding_id    INTEGER REFERENCES findings(id) ON DELETE CASCADE
task_id       INTEGER NOT NULL
role_label    TEXT NOT NULL DEFAULT ''     -- role kredensial yang dipakai
outcome       TEXT NOT NULL                -- 'verified' | 'not_reproduced' | 'skipped' | 'blocked'
notes         TEXT NOT NULL DEFAULT ''
evidence_url  TEXT NOT NULL DEFAULT ''
traffic_id    TEXT                          -- tautan ke traffic_exchanges bila ada
screenshot_b64 TEXT NOT NULL DEFAULT ''     -- frame bukti (opsional, dibatasi ukuran)
created_at    TEXT NOT NULL
```
`findings.verification_status` yang sudah ada (`unverified|verified|disputed`)
dimutakhirkan dari hasil agregat: ada `verified` → `verified`; semua
`not_reproduced` → `disputed`; selain itu tetap `unverified`.

### 5.3 Mini-agent "verifier"
- Prompt baru `VERIFY_PROMPT` di [prompts.rs](../../../src/agent/prompts.rs):
  peran = pentester yang memverifikasi temuan lewat browser nyata; wajib login
  dulu dengan `credential_id`, buka ulang URL temuan, konfirmasi secara visual,
  lalu panggil `verify_finding`. Tegas: jangan menandai `verified` tanpa bukti
  response/aksi nyata; hormati Take-Over (tunda bila 423).
- Skill baru `skills/11-verifikasi-browser.md` (ter-seed otomatis ke SQLite
  saat startup, pola sama seperti skill 01–10) berisi checklist verifikasi.
- Toolset sempit `verify_tools()`:
  `list_task_credentials`, `auth_login`, `browser_navigate`, `browser_snapshot`,
  `browser_click`, `browser_fill`, `identity_diff`, `list_findings`,
  `traffic_get`, dan tool baru `verify_finding`.
- Tool baru `verify_finding(finding_id, outcome, role_label?, notes, evidence_url?)`
  → tulis `finding_verifications` + mutakhirkan `findings.verification_status`.
  Screenshot bukti diambil engine dari state browser saat itu (bukan dari LLM).

### 5.4 Fungsi engine `run_verification_stage`
Dipanggil sekali per scan dari `run_task_loop`:
1. Set `tasks.verification_status='running'`, emit event fase `verifying`.
2. Muat `list_task_credentials` (hanya metadata) + `list_findings(task)`.
3. Susun pesan awal: daftar temuan (nama, URL/PoC, severity) + daftar role
   kredensial (id + label, tanpa rahasia).
4. Jalankan `run_agent_turns` peran `"verifier"` dengan `VERIFY_PROMPT`,
   `verify_tools()`, `max_turns` moderat, memakai **budget verifikasi terpisah**
   (`cfg.budgets.verification_*`) agar tetap jalan walau budget utama habis.
5. Bila tak ada kredensial & tak ada temuan → `skipped` dengan catatan.
   Bila tak ada temuan tapi ada kredensial → smoke-test: login tiap role +
   buka ulang halaman utama (sanity autentikasi).
6. Rangkum, set `verification_status='done'` + `verified_at`, lalu set task
   `achieved`. Emit event selesai.

### 5.5 REST / UI (data kontrak; tampilan detail menyusul)
- `GET /api/tasks/{id}` menyertakan `verification_status`, `verification_summary`,
  `verified_at`.
- `GET /api/findings` tiap temuan menyertakan `verification_status` + ringkas
  `verifications[]` (outcome, role, notes).
- `compute_task_progress` ([db/mod.rs:1953](../../../src/db/mod.rs:1953)) menambah
  fase "Verifying" sebelum 100%.
- Tampilan (badge ✓ / ✗ / —, panel bukti) dirancang di dokumen UI terpisah.

## 6. Keamanan
- Password tak pernah masuk ke LLM: hanya `credential_id` → `browser_fill`/
  `auth_login` yang mengisinya di sisi Rust/sidecar.
- Scope & intercept gate otomatis berlaku (verifier lewat `run_agent_turns`).
- Verifier tak boleh memperluas scope dari data respons (boundary envelope sudah
  membungkus output browser).

## 7. Yang diserahkan ke builder
- Nilai default budget verifikasi (usul: ~token setara 1 intent, ~6–8 turn).
- Batas ukuran `screenshot_b64` yang disimpan (usul: hanya untuk outcome
  `verified`, dikompres/dibatasi, atau simpan rujukan saja bila terlalu besar).
- Apakah menyimpan screenshot di tabel atau hanya `evidence_url`+`traffic_id`.
- Teks persis skill 11 & `VERIFY_PROMPT`.

## 8. Keputusan builder yang saya ambil (untuk Anda cek)
- **Titik hook**: pakai yang paling sedikit mengubah perilaku — `prove_goal`
  tetap menandai selesai, dan engine menyisipkan `run_verification_stage`
  **sebelum** loop planner `break` keluar, dijaga flag `verification_status`
  supaya sekali jalan. (Alternatif status `verifying` eksplisit dipakai hanya
  bila perlu untuk progress bar.)
- **Budget terpisah** untuk verifikasi agar syarat "wajib" tak digagalkan budget
  utama yang habis.
- **Degradasi**: tanpa temuan → smoke-test login; tanpa kredensial → hanya
  re-test endpoint publik temuan; tanpa LLM → `skipped`.

## 9. Perkiraan berkas tersentuh
`src/db/mod.rs` (skema + query), `src/agent/prompts.rs` (VERIFY_PROMPT),
`src/agent/tools.rs` (`verify_tools`, `verify_finding`), `src/agent/engine.rs`
(`run_verification_stage` + hook), `src/config.rs` (budget verifikasi),
`src/server/mod.rs` (kontrak findings/tasks), `skills/11-verifikasi-browser.md`,
+ tampilan di `web/` (menyusul di dokumen UI).
