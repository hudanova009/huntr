# Fase 2 — Remediasi Folder Lokal (Standalone) (Implementation Plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** HUNTR dapat menambal kode di folder proyek lokal (standalone, tanpa dev server), berdampingan dengan jalur SSH yang sudah ada, memakai diff red/green dan alur approve-gated yang sama.

**Architecture:** Tambah sumber-kode "filesystem lokal" paralel dengan SSH. (1) Modul `localfs` meniru operasi `ssh` di disk lokal (jail path, search, read, apply+backup, rollback) — murni & dapat diuji dengan `tempfile`. (2) Tabel DB `local_code_target` + CRUD. (3) Abstraksi `CodeSource` (Ssh|Local) yang dipakai remediasi & handler apply/rollback; endpoint konfigurasi `/tasks/{id}/local-code`. (4) UI panel "Kode Lokal" di halaman Scans + generalisasi label tombol patch.

**Tech Stack:** Rust (std::fs, anyhow, rusqlite, tempfile untuk tes), Axum, Angular 22 + vitest.

**Spec:** `docs/superpowers/specs/2026-12-25-huntr-autotest-remediation-design.md` (Fase 2)

## Global Constraints

- Patch TIDAK PERNAH diterapkan tanpa klik approve programmer (apply tetap aksi eksplisit).
- Semua operasi file lokal dikurung ke root folder terpilih (tolak `..`, path absolut, null byte, keluar root).
- Cap baca file 256KB (sama dengan SSH).
- `localfs` mengembalikan `backup_rel` dan memulihkan dari `<rel>.huntr.bak`, konsisten dengan SSH.
- Reuse `ssh::build_diff` (sudah generik); jangan duplikasi diff builder.
- Branch kerja `aptiscan`. Commit diakhiri `Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>`.

## Review Focus

- Path jail lokal: `..`, path absolut (`C:\`, `/etc`), symlink keluar root, null byte — harus ditolak. → diuji Task 1.
- Apply pada file yang belum punya backup vs sudah ada `.huntr.bak` (idempotensi backup) — jangan menimpa backup asli dengan versi ter-patch. → diuji Task 1.
- Pemilihan sumber saat KEDUA target (ssh + local) ada: local didahulukan; saat tak ada satu pun: error jelas. → diuji Task 3.
- Root lokal yang tidak ada / bukan direktori saat konfigurasi → validasi menolak dengan pesan jelas. → diuji Task 3 (validate).
- File non-UTF8 / biner saat read/search → tidak panik, dilewati/ditandai. → ditinjau reviewer (Task 1 best-effort lossy).

---

### Task 1: Modul `localfs` (sumber kode filesystem lokal)

**Files:**
- Create: `src/localfs/mod.rs`
- Modify: `src/main.rs` (daftarkan `mod localfs;`)
- Test: `src/localfs/mod.rs` (modul `#[cfg(test)]`, pakai `tempfile`)

**Interfaces:**
- Produces:
  - `pub fn sanitize_local_path(app_root: &std::path::Path, rel_path: &str) -> anyhow::Result<std::path::PathBuf>`
  - `pub fn search_code(root: &std::path::Path, query: &str) -> anyhow::Result<String>`
  - `pub fn read_file(root: &std::path::Path, rel_path: &str) -> anyhow::Result<String>`
  - `pub fn apply_patch_with_backup(root: &std::path::Path, rel_path: &str, patched: &str, finding_id: i64) -> anyhow::Result<String>` (mengembalikan `backup_rel`)
  - `pub fn rollback_patch(root: &std::path::Path, rel_path: &str, backup_rel: &str) -> anyhow::Result<()>`
  - `pub fn validate_root(app_root: &str) -> anyhow::Result<std::path::PathBuf>` (ada & direktori)

- [ ] **Step 1: Tulis tes yang gagal** (`#[cfg(test)] mod tests`), pakai `tempfile::tempdir()`:

```rust
#[test]
fn jail_blocks_traversal_and_absolute() {
    let d = tempfile::tempdir().unwrap();
    assert!(sanitize_local_path(d.path(), "src/app.rs").is_ok());
    assert!(sanitize_local_path(d.path(), "../secret").is_err());
    assert!(sanitize_local_path(d.path(), "/etc/passwd").is_err());
    assert!(sanitize_local_path(d.path(), "a\0b").is_err());
}

#[test]
fn apply_creates_backup_then_rollback_restores() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("f.js"), "ORIG\n").unwrap();
    let bak = apply_patch_with_backup(d.path(), "f.js", "FIXED\n", 7).unwrap();
    assert_eq!(std::fs::read_to_string(d.path().join("f.js")).unwrap(), "FIXED\n");
    assert!(d.path().join(&bak).exists());
    rollback_patch(d.path(), "f.js", &bak).unwrap();
    assert_eq!(std::fs::read_to_string(d.path().join("f.js")).unwrap(), "ORIG\n");
}

#[test]
fn search_finds_seeded_text_and_skips_node_modules() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("app.js"), "let x = sqlQuery(input);\n").unwrap();
    std::fs::create_dir_all(d.path().join("node_modules")).unwrap();
    std::fs::write(d.path().join("node_modules/lib.js"), "sqlQuery noise\n").unwrap();
    let out = search_code(d.path(), "sqlQuery").unwrap();
    assert!(out.contains("app.js"));
    assert!(!out.contains("node_modules"));
}
```

- [ ] **Step 2: Jalankan tes, pastikan GAGAL** — Run: `cargo test localfs::` — Expected: gagal kompilasi (modul/ fungsi belum ada).

- [ ] **Step 3: Implementasi `src/localfs/mod.rs`** dan `mod localfs;` di `src/main.rs`.
  - `sanitize_local_path`: tolak null byte; pecah `rel` per `/` dan `\\`, tolak segmen `..`/`.`/kosong; gabung ke `root`; hasil akhir harus tetap diawali `root` (bandingkan setelah normalisasi komponen, tanpa mewajibkan file sudah ada).
  - `read_file`: baca, cap 256KB, `String::from_utf8_lossy`.
  - `search_code`: rekursi std manual dari `root`, lewati dir `node_modules/.git/vendor/dist/storage`, cocokkan substring (case-sensitive) per baris, kumpulkan `relpath:lineno:teks`, cap ~35 baris / 6000 char.
  - `apply_patch_with_backup`: baca asli; tulis `<rel>.huntr.bak` HANYA jika belum ada (jaga backup asli); tulis `patched`; kembalikan `backup_rel`.
  - `rollback_patch`: salin isi backup kembali ke `rel`.
  - `validate_root`: `Path::new(app_root)` harus ada & `is_dir()`.

- [ ] **Step 4: Jalankan tes, pastikan LULUS** — Run: `cargo test localfs::` — Expected: 3 tes PASS.

- [ ] **Step 5: Commit**

```bash
git add src/localfs/mod.rs src/main.rs
git commit -m "feat(localfs): local-filesystem code source (jail, search, read, apply/rollback)

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 2: Tabel `local_code_target` + CRUD DB

**Files:**
- Modify: `src/db/mod.rs` (skema migrasi + record + CRUD)
- Test: `src/db/mod.rs` (modul tes DB yang ada)

**Interfaces:**
- Produces:
  - `pub struct LocalCodeTarget { exploration_id: i64, app_root_path: String, auto_git_branch: bool, created_at: String }`
  - `pub fn get_local_code_target(&self, exploration_id: i64) -> Result<Option<LocalCodeTarget>>`
  - `pub fn upsert_local_code_target(&self, exploration_id: i64, app_root_path: &str, auto_git_branch: bool) -> Result<LocalCodeTarget>`
  - `pub fn delete_local_code_target(&self, exploration_id: i64) -> Result<()>`
- Consumes: pola koneksi/migrasi dan gaya `SshTargetRecord`/`get_ssh_target` yang sudah ada di `src/db/mod.rs`.

- [ ] **Step 1: Tulis tes yang gagal** di modul tes `src/db/mod.rs` (ikuti pola `test_verification_persist_and_finding_status`):

```rust
#[test]
fn test_local_code_target_crud() {
    let db = Database::open_in_memory().unwrap(); // pakai helper pembuka DB tes yang sudah ada
    let exp = /* buat exploration/task sesuai helper tes yang ada */;
    assert!(db.get_local_code_target(exp).unwrap().is_none());
    let rec = db.upsert_local_code_target(exp, "D:/PROJECT/app", true).unwrap();
    assert_eq!(rec.app_root_path, "D:/PROJECT/app");
    assert!(db.get_local_code_target(exp).unwrap().is_some());
    db.delete_local_code_target(exp).unwrap();
    assert!(db.get_local_code_target(exp).unwrap().is_none());
}
```
(Sesuaikan pembuatan `exp` dengan helper DB tes yang ada; baca satu tes DB lain lebih dulu untuk nama persisnya.)

- [ ] **Step 2: Jalankan tes, pastikan GAGAL** — Run: `cargo test test_local_code_target_crud` — Expected: gagal kompilasi (fungsi belum ada).

- [ ] **Step 3: Implementasi** — tambah `CREATE TABLE IF NOT EXISTS local_code_target(exploration_id INTEGER PRIMARY KEY, app_root_path TEXT NOT NULL, auto_git_branch INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT (datetime('now')))` ke blok migrasi skema; `LocalCodeTarget` + tiga fungsi CRUD meniru `*_ssh_target`.

- [ ] **Step 4: Jalankan tes, pastikan LULUS** — Run: `cargo test test_local_code_target_crud` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/db/mod.rs
git commit -m "feat(db): local_code_target table + CRUD

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 3: Abstraksi `CodeSource` + dispatch remediasi/server + endpoint konfigurasi

**Files:**
- Modify: `src/agent/remediation.rs` (resolusi sumber + tool handler lewat `CodeSource`)
- Modify: `src/server/mod.rs` (branch apply/rollback; route & handler `/tasks/{id}/local-code`)
- Test: `src/agent/remediation.rs` (modul tes untuk resolusi sumber)

**Interfaces:**
- Consumes: Task 1 (`localfs::*`), Task 2 (`get/upsert/delete_local_code_target`), `ssh::*`, `db.get_ssh_target`.
- Produces (di `remediation.rs`):
  - `pub enum CodeSource { Ssh(SshTargetRecord), Local(LocalCodeTarget) }`
  - `pub fn resolve_code_source(db: &Database, exploration_id: i64) -> Result<CodeSource>` (Local diutamakan; Ssh bila hanya itu; `Err` bila tak ada)
  - `impl CodeSource { pub fn root_label(&self)->String; pub async fn search(&self,q:&str)->Result<String>; pub async fn read(&self,rel:&str)->Result<String>; pub async fn apply(&self,rel:&str,patched:&str,finding_id:i64)->Result<String>; pub async fn rollback(&self,rel:&str,backup_rel:&str)->Result<()> }`

- [ ] **Step 1: Tulis tes yang gagal** di `src/agent/remediation.rs` `#[cfg(test)]`:

```rust
#[test]
fn resolve_prefers_local_then_ssh_then_errors() {
    let db = Database::open_in_memory().unwrap();
    let exp = /* helper buat exploration */;
    assert!(resolve_code_source(&db, exp).is_err());               // tak ada target
    db.upsert_ssh_target(exp, /* host/port/user/secret/auth/root/git sesuai signature */).unwrap();
    assert!(matches!(resolve_code_source(&db, exp).unwrap(), CodeSource::Ssh(_)));
    db.upsert_local_code_target(exp, "D:/x", false).unwrap();
    assert!(matches!(resolve_code_source(&db, exp).unwrap(), CodeSource::Local(_))); // local diutamakan
}
```
(Baca signature `upsert_ssh_target` lebih dulu untuk argumen persisnya.)

- [ ] **Step 2: Jalankan tes, pastikan GAGAL** — Run: `cargo test resolve_prefers_local` — Expected: gagal kompilasi.

- [ ] **Step 3: Implementasi**
  - `CodeSource` + `resolve_code_source` + method yang mendelegasikan ke `ssh::*` atau `localfs::*` (konversi `app_root_path` String → `Path` untuk Local).
  - `generate_patch_for_finding`: ganti pemakaian langsung `ssh_cfg` menjadi `resolve_code_source(...)`; tool handler `remote_search_code`/`remote_read_file` memanggil `source.search/read`; `build_and_store_patch` membaca via `source.read`. Prompt pakai `source.root_label()`. Pertahankan pesan Bahasa Indonesia `root_cause`.
  - `server::apply_finding_patch` & `rollback_finding_patch`: ganti `get_ssh_target(...)` + `ssh::apply/rollback` menjadi `resolve_code_source(...)` + `source.apply/rollback`.
  - Tambah route `/tasks/{id}/local-code` (get/put/delete) dan `/tasks/{id}/local-code/validate` (post): handler meniru pola `get/upsert/delete_task_ssh`; `validate` memanggil `localfs::validate_root` dan mengembalikan daftar entri teratas atau error.

- [ ] **Step 4: Jalankan tes + build** — Run: `cargo test` lalu `cargo build --release` — Expected: seluruh suite PASS; build sukses.

- [ ] **Step 5: Commit**

```bash
git add src/agent/remediation.rs src/server/mod.rs
git commit -m "feat(remediation): CodeSource abstraction routes patching to local folder or SSH

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 4: UI — panel konfigurasi "Kode Lokal" + generalisasi label patch

**Files:**
- Modify: `web/src/app/api/huntr-api.ts` (metode local-code meniru metode ssh)
- Modify: `web/src/app/pages/tasks/tasks.html` + `tasks.ts` (panel konfigurasi Kode Lokal)
- Modify: `web/src/app/pages/findings/findings.html` (label tombol "(SSH)" → netral)
- Test: `web/src/app/pages/findings/findings.spec.ts` (tegaskan label netral)

**Interfaces:**
- Consumes: endpoint Task 3 (`/tasks/{id}/local-code` get/put/delete/validate).
- Produces: `HuntrApi.getLocalCode/upsertLocalCode/deleteLocalCode/validateLocalCode` (meniru metode ssh yang ada).

- [ ] **Step 1: Tulis tes yang gagal** — tambah ke `findings.spec.ts`:

```ts
it('label tombol patch bersifat netral (bukan khusus SSH)', async () => {
  const el = await render();
  const btn = el.querySelector('.finding-actions-primary button');
  expect(btn?.textContent).toContain('Buat Patch');
  expect(btn?.textContent).not.toContain('SSH');
});
```

- [ ] **Step 2: Jalankan tes, pastikan GAGAL** — Run: `cd web && npx ng test --watch=false` — Expected: gagal (label kini "…Buat Patch (SSH)").

- [ ] **Step 3: Implementasi**
  - Ubah label tombol di `findings.html` dari `🔧 Analisis Kode & Buat Patch (SSH)` → `🔧 Analisis Kode & Buat Patch` (dan teks busy tetap).
  - Tambah metode `HuntrApi` local-code (baca metode ssh dulu untuk pola & tipe).
  - Di `tasks` (tempat SSH dikonfigurasi): tambah panel "Kode Lokal (Standalone)" — input path + tombol "Validasi folder" (panggil validate, tampilkan hasil/err) + Simpan/Hapus; beri catatan singkat bahwa Local diutamakan atas SSH bila keduanya diisi.

- [ ] **Step 4: Jalankan tes + build** — Run: `cd web && npx ng test --watch=false` lalu `npm run build` — Expected: semua tes PASS; build sukses.

- [ ] **Step 5: Verifikasi browser** — buka halaman Scans, isi path lokal (mis. `D:/PROJECT/aptiscan/sample`), klik Validasi → tampil daftar file; screenshot.

- [ ] **Step 6: Commit**

```bash
git add web/src/app/api/huntr-api.ts web/src/app/pages/tasks/tasks.html web/src/app/pages/tasks/tasks.ts web/src/app/pages/findings/findings.html web/src/app/pages/findings/findings.spec.ts
git commit -m "feat(ui): local code folder config panel + neutral patch button label

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

## Penutup
Jalankan `cargo test` dan `cd web && npx ng test --watch=false` (Expected: hijau). Review seluruh branch ditunda ke akhir semua fase (satu review subagent fresh).

## Yang diserahkan ke pembangun
- Bentuk pemilih folder: input path ketik + tombol Validasi (dipilih) vs pohon direktori (ditunda).
- Apakah `auto_git_branch` diekspos di UI lokal (default false; opsional).
- Teks bantu panel Kode Lokal.
