# HUNTR Tahap 1: Fondasi Website dan Patch Aman — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Scan melekat pada website, konfigurasi kode dan akun uji dimiliki website, dan patch tidak lagi terpotong, saling menimpa, atau diklaim "fixed" tanpa bukti.

**Architecture:** Tabel `websites` baru menjadi induk `explorations`; data lama dipindahkan lewat migrasi berversi (`PRAGMA user_version`) dalam satu transaksi dengan salinan database. Patch berubah dari "isi seluruh file" menjadi pasangan potongan yang diterapkan ke isi file saat itu, dengan logika murni di satu modul yang dipakai folder lokal dan SSH. Tampilan lama tetap bekerja karena rute `/tasks/{id}/…` diteruskan ke website milik scan.

**Tech Stack:** Rust 2021, Axum 0.8, rusqlite 0.32 (bundled), russh-sftp 2, `url` 2, `similar` 2; Angular 22 (perubahan kecil).

**Spec:** `docs/superpowers/specs/2026-12-25-huntr-website-first-design.md` (bagian 4, 5, 9; urutan di bagian 10)

## Global Constraints

- Branch `aptiscan`; tidak ada commit ke `main`.
- Kode proyek pengguna hanya berubah lewat rute terapkan/batalkan yang dipicu klik programmer.
- Semua akses file melewati `sanitize_local_path` / `sanitize_remote_path`.
- Rahasia tetap terenkripsi; field rahasia tetap `#[serde(skip_serializing)]`. AAD lama (`task_credentials.password`, `task_credentials.auth_header`, `task_credentials.cookies`, `task_ssh_targets.secret`) dipertahankan agar ciphertext bisa disalin tanpa dibuka.
- Satu halaman baca: baris utuh, paling banyak 10.000 karakter.
- `.huntr.bak` tidak pernah ditimpa. Cabang git: `huntr-fix/scan-<id>`.
- Semua pesan untuk pengguna berbahasa Indonesia.
- Daemon yang berjalan mengunci `target/release/huntr.exe`; hentikan sebelum build rilis.
- Database asli `data/huntr.db` baru dimigrasikan setelah Task 8 lulus pada salinannya.

## Review Focus

1. File berakhiran baris Windows (CRLF) sementara AI menulis LF: patch tetap cocok dan CRLF dipertahankan. → Task 1
2. Alamat yang sama ditulis berbeda (`HTTP://Host:80/` dan `http://host`): dianggap satu website. → Task 2
3. Beberapa scan lama di satu website punya folder/SSH berbeda: yang terbaru dipakai, akun uji tidak hilang. → Task 3
4. Migrasi gagal di tengah: data lama utuh dan HUNTR menolak jalan. → Task 3
5. File diedit manual setelah patch diusulkan: file tidak disentuh, muncul pesan "buat ulang". → Task 6

## File Structure

| File | Tanggung jawab |
|---|---|
| `src/patching.rs` (baru) | Logika murni: halaman teks, ganti dan balikkan potongan |
| `src/website.rs` (baru) | Normalisasi alamat dan `url_key` |
| `src/db/migrate.rs` (baru) | Migrasi berversi dan salinan database |
| `src/db/websites.rs` (baru) | CRUD website, konfigurasi per website |
| `src/db/mod.rs` | Skema, `create_task` terhubung ke website, kolom patch baru |
| `src/localfs/mod.rs`, `src/ssh/mod.rs` | Tulis dan batalkan potongan; pencarian tanpa `.huntr.bak` |
| `src/agent/remediation.rs` | Loop AI: baca berhalaman, simpan potongan, sebab gagal yang jujur |
| `src/server/mod.rs` | Rute website; terapkan, tolak, batalkan, uji ulang |

---

### Task 1: Logika patch murni

**Files:**
- Create: `src/patching.rs`
- Modify: `src/main.rs` (`mod patching;`)

**Interfaces:**
- Produces:
  - `pub fn page_text(content: &str, start_line: usize, max_chars: usize) -> anyhow::Result<String>`
  - `pub enum BlockError { EmptySearch, EmptyReplacement, Unchanged, NotFound, Ambiguous(usize) }` dengan `Display` berbahasa Indonesia, `PartialEq`, `Debug`, `std::error::Error`
  - `pub fn apply_block(current: &str, search: &str, replace: &str) -> Result<String, BlockError>`
  - `pub fn revert_block(current: &str, search: &str, replace: &str) -> Result<String, BlockError>`
  - `pub fn validate_proposal(current: &str, search: &str, replace: &str) -> Result<String, BlockError>`

- [ ] **Step 1: Tulis tes yang gagal** (di `src/patching.rs`, `mod tests`)

```rust
#[test]
fn page_reaches_code_beyond_first_page() {
    let content: String = (1..=500).map(|n| format!("line {n} {}\n", "x".repeat(40))).collect();
    let first = page_text(&content, 1, 10_000).unwrap();
    assert!(first.starts_with("[baris 1–"));
    assert!(first.contains("dari 500]"));
    assert!(!first.contains("line 400 "));
    assert!(first.contains("start_line="));
    let later = page_text(&content, 400, 10_000).unwrap();
    assert!(later.contains("line 400 ") && later.contains("line 500 "));
    assert!(!later.contains("start_line="));
    assert!(page_text(&content, 501, 10_000).is_err());
}

#[test]
fn page_cuts_a_single_huge_line() {
    let out = page_text(&"a".repeat(50_000), 1, 10_000).unwrap();
    assert!(out.chars().count() < 10_300);
    assert!(out.contains("[baris dipotong]"));
}

#[test]
fn second_block_keeps_the_first_fix() {
    let v0 = "a = 1\nb = 2\nc = 3\n";
    let v1 = apply_block(v0, "a = 1", "a = 10").unwrap();
    let v2 = apply_block(&v1, "c = 3", "c = 30").unwrap();
    assert_eq!(v2, "a = 10\nb = 2\nc = 30\n");
    assert_eq!(revert_block(&v2, "a = 1", "a = 10").unwrap(), "a = 1\nb = 2\nc = 30\n");
}

#[test]
fn crlf_file_matches_lf_block_and_stays_crlf() {
    let out = apply_block("x\r\ny\r\nz\r\n", "x\ny", "x\nY2").unwrap();
    assert_eq!(out, "x\r\nY2\r\nz\r\n");
}

#[test]
fn unsafe_blocks_are_refused() {
    assert_eq!(apply_block("a\na\n", "a", "b"), Err(BlockError::Ambiguous(2)));
    assert_eq!(apply_block("a\n", "zz", "b"), Err(BlockError::NotFound));
    assert_eq!(apply_block("a\n", "", "b"), Err(BlockError::EmptySearch));
    assert_eq!(validate_proposal("a\n", "a", "  "), Err(BlockError::EmptyReplacement));
    assert_eq!(validate_proposal("a\n", "a", "a"), Err(BlockError::Unchanged));
    // Hasil yang tidak bisa dibatalkan dengan pasti juga ditolak.
    assert_eq!(validate_proposal("a\nb\n", "a", "b"), Err(BlockError::Ambiguous(2)));
}
```

- [ ] **Step 2: Pastikan gagal** — `cargo test patching::` → gagal kompilasi, fungsi belum ada.
- [ ] **Step 3: Implementasikan kelima antarmuka di atas.** Potongan dicoba dalam bentuk LF lalu CRLF; bentuk yang cocok menentukan akhir baris pengganti, dan bentuk yang identik hanya dihitung sekali. `validate_proposal` memanggil `apply_block`, lalu memastikan `revert_block` pada hasilnya mengembalikan isi awal. Format kepala halaman: `[baris X–Y dari Z]`; ekor bila masih ada sisa: `[lanjut: panggil lagi dengan start_line=N]`.
- [ ] **Step 4: Pastikan lulus** — `cargo test patching::` → 5 lulus.
- [ ] **Step 5: Commit** — `feat(patch): paged reads and block-level apply/revert core`

---

### Task 2: Alamat website

**Files:**
- Create: `src/website.rs`
- Modify: `src/main.rs` (`mod website;`)

**Interfaces:**
- Produces:
  - `pub struct SiteAddress { pub url: String, pub key: String, pub label: String }`
  - `pub fn parse_site_url(raw: &str) -> anyhow::Result<SiteAddress>` (hanya `http`/`https`)
  - `pub fn address_from_scope(scope: &[(String, String)]) -> Option<SiteAddress>` (pasangan `(kind, value)`)

- [ ] **Step 1: Tulis tes yang gagal**

```rust
#[test]
fn equivalent_addresses_share_a_key() {
    let k = |s: &str| parse_site_url(s).unwrap().key;
    assert_eq!(k("HTTP://Example.COM:80/"), k("http://example.com"));
    assert_eq!(k("https://a.id:443/app/?q=1#x"), k("https://a.id/app"));
    assert_ne!(k("https://a.id/app1"), k("https://a.id/app2"));
    assert_ne!(k("http://127.0.0.1:3000"), k("http://127.0.0.1:4350"));
    assert_ne!(k("http://a.id"), k("https://a.id"));
}

#[test]
fn rejects_non_web_addresses_and_drops_userinfo() {
    assert!(parse_site_url("ftp://a.id").is_err());
    assert!(parse_site_url("a.id").is_err());
    assert!(!parse_site_url("https://u:p@a.id/").unwrap().url.contains("u:p"));
}

#[test]
fn scope_prefers_url_then_domain_then_ip() {
    let p = |k: &str, v: &str| (k.to_string(), v.to_string());
    let a = address_from_scope(&[p("ip", "127.0.0.1"), p("url", "http://127.0.0.1:3000")]).unwrap();
    assert_eq!(a.key, "http://127.0.0.1:3000");
    assert_eq!(address_from_scope(&[p("domain", "*.a.id")]).unwrap().key, "https://a.id");
    assert_eq!(address_from_scope(&[p("ip", "10.0.0.5")]).unwrap().key, "http://10.0.0.5");
    assert!(address_from_scope(&[p("cidr", "10.0.0.0/8")]).is_none());
    assert!(address_from_scope(&[]).is_none());
}
```

- [ ] **Step 2: Pastikan gagal** — `cargo test website::` → gagal kompilasi.
- [ ] **Step 3: Implementasikan** dengan crate `url`. `label` adalah host, ditambah port bila tidak bawaan, ditambah path. Nilai `domain` yang sudah memuat `http(s)://` diparse sebagai URL.
- [ ] **Step 4: Pastikan lulus** — `cargo test website::` → 3 lulus.
- [ ] **Step 5: Commit** — `feat(website): canonical site address and key`

---

### Task 3: Skema website dan migrasi

**Files:**
- Create: `src/db/migrate.rs`
- Modify: `src/db/mod.rs` (`SCHEMA_SQL`, `open`, `open_in_memory`)

**Interfaces:**
- Consumes: `website::address_from_scope`.
- Produces:
  - `pub(crate) const SCHEMA_VERSION: i64 = 1`
  - `pub(crate) fn backup_before_migration(path: &Path) -> Result<Option<PathBuf>>` → `<nama>.sebelum-v1.bak`
  - `pub(crate) fn migrate(conn: &mut Connection) -> Result<()>`
  - Tabel:
    - `websites(id, name, url DEFAULT '', url_key UNIQUE, extra_scope DEFAULT '[]', screenshot BLOB, screenshot_at, screenshot_error DEFAULT '', created_at, updated_at)`
    - `website_credentials`, `website_ssh_targets`, `website_local_code`: kolom sama dengan tabel lamanya, `exploration_id` diganti `website_id … REFERENCES websites(id) ON DELETE CASCADE`
    - `explorations` + `website_id INTEGER REFERENCES websites(id) ON DELETE CASCADE`, `scan_type TEXT NOT NULL DEFAULT 'custom'`
    - `finding_patches` + `search_block`, `replace_block` (`TEXT NOT NULL DEFAULT ''`); status CHECK ditambah `'rejected'`

- [ ] **Step 1: Tulis tes yang gagal** di `migrate.rs`. Fixture `legacy_db(path)` membuat berkas dengan skema sebelum tahap ini (salin `CREATE TABLE` lama untuk `explorations`, `task_scope`, `findings`, `finding_patches`, `task_credentials`, `task_ssh_targets`, `local_code_target`) dan mengisi: scan 1 → `http://127.0.0.1:4350/`; scan 2 dan 3 → `http://127.0.0.1:3000`; scan 4 tanpa lingkup; folder `D:/lama` pada scan 2 dan `D:/baru` pada scan 3; akun `Admin/a` pada scan 2 dan 3, `Warga/w` pada scan 2; satu temuan dengan patch berstatus `applied` pada scan 3.

```rust
#[test]
fn groups_legacy_scans_and_keeps_newest_config() {
    // buka lewat Database::open(path, …)
    assert_eq!(website_of(1), key("http://127.0.0.1:4350"));
    assert_eq!(website_of(2), website_of(3));
    assert_eq!(website_of(4), "legacy:4");              // url kosong
    assert_eq!(count("websites"), 3);
    assert_eq!(local_root(website_of(3)), "D:/baru");
    assert_eq!(roles(website_of(3)), vec!["Admin", "Warga"]);
    assert!(!table_exists("task_credentials") && !table_exists("task_ssh_targets")
        && !table_exists("local_code_target"));
    // patch lama tetap ada dan bisa dibatalkan: potongannya adalah seluruh file
    assert_eq!(patch.search_block, patch.original_code);
    assert_eq!(patch.replace_block, patch.patched_code);
}

#[test]
fn migrates_once_and_backs_up_once() {
    // open dua kali: jumlah website tetap, user_version == 1,
    // berkas .sebelum-v1.bak ada dan masih berisi task_credentials
}

#[test]
fn failed_migration_leaves_legacy_data_intact() {
    // sisipkan baris task_scope kind='url' value='http://127.0.0.1:3000',
    // lalu trigger BEFORE INSERT ON website_local_code yang RAISE(ABORT)
    // open → Err; user_version == 0; task_credentials masih berisi 3 baris
}

#[test]
fn fresh_database_opens_at_current_version() { /* user_version == 1, tanpa .bak */ }
```

Pada tes ketiga, buat `website_local_code` lebih dulu di fixture supaya trigger bisa dipasang.

- [ ] **Step 2: Pastikan gagal** — `cargo test db::migrate` → gagal kompilasi.
- [ ] **Step 3: Implementasikan.** Urutan `open`: salinan (`VACUUM INTO`, dilewati bila berkas baru, versi sudah 1, atau salinan sudah ada) → `SCHEMA_SQL` → `run_migrations` lama → `migrate`. `migrate` menjalankan seluruh langkah dan `PRAGMA user_version = 1` dalam satu transaksi, dan setiap error diteruskan. Tabel konfigurasi lama dihapus dari `SCHEMA_SQL` dan hanya dibaca bila ada. `finding_patches` dibangun ulang bila kolom `search_block` belum ada. Indeks `explorations(website_id)` dibuat di `migrate`, bukan di `SCHEMA_SQL`. Akun kembar ditentukan dari peran dan username tanpa beda huruf besar/kecil; `id` terbesar menang dan `id` asli dipertahankan.
- [ ] **Step 4: Pastikan lulus** — `cargo test db::migrate` → 4 lulus. Tes konfigurasi lama di modul lain boleh gagal sampai Task 4; jangan commit sebelum Task 4 selesai.

---

### Task 4: Website di database, konfigurasi per website

**Files:**
- Create: `src/db/websites.rs`
- Modify: `src/db/mod.rs`, `src/agent/{engine,tools,remediation}.rs`, `src/server/mod.rs`, `web/src/app/api/huntr-api.ts`

**Interfaces:**
- Consumes: tabel Task 3, `website::{parse_site_url, address_from_scope}`.
- Produces (metode `Database`; nama baru sengaja berbeda agar kompilator menemukan semua pemanggil lama):
  - `create_website(&self, name: &str, url: &str, extra_scope: &[String]) -> Result<WebsiteRecord>`
  - `get_website(id)`, `find_website_by_url(url: &str)` → `Result<Option<WebsiteRecord>>`; `list_websites() -> Result<Vec<WebsiteRecord>>`
  - `update_website(id, name, url, extra_scope) -> Result<WebsiteRecord>`; `delete_website(id) -> Result<bool>`
  - `website_id_of_task(task_id: i64) -> Result<i64>`; `list_website_scans(website_id: i64) -> Result<Vec<TaskRecord>>` (terbaru dulu)
  - `create_website_scan(website_id, title, description, goal, scan_type, target_gate, turbo_mode, llm_rotate) -> Result<TaskRecord>`
  - `add_website_credential(website_id, role_label, username, password, login_url, auth_header, cookies, notes)`, `list_website_credentials(website_id)`
  - `upsert_website_ssh(website_id, …)`, `get_website_ssh`, `delete_website_ssh`; `upsert_website_local_code`, `get_website_local_code`, `delete_website_local_code`
  - `WebsiteRecord { id, name, url, extra_scope: Vec<String>, has_screenshot: bool, screenshot_error, created_at, updated_at }`
  - `TaskRecord` + `website_id: i64`, `scan_type: String`; ketiga record konfigurasi memakai `website_id` sebagai pengganti `exploration_id`
- Menghapus: `upsert_/get_/delete_ssh_target`, `…_local_code_target`, `upsert_task_credential`, `list_task_credentials` pada `Database`.

- [ ] **Step 1: Tulis tes yang gagal** di `websites.rs`

```rust
#[test]
fn rescans_share_website_config_and_survive_scan_deletion() {
    let site = db.create_website("SP-Lapor", "http://127.0.0.1:3000", &[]).unwrap();
    db.upsert_website_local_code(site.id, "D:/app", false).unwrap();
    let a = scan(&db, site.id);
    let b = scan(&db, site.id);
    assert_eq!(db.list_website_scans(site.id).unwrap().iter().map(|t| t.id).collect::<Vec<_>>(), vec![b.id, a.id]);
    db.delete_task(a.id).unwrap();
    assert_eq!(resolve_code_source(&db, b.id).unwrap().root_label(), "D:/app");
}

#[test]
fn findings_never_cross_websites() {
    // satu temuan pada scan milik website A dan B; list_findings(Some(scan_a)) hanya berisi temuan A
}

#[test]
fn duplicate_address_is_refused() {
    db.create_website("A", "http://a.id", &[]).unwrap();
    let e = db.create_website("B", "HTTP://A.id:80/", &[]).unwrap_err();
    assert!(e.to_string().contains("sudah terdaftar"));
}

#[test]
fn task_created_from_scope_reuses_the_website() {
    // dua create_task dengan url yang sama → website_id sama, website bernama sesuai label alamat
    // create_task dengan lingkup kosong → Err memuat "alamat"
}

#[test]
fn website_scan_scope_is_url_plus_extra() {
    // extra_scope ["https://api.a.id"] → list_task_scope berisi kedua URL
    // website tanpa alamat → create_website_scan Err memuat "alamat"
}

#[test]
fn deleting_website_removes_its_scans_and_config() { /* count == 0 untuk ketiganya */ }
```

- [ ] **Step 2: Pastikan gagal** — `cargo test db::websites` → gagal kompilasi.
- [ ] **Step 3: Implementasikan metode di atas.** `create_task` dan `create_website_scan` berbagi satu fungsi privat untuk menyisipkan scan, simpul `begin`, dan lingkup. Pindahkan `test_local_code_target_crud` ke API baru.
- [ ] **Step 4: Alihkan pemanggil.** Engine, tools, dan remediation memakai `website_id_of_task`. Handler `/tasks/{id}/{ssh,local-code,credentials,code-source}` meneruskan ke website milik scan; bentuk JSON tetap, kecuali `exploration_id` menjadi `website_id`. Sesuaikan interface TypeScript.
- [ ] **Step 5: Pastikan lulus** — `cargo test` → semua lulus. `cd web; npx ng test --watch=false; npm run build` → 7 lulus, build berhasil.
- [ ] **Step 6: Commit** (bersama Task 3) — `feat(website): websites own scans, code source and test accounts`

---

### Task 5: Menulis potongan ke folder lokal dan SSH

**Files:**
- Modify: `src/localfs/mod.rs`, `src/ssh/mod.rs`, `src/agent/remediation.rs`

**Interfaces:**
- Consumes: `patching::{apply_block, revert_block, BlockError}`.
- Produces:
  - `pub enum WriteOutcome { Written { backup_rel: String }, Conflict(String) }` di `patching.rs`
  - `localfs::write_block(root: &Path, rel: &str, from: &str, to: &str, branch: Option<&str>) -> Result<WriteOutcome>`
  - `ssh::write_block(cfg: &SshTargetRecord, rel: &str, from: &str, to: &str, branch: Option<&str>) -> Result<WriteOutcome>`
  - `CodeSource::apply_block(&self, rel, search, replace, scan_id: i64) -> Result<WriteOutcome>` dan `CodeSource::revert_block(&self, rel, search, replace) -> Result<WriteOutcome>`
- Menghapus: `apply_patch_with_backup` dan `rollback_patch` di kedua backend, `CodeSource::{apply, rollback}`.

- [ ] **Step 1: Tulis tes yang gagal** di `localfs`; tiga tes lama yang memakai fungsi terhapus digantikan oleh ini

```rust
#[test]
fn two_fixes_in_one_file_both_survive_and_undo_separately() {
    // "a\nb\nc\n": terapkan a→A lalu c→C → "A\nb\nC\n"; balikkan a → "a\nb\nC\n"
    // f.js.huntr.bak tetap "a\nb\nc\n" sepanjang tes
}

#[test]
fn edited_file_is_left_untouched_on_conflict() {
    // isi diubah sehingga potongan hilang → Conflict; byte file sama; .huntr.bak tidak dibuat
}

#[test]
fn non_utf8_file_is_refused_not_corrupted() {
    // byte [0x61, 0xE9, 0x0A] → Err memuat "UTF-8"; byte file sama
}

#[test]
fn one_branch_per_scan() {
    // repo git: dua write_block dengan Some("huntr-fix/scan-9") → HEAD di cabang itu
    // operator pindah ke cabang lain, tulis lagi → HEAD tetap di cabang pilihan operator
}

#[test]
fn search_skips_haven_backups() { /* app.js.huntr.bak tidak muncul di search_code */ }
```

- [ ] **Step 2: Pastikan gagal** — `cargo test localfs::` → gagal kompilasi.
- [ ] **Step 3: Implementasikan.** Urutan: baca byte → `String::from_utf8` ketat → hitung isi baru → `Conflict` bila `BlockError` → cabang git (hanya dibuat bila belum ada; tidak pernah berpindah ke cabang yang sudah ada) → buat `.huntr.bak` bila belum ada → tulis. Sisi SSH mengikuti urutan yang sama lewat SFTP dan menambah `--exclude='*.huntr.bak'` pada `grep`.
- [ ] **Step 4: Pastikan lulus** — `cargo test localfs::` lulus. Sisi SSH tidak punya server uji; logikanya sama-sama memakai `patching`, dan bagian yang belum teruji dicatat di laporan akhir.
- [ ] **Step 5: Commit** bersama Task 6 (pemanggil berada di sana).

---

### Task 6: Terapkan, tolak, batalkan, uji ulang

**Files:**
- Modify: `src/server/mod.rs`, `src/db/mod.rs`, `web/src/app/api/huntr-api.ts`, `web/src/app/pages/findings/findings.{ts,html,spec.ts}`

**Interfaces:**
- Consumes: `CodeSource::{apply_block, revert_block}`, `WriteOutcome`.
- Produces:
  - `create_finding_patch(finding_id, exploration_id, file_path, root_cause, original_code, patched_code, unified_diff, search_block, replace_block)`; `FindingPatchRecord` + `search_block`, `replace_block`
  - `AppState.patch_lock: Arc<tokio::sync::Mutex<()>>`
  - `ApiError::conflict(msg: String)` (409)
  - `POST /api/patches/{id}/reject`
  - `async fn apply_patch(db: &Database, lock: &Mutex<()>, id: i64) -> Result<FindingPatchRecord, PatchActionError>`; `undo_patch` dengan bentuk sama; `reject_patch(db, id)`; `enum PatchActionError { NotFound, Conflict(String), Other(anyhow::Error) }`. Ketiganya di `src/agent/remediation.rs`, handler hanya membungkus.
  - `fn describe_replay(before: u16, after: u16) -> String`

- [ ] **Step 1: Tulis tes yang gagal** di `remediation.rs`

```rust
#[tokio::test]
async fn confirming_two_patches_in_one_file_keeps_both() {
    // dua patch diusulkan terhadap isi awal yang sama → apply_patch keduanya → kedua perbaikan ada
}

#[tokio::test]
async fn hand_edited_file_yields_conflict_and_stays_proposed() {
    // Conflict memuat "buat ulang"; status tetap "proposed"; file tidak berubah
}

#[tokio::test]
async fn status_rules_are_enforced() {
    // reject → "rejected", lalu apply → Conflict; undo pada "proposed" → Conflict
    // reject tidak mengubah status temuan
}

#[test]
fn replay_never_claims_a_fix() {
    for after in [200, 403, 500] {
        assert!(!describe_replay(200, after).to_uppercase().contains("FIXED"));
    }
    assert!(describe_replay(200, 500).contains("error"));
}
```

- [ ] **Step 2: Pastikan gagal** — `cargo test remediation::` → gagal kompilasi.
- [ ] **Step 3: Implementasikan.** `build_and_store_patch` memvalidasi dengan `validate_proposal` dan menyimpan kedua potongan. Terapkan diizinkan dari `proposed` dan `rolled_back`; batalkan dari `applied` dan `verified_fixed`; tolak dari `proposed`. `retest_finding_patch` hanya menyimpan teks `describe_replay` dan tidak mengubah status patch maupun temuan.
- [ ] **Step 4: Tampilan lama.** Tambah `rejectPatch(id)` dan tombol **Tolak** di samping tombol terapkan untuk patch `proposed`. Tulis dulu tes `findings.spec.ts`: "menolak patch memanggil API reject"; pastikan gagal, lalu implementasikan.
- [ ] **Step 5: Pastikan lulus** — `cargo test` dan `npx ng test --watch=false` → semua lulus.
- [ ] **Step 6: Commit** (bersama Task 5) — `fix(patch): confirmed fixes no longer overwrite each other or claim false success`

---

### Task 7: Loop AI membaca seluruh file

**Files:**
- Modify: `src/agent/remediation.rs`

**Interfaces:**
- Consumes: `patching::{page_text, validate_proposal}`, `create_finding_patch` baru.
- Produces:
  - `trait PatchLlm { async fn next(&self, messages: &[ChatMessage], tools: &[ToolDefinition]) -> Result<LlmResponse>; }` (`async_trait`), diimplementasikan pembungkus `LlmPool`, supaya loop bisa diuji tanpa LLM
  - `async fn run_patch_loop(db: &Database, llm: &dyn PatchLlm, source: &CodeSource, finding: &FindingRecord) -> Result<FindingPatchRecord>`
  - `generate_patch_for_finding(db, llm, finding_id)` tetap

- [ ] **Step 1: Tulis tes yang gagal** dengan `ScriptedLlm` (daftar jawaban berurutan yang juga merekam pesan masuk)

```rust
#[tokio::test]
async fn finds_code_past_ten_thousand_chars() {
    // file 25.000 karakter, baris rentan di sekitar karakter 13.500
    // skrip: search → read(start_line dari hasil pencarian) → propose
    // patch tersimpan; pesan tool kedua memuat baris rentan
}

#[tokio::test]
async fn bad_proposal_gets_reason_and_retry() {
    // propose dengan potongan ganda → pesan tool memuat "2" → propose diperbaiki → Ok
}

#[tokio::test]
async fn failure_names_the_real_cause() {
    // berhenti dengan teks dua kali → pesan error memuat teks AI
    // LLM Err("HTTP 429") → pesan error memuat "429"
    // semua langkah habis untuk membaca → memuat "batas langkah"
    // tidak satu pun memuat "AI Engine"
}
```

- [ ] **Step 2: Pastikan gagal** — `cargo test remediation::` → tes baru gagal.
- [ ] **Step 3: Implementasikan.** `remote_read_file` mendapat `start_line` opsional (bawaan 1). Batas 12 langkah. Bila AI menjawab tanpa memanggil tool, ia diingatkan sekali untuk memanggil `propose_code_patch`; jawaban teks kedua menghentikan loop. `REMEDIATION_PROMPT` dibuat netral terhadap folder/SSH dan menjelaskan halaman, `start_line`, serta kewajiban potongan unik.
- [ ] **Step 4: Pastikan lulus** — `cargo test` → semua lulus.
- [ ] **Step 5: Commit** — `fix(remediation): AI can read whole files and failures report their real cause`

---

### Task 8: API website dan verifikasi nyata

**Files:**
- Modify: `src/server/mod.rs`, `src/main.rs` (CLI `new-task`), `web/src/app/api/huntr-api.ts`, `Cargo.toml` (dev-dependency `tower` dengan fitur `util` untuk tes)

**Interfaces:**
- Consumes: metode Task 4.
- Produces:
  - `GET /api/websites` → `{ websites: [WebsiteRecord + { scan_count, last_scan, open_findings: {Critical,High,Medium,Low,Info}, code_source: {configured,kind,root} }] }`
  - `POST /api/websites` `{ name, url, extra_scope?, local_code?, ssh?, credentials? }` → 201 `{ website }`; alamat kembar → 409 `{ error, website_id }`; folder tidak valid → 400 tanpa menyimpan apa pun
  - `GET|PUT|DELETE /api/websites/{id}`; `GET` juga berisi `scans` beserta progres
  - `POST /api/websites/{id}/scans` `{ title, goal, description?, scan_type, target_gate?, turbo_mode?, llm_rotate?, auto_start? }`
  - `GET|PUT|DELETE /api/websites/{id}/{ssh|local-code}`, `GET|POST /api/websites/{id}/credentials`
  - `POST /api/code-source/check` `{ local_code } | { ssh }` → `{ ok, message, entries }`, tanpa menyimpan
  - Metode `HuntrApi` padanannya untuk tahap 2

`open_findings` menghitung temuan `open` dan `confirmed` pada scan selesai terakhir, atau scan terbaru bila belum ada yang selesai.

- [ ] **Step 1: Tulis tes yang gagal** di `server` dengan router dan database sementara, memakai `tower::ServiceExt::oneshot`

```rust
// website_crud_and_conflict: POST 201; POST alamat sama 409 dengan website_id; GET daftar berisi 1
// invalid_folder_saves_nothing: POST dengan folder tidak ada → 400; daftar tetap kosong
// secrets_never_leave_the_api: POST dengan sandi SSH dan akun → GET tidak memuat nilainya
// summary_uses_last_finished_scan: scan selesai 2 temuan, scan baru berjalan 0 → hitungan 2
// legacy_task_routes_still_work: PUT /tasks/{id}/local-code lalu GET /websites/{wid}/local-code → sama
```

- [ ] **Step 2: Pastikan gagal** — `cargo test server::` → 404 atau gagal kompilasi.
- [ ] **Step 3: Implementasikan.** `DELETE` website menghentikan semua scannya lebih dulu lewat `stop_task_for_delete`. CLI `new-task` mengirim nilai ber-`http(s)://` sebagai `url`.
- [ ] **Step 4: Pastikan lulus** — `cargo test`, `npx ng test --watch=false`, `npm run build` → semua lulus.
- [ ] **Step 5: Commit** — `feat(api): website endpoints`
- [ ] **Step 6: Coba pada salinan.** Salin database dengan `VACUUM INTO` (bukan salin berkas, karena ada WAL) beserta `secret.key` ke direktori scratchpad, dan `sample/` tanpa `node_modules` ke direktori lain di sana. Jalankan build debug dengan `HUNTR_DATA_DIR`, `HUNTR_KEY_DIR`, `HUNTR_ADDR=127.0.0.1:8797`, `HUNTR_PROXY_ADDR=127.0.0.1:8798`. Harapan:
  - `GET /api/websites` → 2 website; milik `:3000` punya 2 scan dan folder tersimpan.
  - Arahkan folder ke salinan `sample`, lalu buat patch untuk temuan SQLi `/search` dan `/api/admin/users`: keduanya menghasilkan usulan pada `server.js`.
  - Terapkan keduanya: kedua perbaikan ada di berkas salinan. Batalkan yang pertama: yang kedua tetap ada.
  - Hapus salinan database dan kunci setelah selesai.
- [ ] **Step 7: Migrasikan yang asli.** Hentikan daemon, `cargo build --release`, jalankan lagi. Harapan: `data/huntr.db.sebelum-v1.bak` ada, 2 website, 5 temuan, 3 scan. Buka halaman Pindai dan Hasil di browser: keduanya tetap bekerja tanpa error konsol.

---

## Setelah semua task

Review seluruh branch oleh pembaca segar memakai dokumen desain dan bagian Review Focus, perbaiki temuan penting dengan TDD, push, lalu tulis rencana tahap 2 (tampilan).
