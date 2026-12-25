# HUNTR Tahap 4: Scan Aktif dan Dua Scan Bersamaan — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dua website bisa discan bersamaan dan dipantau dari navbar atas di semua halaman, dengan batas jumlah scan yang bisa diubah.

**Architecture:** Batas jumlah dijaga di satu tempat, `Engine::start_task`, di dalam kunci yang sama dengan aturan "satu scan aktif per website". Satu alamat baru, `GET /api/active-scans`, memberi navbar semua yang ditampilkannya dalam satu permintaan. Di tampilan, satu `ActiveScans` untuk seluruh aplikasi menanyakannya berkala; dropdown hanya membaca dari sana.

**Tech Stack:** Rust/Tokio/Axum 0.8, SQLite (rusqlite), Angular 22.3 (signals), vitest + jsdom, Playwright sidecar.

**Spec:** `docs/superpowers/specs/2026-12-25-huntr-website-first-design.md` (bagian 7 "Scan aktif", 8 "Multi-scan", dan 10)

## Global Constraints

- Branch `aptiscan`; tidak ada commit ke `main`.
- Scan disebut aktif selama mencari celah atau memverifikasi. Scan yang dijeda dan antrean perbaikan setelah scan selesai tidak dihitung aktif.
- Satu website hanya boleh punya satu scan aktif. Batas awal seluruh HUNTR: **2** scan aktif, bisa diubah di Pengaturan antara 1 dan 4.
- Scan di atas batas ditolak dengan pesan yang menyebut scan yang sedang berjalan; tidak ada scan yang dijeda atau dihentikan diam-diam.
- Kode pengguna hanya berubah setelah klik **Konfirmasi & Terapkan** atau **Batalkan perbaikan**.
- Kunci LLM hanya diisi pemilik di Pengaturan. Tes memakai layanan AI tiruan di `127.0.0.1` tanpa kunci.
- Teks yang dibaca pengguna memakai `tr!("…", "…")` di server dan kamus `i18n/{id,en}.ts` di tampilan.
- Rute API lama tetap ada.
- Perintah tes server: `cargo test`. Perintah tes tampilan: `npx ng test --watch=false` di `web/`.

## Review Focus

1. HUNTR dinyalakan ulang saat dua scan berjalan: keduanya dilanjutkan; bila batasnya sudah diturunkan, yang terbaru dilanjutkan dan sisanya dijeda, bukan hilang. → Task 1
2. Dua klik "Mulai scan" pada saat yang sama ketika tersisa satu tempat: hanya satu yang berjalan, yang lain mendapat pesan dan tidak meninggalkan scan kosong di riwayat. → Task 1
3. Kuota AI habis saat dua scan berjalan: keduanya menunggu lalu lanjut; tidak ada yang berakhir "tidak ada lagi yang bisa diuji" karena AI menolak. → Task 2
4. Berpindah website lewat dropdown saat halaman sebelumnya masih memuat: jawaban yang terlambat tidak menimpa isi scan yang baru dibuka. → Task 3
5. HUNTR tidak bisa dihubungi: dropdown tidak menampilkan "0 scan aktif" seolah-olah semuanya selesai. → Task 3
6. Scan yang dijeda diselesaikan saat tempatnya penuh: verifikasinya ikut memakai tempat, jadi ditolak dengan pesan yang sama, dan scannya tetap dijeda (bukan setengah selesai). → Task 1

## Bekal dari tahap 3

- Satu website sudah hanya punya satu scan aktif (`Engine::refuse_other_scan`), termasuk saat menyelesaikan scan yang dijeda.
- Setelah HUNTR menyala ulang, per website hanya scan terbaru yang dilanjutkan (`resume_running_tasks`).
- Setiap scan yang dikirim server sudah membawa jumlah perbaikannya (`fixes`) dan sebab berakhirnya (`end_reason`).
- Tombol "Lanjutkan", "Scan ulang", dan "Selesaikan scan" sudah nonaktif dengan keterangan bila website yang sama sedang discan (`store.busy()`).

## Struktur file

| File | Tugas |
|---|---|
| `src/db/websites.rs` | daftar scan aktif seluruh website |
| `src/db/mod.rs` | nilai batas di tabel `settings` |
| `src/agent/engine.rs` | menolak scan di atas batas, urutan lanjut setelah menyala |
| `src/server/websites.rs` | `GET /active-scans`, `GET/PUT /scan-limit` |
| `web/src/app/core/active-scans.ts` (baru) | satu sumber data scan aktif untuk seluruh aplikasi |
| `web/src/app/ui/active-scans-menu.ts` (baru) | dropdown di navbar |
| `web/src/app/ui/topbar.ts` | tempat dropdown |
| `web/src/app/pages/settings/speed.ts` | pilihan batas scan |
| `web/src/app/pages/website/{start-scan,progress,history,overview}.*` | tombol dan pesan saat batas tercapai |

---

### Task 1: Batas jumlah scan

**Files:** Modify `src/db/mod.rs`, `src/db/websites.rs`, `src/agent/engine.rs`, `src/server/websites.rs`. Test: di file yang sama.

**Interfaces — Produces:**
- `Database::scan_limit() -> usize` (kunci `settings.max_active_scans`; bawaan 2; nilai rusak atau di luar 1–4 dibaca sebagai 2) dan `Database::set_scan_limit(n: usize) -> Result<()>` (di luar 1–4 → Err).
- `Database::active_scans() -> Result<Vec<TaskRecord>>`: semua scan aktif, terbaru dulu, memakai syarat yang sama dengan `active_scan_of_website`.
- `Engine::ensure_can_start(website_id: i64) -> Result<()>` menggantikan `ensure_website_free`: pertama aturan per website (`refuse_other_scan`), lalu batas jumlah (`refuse_above_limit(own: Option<i64>, running: &HashMap<i64, RunningTask>)`). `start_task` dan `finish_scan` atas scan yang dijeda memakai keduanya.
- `GET /api/scan-limit` → `{ "limit": 2 }`; `PUT /api/scan-limit` `{ "limit": 3 }` → 200, di luar 1–4 → 400.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
fn limit_defaults_to_two_and_stays_in_range()   // tanpa nilai → 2; "abc" atau 9 di tabel → 2; set 0 dan 5 → Err; set 3 → 3
async fn third_scan_is_refused_by_name()        // 2 website aktif → start_task(ketiga) Err Conflict memuat kedua nama website dan "Pengaturan"
async fn paused_scans_and_fix_queues_take_no_place() // 1 berjalan + 1 dijeda + 1 selesai dengan antrean → start_task Ok
async fn verifying_scan_takes_a_place()         // 1 berjalan + 1 memverifikasi → ditolak
async fn refused_scan_leaves_nothing_behind()   // POST /websites/3/scans saat penuh → 409 dan daftar scan website 3 tetap kosong
async fn two_starts_at_once_fill_one_place()    // 1 aktif, dua start_task bersamaan → tepat satu Ok
async fn restart_resumes_only_what_fits()       // 3 'running', batas 2 → dua terbaru berjalan, yang lama 'paused'
async fn finishing_a_paused_scan_needs_a_place() // 2 berjalan + 1 dijeda → finish_scan(yang dijeda) Err Conflict dan statusnya tetap "paused"; 1 berjalan → Ok
async fn lowering_the_limit_stops_nothing()     // 2 berjalan, set 1 → keduanya tetap berjalan; scan baru ditolak
```

- [ ] **Step 2: Jalankan** `cargo test limit scan` — Expected: gagal kompilasi, `scan_limit` tidak ada.
- [ ] **Step 3: Implementasi.** Pemeriksaan jumlah berada di `start_task` dan `finish_scan`, di bawah kunci `running` yang sudah ada. Yang dihitung: gabungan `active_scans()` dan scan yang masih ada di peta `running`, tanpa scan itu sendiri. `resume_running_tasks` mengurutkan dari yang terbaru, melanjutkan sampai batas, dan menjeda sisanya dengan `pause_running_task`. `create_scan` menghapus lagi scan yang baru dibuat bila `start_task` menolaknya. Scan yang sedang memverifikasi saat HUNTR mati selalu dilanjutkan dan ikut dihitung. Pesan: `tr!("Sudah ada {} scan berjalan: {}. Tunggu, jeda, atau selesaikan salah satunya, atau ubah batasnya di Pengaturan.", "{} scans are already running: {}. Wait for one, pause or finish it, or change the limit in Settings.", …)` dengan daftar `SP-Lapor (Scan #7)`.
- [ ] **Step 4: Jalankan** `cargo test` — Expected: semua lulus.
- [ ] **Step 5: Commit** — `feat(scans): a limit for scans that run at the same time`

### Task 2: Dua scan tidak saling mengganggu

**Files:** Modify `src/agent/engine.rs` dan file lain hanya bila tesnya gagal. Test: `src/agent/engine.rs`, `src/server/websites.rs`.

**Interfaces — Consumes:** AI tiruan di `src/agent/testing.rs`. **Produces:**
- `GET /api/active-scans` → `{ "limit": 2, "scans": [{ …TaskRecord, "website_name", "progress", "fixes", "pending_approvals", "active": true|false }] }`: scan aktif terbaru dulu, lalu scan selesai yang antrean perbaikannya masih berjalan (`active: false`).

- [ ] **Step 1: Tulis tes yang gagal**

```rust
async fn active_scans_lists_running_verifying_and_preparing() // dijeda dan selesai tanpa antrean tidak ada; urutan dan "active" benar
async fn two_scans_keep_their_data_apart()     // dua website, AI tiruan melaporkan temuan berbeda → temuan, lalu lintas, dan tugas masing-masing hanya di scannya
async fn a_busy_ai_ends_neither_scan()         // AI menjawab 429 untuk keduanya, lalu normal → keduanya 'achieved' dengan temuan; tidak ada yang berakhir sebelum AI menjawab
async fn stopping_one_scan_leaves_the_other()  // jeda, selesaikan, dan hapus scan A → pekerja, antrean, dan izin scan B tidak berubah
```

- [ ] **Step 2: Jalankan** `cargo test active_scans two_scans busy_ai stopping_one` — Expected: tes pertama gagal (404); yang lain menunjukkan apakah ada kebocoran. Tes yang langsung lulus dibuktikan dengan merusak kodenya sebentar.
- [ ] **Step 3: Implementasi** alamat baru dan perbaikan untuk setiap kebocoran yang ditemukan.
- [ ] **Step 4: Jalankan** `cargo test` — Expected: semua lulus.
- [ ] **Step 5: Commit** — `feat(scans): one address for everything that runs now`

### Task 3: Dropdown "Scan aktif"

**Files:** Create `web/src/app/core/active-scans.ts`, `web/src/app/core/active-scans.spec.ts`, `web/src/app/ui/active-scans-menu.ts`, `web/src/app/ui/active-scans-menu.spec.ts`. Modify `web/src/app/ui/topbar.ts`, `web/src/app/api/huntr-api.ts`, `web/src/app/core/website-store.ts` dan halaman yang memulai, menjeda, atau menyelesaikan scan, `i18n/{id,en}.ts`.

**Interfaces — Consumes:** `GET /api/active-scans` dari Task 2. **Produces:**
- `ActiveScans` (root): `scans: Signal<ActiveScan[]>`, `limit: Signal<number>`, `known: Signal<boolean>` (false sebelum jawaban pertama dan selama HUNTR tidak bisa dihubungi), `full: Signal<boolean>`, `refresh(): void`. Bertanya setiap 5 detik selama ada isi, setiap 30 detik bila kosong, dan tidak bertanya saat tab tersembunyi; semua permintaannya `QUIET`.

Isi dropdown: tombol `Scan aktif: 2` (hanya angka dengan ikon di lebar ≤ 700 px); setiap baris berisi nama website, tahap (`progress.phase`), persentase dengan bilah tipis, dan "Menunggu persetujuan Anda" bila ada. Scan selesai yang masih menyiapkan perbaikan: "Menyiapkan perbaikan 2 dari 5", tanpa ikut dihitung di angka tombol. Kosong: "Tidak ada scan yang berjalan."

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// active-scans.spec: pewaktu palsu — ada isi → 5 detik; kosong → 30 detik; tab tersembunyi → tidak bertanya;
//   gagal → known() false dan daftar lama tidak dianggap terbaru; jawaban lama yang datang setelah refresh() diabaikan
// active-scans-menu.spec:
//   dua aktif + satu menyiapkan perbaikan → tombol "Scan aktif: 2", tiga baris, "Menyiapkan perbaikan 2 dari 5"
//   memilih baris dari /website/1/scan/3/temuan → /website/2/scan/7/temuan
//   memilih baris dari Beranda, Pengaturan, atau Riwayat → halaman utama scan itu (landingPage)
//   HUNTR tidak bisa dihubungi → tombol "Scan aktif: –", bukan 0
//   bahasa Inggris → "Active scans: 2"; tombol bisa dibuka dan ditutup dengan papan ketik
// website-shell.spec: pindah dari website 1 ke 2 sebelum jawaban website 1 datang → isi website 2 tidak tertimpa
```

- [ ] **Step 2: Jalankan** `npx ng test --watch=false` — Expected: gagal, berkas belum ada.
- [ ] **Step 3: Implementasi** dengan `app-menu` yang sudah ada. Memulai, menjeda, melanjutkan, dan menyelesaikan scan memanggil `ActiveScans.refresh()`.
- [ ] **Step 4: Jalankan** `npx ng test --watch=false` dan `npx ng build` — Expected: semua lulus, tanpa peringatan ukuran.
- [ ] **Step 5: Commit** — `feat(ui): active scans in the top bar of every page`

### Task 4: Batas di Pengaturan dan pesan saat penuh

**Files:** Modify `web/src/app/pages/settings/speed.ts`, `web/src/app/pages/website/start-scan.ts` (tes baru `start-scan.spec.ts`), `progress.{ts,html}`, `history.ts`, `overview.ts`, `web/src/app/api/huntr-api.ts`, `i18n/{id,en}.ts`, spec masing-masing.

**Interfaces — Consumes:** `ActiveScans.full`, `GET/PUT /api/scan-limit`.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// settings.spec: tab Kecepatan → "Scan bersamaan" dengan pilihan 1–4, 2 terpilih; memilih 3 → PUT { limit: 3 } dan "Tersimpan"; gagal → pilihan kembali ke 2
// start-scan.spec: penuh → tombol Mulai nonaktif, menyebut scan yang berjalan dan tautan ke Pengaturan; satu scan selesai → aktif lagi tanpa memuat ulang
// progress.spec dan history.spec: penuh → "Lanjutkan" dan, untuk scan yang dijeda, "Selesaikan scan" nonaktif dengan keterangan yang sama
```

- [ ] **Step 2: Jalankan** `npx ng test --watch=false` — Expected: gagal.
- [ ] **Step 3: Implementasi.** Keterangan di bawah pilihan: "Setiap scan memakai kuota AI yang sama. Dengan kunci gratis, 1 scan biasanya lebih cepat selesai daripada 2." Server tetap penentu akhir; tombol nonaktif hanya membantu.
- [ ] **Step 4: Jalankan** `npx ng test --watch=false` — Expected: semua lulus.
- [ ] **Step 5: Commit** — `feat(ui): choose how many scans run at the same time`

### Task 5: Coba pada salinan dan pasang

- [ ] **Step 1: Coba pada salinan** (database dan `sample/` disalin, dua SP-Lapor salinan di port berbeda, AI tiruan di `127.0.0.1`):
  - Dua scan berjalan bersamaan; dropdown menunjukkan keduanya di Beranda, Pengaturan, dan halaman website.
  - Scan ketiga ditolak dengan pesan; setelah satu dijeda, bisa dimulai.
  - Pindah lewat dropdown di setiap halaman scan → menu yang sama, isi scan yang lain.
  - HUNTR dimatikan saat dua scan berjalan → keduanya lanjut setelah menyala.
  - Temuan, lalu lintas, dan browser kedua scan tidak bercampur.
  - Halaman yang berubah diperiksa dalam dua bahasa, dua tema, lebar 1280 dan 375, tanpa error konsol.
- [ ] **Step 2: Perbarui README** (dua bahasa) dan screenshot yang menampilkan navbar. Commit — `docs: two scans at the same time`
- [ ] **Step 3: Pasang di HUNTR asli** setelah review: tidak ada scan aktif, hentikan, build, jalankan. Harapan: website, scan, dan temuan lama utuh.

## Setelah semua task

Review seluruh perubahan oleh pembaca segar memakai dokumen desain dan bagian Review Focus, perbaiki temuan penting dengan TDD, push, lalu laporkan bahwa keempat tahap selesai beserta hal-hal kecil yang ditunda.
