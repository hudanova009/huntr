# HAVEN Tahap 3: Perbaikan Otomatis dan Scan Ulang — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Setiap temuan mendapat usulan perbaikan tanpa diminta, scan berakhir dengan sebab yang jelas, dan scan ulang menunjukkan apa yang baru, masih ada, atau tidak muncul lagi.

**Architecture:** Antrean perbaikan disimpan di tabel `fix_jobs` dan dikerjakan satu pekerja per scan di dalam `Engine`, terpisah dari pencarian celah. Perbandingan scan adalah fungsi murni di `src/compare.rs`, dihitung saat diminta dari temuan yang sudah tersimpan. Uji ulang memakai mesin verifikasi browser yang ada, tetapi keputusan akhirnya diambil server dari bukti lalu lintas, bukan dari ucapan AI.

**Tech Stack:** Rust/Tokio/Axum 0.8, SQLite (rusqlite), Angular 22.3 (signals), vitest + jsdom, Playwright sidecar.

**Spec:** `docs/superpowers/specs/2026-12-25-haven-website-first-design.md` (bagian 5 "Uji ulang", 6, 7, 9, dan 13)

## Global Constraints

- Branch `aptiscan`; tidak ada commit ke `main`.
- Kode pengguna hanya berubah setelah klik **Konfirmasi & Terapkan** atau **Batalkan perbaikan**. Pekerja otomatis hanya boleh **menyimpan usulan**; tidak ada jalur dari pekerja ke `apply_patch`.
- Semua akses file dibatasi di dalam folder yang dipilih.
- Kunci LLM hanya diisi pemilik di Pengaturan. Tes memakai layanan AI tiruan di `127.0.0.1` tanpa kunci.
- Pengujian dibatasi pada host **dan port** website serta lingkup tambahannya; path tidak dibatasi.
- Teks yang dibaca pengguna memakai `tr!("…", "…")` di server dan kamus `i18n/{id,en}.ts` di tampilan. Teks AI mengikuti `localized(...)`.
- `verified_fixed` hanya diberikan bila PoC tidak berhasil lagi **dan** halamannya tetap berfungsi.
- "Tidak muncul lagi" selalu disertai catatan bahwa itu bukan bukti sudah diperbaiki.
- Kolom database baru ditambahkan dengan nilai bawaan; data lama tidak diubah dan salinan database dibuat sebelum migrasi (cara yang sama dengan tahap 1).
- Rute API lama tetap ada.
- Perintah tes server: `cargo test`. Perintah tes tampilan: `npx ng test --watch=false` di `web/`.

## Review Focus

1. HAVEN mati saat sebuah perbaikan sedang dikerjakan: pekerjaan itu diulang setelah menyala, tidak hilang dan tidak menghasilkan dua usulan. → Task 3
2. Kuota AI habis di tengah antrean: antrean menunggu lalu mencoba lagi; temuan tidak ditandai gagal permanen. → Task 3
3. Patch diterapkan tetapi aplikasi belum dijalankan ulang: scan kedua tidak membuat usulan kembar, melainkan mengingatkan. → Task 7
4. Aplikasi mati saat uji ulang: hasilnya "Tidak pasti", bukan "Sudah tertutup". → Task 6
5. Scan sebelumnya berhenti di tengah jalan atau berjenis lain: tidak dipakai sebagai pembanding. → Task 7

## Struktur file

| File | Tugas |
|---|---|
| `src/db/mod.rs`, `src/db/migrate.rs` | kolom dan tabel baru |
| `src/db/fixes.rs` (baru) | antrean `fix_jobs` dan tautan patch |
| `src/agent/fixer.rs` (baru) | pekerja antrean satu scan |
| `src/agent/engine.rs` | akhir scan, satu scan aktif, menjalankan pekerja |
| `src/agent/remediation.rs` | alat `use_existing_fix`, usulan basi |
| `src/agent/retest.rs` (baru) | uji ulang berbasis bukti |
| `src/compare.rs` (baru) | kunci temuan dan perbandingan |
| `src/security/intercept.rs` | batas port |
| `web/src/app/pages/website/{findings,finding-card,progress,overview}.*` | keadaan antrean, label, akhir scan |

---

### Task 1: Satu scan aktif dan akhir scan yang jelas

**Files:** Modify `src/db/mod.rs`, `src/db/migrate.rs`, `src/agent/engine.rs`, `src/server/mod.rs`, `src/server/websites.rs`. Test: di file yang sama.

**Interfaces — Produces:**
- Kolom `explorations.end_reason TEXT NOT NULL DEFAULT ''` dan `TaskRecord.end_reason: String` dengan nilai `goals_met | nothing_left | budget | owner | ''`.
- `Database::finish_task(id: i64, reason: &str) -> Result<()>`: status `achieved` + sebabnya, hanya bila status sekarang `running` atau `paused`.
- `Database::active_scan_of_website(website_id: i64) -> Result<Option<i64>>`: scan berstatus `running`, atau `achieved` dengan verifikasi `pending`/`running`.
- `POST /api/tasks/{id}/finish` → `{ "task": TaskRecord }`.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
// engine/db
fn only_one_active_scan_per_website()      // scan 1 running → start_task(2) Err memuat "Scan #1"; setelah scan 1 paused → Ok
fn verifying_scan_counts_as_active()       // achieved + pending → active_scan_of_website == Some(1); + done → None
fn other_website_is_not_blocked()          // scan running di website A tidak menghalangi website B
async fn three_empty_rounds_end_the_scan() // AI tiruan menjawab tanpa alat 3 ronde → status achieved, end_reason "nothing_left"
async fn new_work_resets_the_empty_rounds()// ronde 2 membuat intent → hitungan kembali 0, scan masih running
async fn used_up_budget_finishes_and_still_verifies() // end_reason "budget"; verification_status bukan "pending"
async fn owner_can_finish_a_scan()         // POST finish → achieved, "owner"; scan yang sudah selesai → 409
fn all_goals_met_sets_the_reason()         // prove_goal terakhir → "goals_met"
async fn pause_only_stops_a_running_scan()  // pause pada scan achieved → 409 dan status tetap achieved
```

- [ ] **Step 2: Jalankan** `cargo test` → gagal karena fungsi belum ada.
- [ ] **Step 3: Implementasi.** Hitungan ronde kosong adalah variabel lokal `run_task_loop`: ronde dianggap kosong bila jumlah node `intent` dan `finding` sama sebelum dan sesudahnya serta AI menjawab tanpa error. Ronde yang gagal karena error AI tidak dihitung. `pause_task` hanya mengubah scan yang berstatus `running`, supaya "Jeda" yang ditekan tepat saat scan selesai tidak mengubahnya jadi terjeda. Di antarmuka, "Lanjutkan" mati selama scan lain dari website yang sama masih aktif. `create_scan` dan `resume` memakai pemeriksaan yang sama dan menjawab 409 `tr!("Scan #{} website ini masih berjalan.", …)`.
- [ ] **Step 4: Jalankan** `cargo test` → lulus.
- [ ] **Step 5: Commit** — `feat(engine): one active scan per website and a clear end of every scan`

### Task 2: Batas port

**Files:** Modify `src/security/intercept.rs`. Test: di file yang sama.

**Interfaces — Produces:** `target_matches_scope(host: &str, port: Option<u16>, scopes: &[ScopeRule]) -> bool`. `host_matches_scope` tetap ada dan memanggilnya dengan `None`.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
fn url_scope_limits_the_port()
// lingkup http://127.0.0.1:3000 → :3000 boleh, :8787 ditolak, tanpa port (=80) ditolak
// lingkup https://contoh.id → 443 boleh, 8443 ditolak; path lain di port sama boleh
fn domain_and_ip_scopes_allow_any_port()   // lingkup lama berjenis domain/ip tidak berubah
fn haven_itself_is_refused()               // alamat HAVEN (8787–8789) ditolak walau host-nya ada di lingkup domain/ip
```

- [ ] **Step 2: Jalankan** → gagal.
- [ ] **Step 3: Implementasi**; semua pemanggil (`web_fetch`, `raw_http`, `race_http`, `browser_navigate`, `identity_diff`, `auth_login`) ikut memeriksa port.
- [ ] **Step 4: Jalankan** `cargo test` → lulus.
- [ ] **Step 5: Commit** — `feat(scope): the allowed address includes its port`

### Task 3: Antrean perbaikan

**Files:** Create `src/db/fixes.rs`, `src/agent/fixer.rs`. Modify `src/db/mod.rs`, `src/agent/engine.rs`, `src/agent/tools.rs`, `src/server/mod.rs`.

**Interfaces — Produces:**
- Tabel `fix_jobs(id, finding_id UNIQUE, exploration_id, state, error, attempts, created_at, updated_at)`; `state`: `queued | working | ready | failed`.
- `Database::{enqueue_fix(finding_id), next_fix(exploration_id) -> Option<FixJob>, finish_fix(id, Result<(), String>), requeue_fix(id), list_fix_jobs(exploration_id)}`.
- Kolom `explorations.fixes_paused INTEGER NOT NULL DEFAULT 0`.
- `Engine::start_fixer(exploration_id)`; paling banyak satu pekerja per scan.
- `GET /api/findings?task_id=` menambahkan `fix: { state, error } | null` pada tiap temuan.
- `POST /api/findings/{id}/fix` → 202 (antre atau coba lagi). `POST /api/tasks/{id}/fixes/{pause|resume}`.

- [ ] **Step 1: Tulis tes yang gagal** (AI tiruan: server Axum kecil di port acak sebagai profil `openai` tanpa kunci)

```rust
async fn new_finding_gets_a_proposal_without_a_click()   // report_finding → job ready, 1 patch 'proposed', isi file tidak berubah
async fn functional_bug_is_queued_too()
async fn no_code_source_means_no_job()                   // fix == null; tidak ada error
async fn jobs_run_one_at_a_time()                        // 3 temuan → tidak pernah >1 'working'
async fn restart_resumes_the_working_job()               // 'working' saat mulai → 'queued' → tepat 1 usulan
async fn busy_ai_waits_and_tries_again()                 // 429 dua kali lalu berhasil → ready; state tidak pernah 'failed'
async fn real_failure_is_kept_with_its_reason()          // AI berhenti tanpa usulan → failed + sebab; POST fix → queued
async fn pausing_the_scan_pauses_its_fixes()             // jeda → tidak ada job baru diambil; lanjut → selesai
async fn queue_goes_on_after_the_scan_finished()
async fn starting_a_new_scan_stops_the_old_queue()       // antrean scan lama: fixes_paused = 1
```

- [ ] **Step 2: Jalankan** → gagal.
- [ ] **Step 3: Implementasi.** Pekerja menunggu 30 detik setelah error sementara (429, 503, waktu habis), tanpa menambah `attempts`. Saat scan mulai, folder/SSH dicoba dibaca; kegagalan dicatat sebagai aktivitas `error` dan scan tetap berjalan.
- [ ] **Step 4: Jalankan** `cargo test` → lulus.
- [ ] **Step 5: Commit** — `feat(fixes): fixes are prepared by themselves, one at a time`

### Task 4: Satu patch untuk beberapa temuan

**Files:** Modify `src/db/fixes.rs`, `src/agent/remediation.rs`, `src/server/mod.rs`.

**Interfaces — Produces:** Tabel `patch_findings(patch_id, finding_id, PRIMARY KEY(patch_id, finding_id))`; alat AI `use_existing_fix { patch_id, reason }`; `list_finding_patches(finding_id)` juga mengembalikan patch yang tertaut, dengan `shared_with: Vec<i64>`.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
async fn same_cause_links_to_the_existing_fix()   // AI memanggil use_existing_fix → tidak ada patch baru; kedua temuan memuat patch itu
async fn only_open_fixes_of_the_same_scan_can_be_linked() // patch scan lain / ditolak → alat menjawab error, AI diberi kesempatan lagi
async fn confirming_counts_for_every_linked_finding()     // apply → kedua temuan berstatus 'applied' di kartunya; undo → keduanya kembali
```

- [ ] **Step 2: Jalankan** → gagal. **Step 3: Implementasi**; daftar patch yang menunggu dan yang sudah diterapkan (id, file, sebab) disertakan di pesan awal AI.
- [ ] **Step 4: Jalankan** → lulus. **Step 5: Commit** — `feat(fixes): findings with the same cause share one fix`

### Task 5: Usulan yang tidak cocok lagi disiapkan ulang

**Files:** Modify `src/agent/remediation.rs`, `src/db/mod.rs`.

**Interfaces — Produces:** Kolom `finding_patches.stale INTEGER NOT NULL DEFAULT 0`; `mark_stale_proposals(db, source, rel_path, exploration_id) -> Result<Vec<i64>>` dipanggil setelah `apply_patch` dan `undo_patch` berhasil.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
async fn overlapping_proposal_is_prepared_again()   // dua usulan pada baris sama; apply #1 → #2 stale, temuannya kembali 'queued', usulan baru 'proposed'
async fn untouched_proposals_stay()                 // usulan di baris lain tetap berlaku
async fn the_new_proposal_still_waits_for_a_click() // file hanya berisi perubahan #1
async fn stale_proposal_cannot_be_confirmed()       // apply → 409 dengan penjelasan
```

- [ ] **Step 2: Jalankan** → gagal. **Step 3: Implementasi. Step 4: Jalankan** → lulus.
- [ ] **Step 5: Commit** — `feat(fixes): proposals that no longer fit are prepared again`

### Task 6: Uji ulang berbasis bukti

**Files:** Create `src/agent/retest.rs`. Modify `src/agent/prompts.rs`, `src/agent/tools.rs`, `src/server/mod.rs`, `src/db/mod.rs`.

**Interfaces — Produces:**
- `enum RetestOutcome { Closed, StillOpen, Unsure }` dan `fn judge(claim: &RetestClaim, traffic: &[(u16, String)]) -> RetestOutcome`.
- Alat AI `report_retest { poc_works: bool, page_works: bool, notes: string }`.
- `POST /api/patches/{id}/retest` → 202; kolom `finding_patches.retest_state` (`'' | running | closed | open | unsure`) dan `retest_result` (penjelasan).

- [ ] **Step 1: Tulis tes yang gagal**

```rust
fn closed_needs_a_dead_poc_and_a_living_page()  // poc_works=false, page_works=true, jawaban 200 → Closed
fn server_errors_are_never_a_fix()              // ada 5xx → Unsure
fn no_request_means_unsure()                    // tidak ada lalu lintas selama uji → Unsure
fn working_poc_is_still_open()
async fn closed_marks_patch_and_finding()       // patch 'verified_fixed', temuan 'fixed'
async fn unsure_changes_nothing()               // status patch tetap 'applied'
async fn only_applied_fixes_are_retested()      // 'proposed' → 409
async fn retest_waits_for_the_running_scan()    // scan website itu aktif → 409 "tunggu scan selesai"
```

- [ ] **Step 2: Jalankan** → gagal. **Step 3: Implementasi**; hasil *Masih terbuka* selalu memuat pengingat menjalankan ulang aplikasi. Uji ulang yang terputus karena HAVEN mati kembali ke `''`.
- [ ] **Step 4: Jalankan** → lulus. **Step 5: Commit** — `feat(retest): a fix counts as proven only with evidence`

### Task 7: Perbandingan dengan scan sebelumnya

**Files:** Create `src/compare.rs`. Modify `src/agent/fixer.rs`, `src/agent/engine.rs`, `src/agent/remediation.rs`, `src/server/mod.rs`.

**Interfaces — Produces:**
- `fn finding_key(f: &FindingRecord) -> Option<String>` — `jenis|kelompok|METODE|/path`; path dari PoC, angka pada segmen path menjadi `{n}`, query dibuang.
- `fn vuln_group(class: &str, name: &str) -> &'static str` — `sqli | xss | access | auth | ssrf | rce | path | csrf | config | info | logic | other`.
- `fn compare(before: &[FindingRecord], now: &[FindingRecord]) -> Comparison` dengan `Comparison { new: Vec<i64>, still: Vec<(i64, i64)>, gone: Vec<i64> }` (`still`: sekarang, sebelumnya).
- `Database::comparison_base(scan_id) -> Result<Option<TaskRecord>>` — scan selesai terakhir sebelum scan ini, website dan `scan_type` sama, verifikasi tuntas.
- `GET /api/tasks/{id}/comparison` → `{ base: { id, created_at } | null, finished: bool, labels: { [finding_id]: "new" | "still" }, gone: FindingRecord[] }`.

- [ ] **Step 1: Tulis tes yang gagal**

```rust
fn key_ignores_the_name_and_the_payload()   // "GET /search?q=' OR 1=1" dan "GET http://h:1/search?q=x" dengan nama berbeda → kunci sama
fn key_keeps_method_and_path()              // POST /login ≠ GET /login; /api/users/5 == /api/users/9
fn unreadable_path_is_always_new()
fn two_findings_with_one_key_pair_up()      // dua lama, satu baru → 1 still; tidak ada id yang muncul dua kali
fn base_is_the_last_finished_scan_of_the_same_kind() // jenis lain, terhenti, dan scan sesudahnya dilewati
fn first_scan_has_no_base()
async fn judgements_carry_over()            // false_positive/ignored pada scan lama → ikut pada temuan 'still'
async fn applied_fix_is_not_proposed_again()// patch lama 'applied' dan potongannya ada di file → job 'ready' tanpa patch baru, `fix.note = "restart"`
async fn undecided_fix_is_reused()          // patch lama 'proposed' masih cocok → disalin ke temuan baru, AI tidak dipanggil
async fn old_scan_fixes_can_only_be_undone()// scan baru ada → apply patch scan lama 409; undo tetap boleh
async fn planner_hears_the_old_findings_first() // pesan pertama perencana memuat temuan pembanding
```

- [ ] **Step 2: Jalankan** → gagal. **Step 3: Implementasi. Step 4: Jalankan** `cargo test` → lulus.
- [ ] **Step 5: Commit** — `feat(compare): what is new, still there, or no longer seen`

### Task 8: Tampilan antrean dan akhir scan

**Files:** Modify `web/src/app/api/haven-api.ts`, `pages/website/{finding-card,findings,progress,overview}.*`, `core/scan-status.ts`, kamus. Delete `core/patch-jobs.ts` beserta pemakaiannya.

**Interfaces — Consumes:** `FindingRecord.fix`, `POST /findings/{id}/fix`, `POST /tasks/{id}/fixes/{pause|resume}`, `POST /tasks/{id}/finish`, `TaskRecord.end_reason`.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// kartu: queued/working → 'Mencari kode…'; ready → diff; failed → sebabnya + 'Coba lagi'; fix null tanpa sumber kode → tautan 'Atur sumber kode'
// kartu: temuan belum diverifikasi → label 'Belum diverifikasi', tombol Konfirmasi tetap ada
// kartu: patch bersama → 'Perbaikan ini juga menutup temuan #4'
// store: pemantauan berlanjut selama ada job queued/working walau scan sudah selesai
// progres: 'Perbaikan disiapkan 2 dari 5' terpisah dari persen pencarian; tombol 'Jeda perbaikan' ↔ 'Lanjutkan perbaikan'
// progres: 'Selesaikan scan' bertanya sekali lagi, lalu memanggil finish
// ringkasan: sebab berakhir tampil untuk keempat nilai end_reason dalam dua bahasa
```

- [ ] **Step 2: Jalankan** `npx ng test --watch=false` → gagal. **Step 3: Implementasi. Step 4: Jalankan** tes dan `npx ng build` (keluaran ke folder sementara) → lulus.
- [ ] **Step 5: Commit** — `feat(ui): fixes that prepare themselves and how a scan ended`

### Task 9: Tampilan perbandingan dan uji ulang

**Files:** Modify `pages/website/{findings,finding-card,overview,history}.*`, `pages/home/home.*`, kamus, `src/report/mod.rs`.

**Interfaces — Consumes:** `GET /tasks/{id}/comparison`, `finding_patches.retest_state`.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// temuan: label 'Baru' / 'Masih ada'; tanpa pembanding tidak ada label
// temuan: bagian 'Tidak muncul lagi' hanya setelah scan selesai, dengan kalimat 'Ini bukan bukti sudah diperbaiki.'
// kartu: fix.note 'restart' → 'Perbaikannya sudah ada di kode. Jalankan ulang aplikasi Anda, lalu scan ulang.'
// setelah Konfirmasi: 'Jalankan ulang aplikasi Anda bila perlu, lalu Scan ulang.'
// uji ulang: running → 'Sedang diuji…'; closed/open/unsure → teks dan warna masing-masing
// scan lama: tombol Konfirmasi hilang dengan alasan; Batalkan perbaikan tetap ada
// ringkasan: '2 baru, 3 masih ada, 1 tidak muncul lagi dibanding Scan #3'
```

- [ ] **Step 2: Jalankan** → gagal. **Step 3: Implementasi**; laporan MD/CSV/JSON mendapat keterangan perbandingan (nama kolom CSV baru: `comparison`). **Step 4: Jalankan** kedua rangkaian tes → lulus.
- [ ] **Step 5: Commit** — `feat(ui): compare a scan with the one before`

### Task 10: Coba pada salinan dan pasang

- [ ] **Step 1: Coba pada salinan** (database, kunci, dan `sample/` disalin; port terpisah; AI tiruan di `127.0.0.1`):
  - Scan SP-Lapor → temuan `/search` mendapat usulan tanpa klik; file salinan tidak berubah.
  - Konfirmasi dua patch di `server.js` berurutan → keduanya ada di file akhir.
  - Uji ulang sebelum aplikasi dijalankan ulang → "Masih terbuka"; sesudahnya → "Sudah tertutup"; aplikasi dimatikan → "Tidak pasti".
  - Scan kedua → label perbandingan benar; temuan yang sudah diperbaiki ada di "Tidak muncul lagi".
  - HAVEN dimatikan saat "Mencari kode…" → dilanjutkan setelah menyala.
  - Semua halaman yang berubah diperiksa dalam dua bahasa, dua tema, lebar 1280 dan 375, tanpa error konsol.
- [ ] **Step 2: Perbarui README** bagian perbaikan dan scan ulang. Commit — `docs: automatic fixes and scan comparison`
- [ ] **Step 3: Pasang di HAVEN asli** setelah review: tidak ada scan aktif, hentikan, build, jalankan. Harapan: website, scan, dan temuan lama utuh.

## Setelah semua task

Review seluruh perubahan oleh pembaca segar memakai dokumen desain dan bagian Review Focus, perbaiki temuan penting dengan TDD, push, lalu tulis rencana tahap 4 (dropdown scan aktif dan dua scan bersamaan).
