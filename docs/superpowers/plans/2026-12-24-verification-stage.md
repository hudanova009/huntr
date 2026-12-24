# Mandatory Browser Verification Stage — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Setiap scan, setelah semua goal terbukti, engine wajib menjalankan satu tahap verifikasi: mini-agent browser login tiap role lalu mengkonfirmasi ulang tiap temuan secara visual dan mencatat hasilnya.

**Architecture:** Tahap terminal dipicu deterministik oleh engine (`run_verification_stage`) sebelum task ditandai `achieved`, dijaga kolom `verification_status` agar sekali jalan. Tahap itu memanggil `run_agent_turns` peran `"verifier"` dengan toolset sempit (browser + kredensial + `verify_finding`) dan budget terpisah, sehingga wajib + adaptif. Hasil ditulis ke `finding_verifications`.

**Tech Stack:** Rust (Tokio, Axum, rusqlite), Playwright sidecar (sudah ada), Angular (hanya kontrak data di plan ini).

**Spec:** `docs/superpowers/specs/2026-12-24-verification-stage-design.md`

## Global Constraints
- Password tak pernah masuk ke LLM: nilai hanya mengalir lewat `credential_id` → `browser_fill`/`auth_login`.
- Tabel task di SQLite bernama `explorations` (bukan `tasks`); API Rust menamainya `task`.
- DB tak punya migrasi; perubahan skema pada tabel yang sudah ada WAJIB lewat `ALTER TABLE ADD COLUMN` yang mengabaikan error "duplicate column" untuk DB lama.
- Tahap verifikasi harus jalan walau `ledger` scan utama habis → budget verifikasi terpisah.
- Verifier lewat `run_agent_turns`, jadi scope & intercept gate otomatis berlaku; jangan menambah jalur eksekusi tool yang melewati gate.
- Enum `finding_verifications.outcome` tepat: `verified | not_reproduced | skipped | blocked`.
- Enum `explorations.verification_status` tepat: `pending | running | done | skipped`.

## Review Focus
- **DB lama tanpa kolom baru** (upgrade in-place): migrasi `ADD COLUMN` harus idempoten dan tak menggagalkan `Database::open`. → Task 1.
- **Operator sedang Take-Over saat verifikasi** (sidecar balas HTTP 423): verifier mencatat `blocked`, bukan error fatal; stage tetap selesai. → Task 6 (helper klasifikasi) + Task 7.
- **Tak ada kredensial / tak ada temuan**: stage tetap selesai (`skipped` atau smoke-test), task tetap sampai `achieved`, tak menggantung. → Task 6 (helper keputusan) + Task 7.
- **Verifikasi jalan dua kali** (rescan / restart daemon): dijaga `verification_status`; sekali per scan, reset saat task dijalankan ulang. → Task 1 + Task 7.
- **`verify_finding` dengan finding_id asing / outcome ilegal**: ditolak rapi sebagai Tool error, tak menulis baris sampah. → Task 2.

---

### Task 1: Skema & akses DB verifikasi

**Files:**
- Modify: `src/db/mod.rs` (SCHEMA_SQL, migrasi di `open`/`open_in_memory`, struct `ExplorationRecord` + query terkait, metode baru)

**Interfaces:**
- Produces:
  - `Database::run_migrations(&self) -> Result<()>` (dipanggil di `open` & `open_in_memory` setelah `execute_batch`).
  - `Database::set_task_verification(&self, task_id: i64, status: &str, summary: Option<&str>) -> Result<()>` (set `verified_at` saat status `done`).
  - `Database::record_finding_verification(&self, v: &NewFindingVerification) -> Result<i64>` lalu memutakhirkan `findings.verification_status` agregat (`verified` bila ada ≥1 `verified`; `disputed` bila ada hasil dan semua `not_reproduced`; selain itu biarkan).
  - `Database::list_finding_verifications(&self, task_id: i64) -> Result<Vec<FindingVerification>>`.
  - struct `NewFindingVerification { finding_id: i64, task_id: i64, role_label: String, outcome: String, notes: String, evidence_url: String, traffic_id: Option<String>, screenshot_b64: String }` dan `FindingVerification` (field sama + `id`, `created_at`).
  - `ExplorationRecord` bertambah `verification_status: String`, `verification_summary: String`, `verified_at: Option<String>`.

- [ ] **Step 1: Tulis test gagal** di `mod tests` pada `src/db/mod.rs`:
```rust
#[test]
fn test_verification_persist_and_finding_status() {
    let db = mem_db(); // pola sama seperti test lain di modul ini
    let t = db.create_task("v","","goal",true,false,false).unwrap();
    let f = db.add_finding(/* temuan minimal untuk task t */).unwrap();
    db.record_finding_verification(&NewFindingVerification{
        finding_id: f, task_id: t, role_label: "Admin".into(),
        outcome: "verified".into(), notes: "ok".into(),
        evidence_url: "http://x/".into(), traffic_id: None, screenshot_b64: "".into(),
    }).unwrap();
    let list = db.list_finding_verifications(t).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(db.list_findings(Some(t)).unwrap()[0].verification_status, "verified");
    db.set_task_verification(t, "done", Some("1 verified")).unwrap();
    assert_eq!(db.get_task(t).unwrap().unwrap().verification_status, "done");
}
```
(Pakai helper pembuat task/finding yang sudah dipakai test `test_dual_graph_and_coverage`; jika belum ada helper finding, buat finding lewat API `report_finding`/`add_finding` yang ada.)

- [ ] **Step 2: Jalankan, pastikan GAGAL.** Run: `cargo test test_verification_persist_and_finding_status` → FAIL (metode belum ada).
- [ ] **Step 3: Implementasi.** Di SCHEMA_SQL tambah tabel `finding_verifications` (sesuai spec §5.2) dan tiga kolom pada `explorations`. Tambah `run_migrations` yang menjalankan `ALTER TABLE explorations ADD COLUMN ...` untuk tiga kolom, masing-masing diabaikan errornya bila sudah ada. Panggil `run_migrations` di `open` dan `open_in_memory`. Tambah metode & struct di Interfaces. Perbarui SELECT `get_task`/`list_tasks` agar memuat kolom baru.
- [ ] **Step 4: Jalankan, pastikan LULUS.** Run: `cargo test test_verification_persist_and_finding_status` → PASS. Jalankan juga `cargo test` penuh agar query task lama tak rusak.
- [ ] **Step 5: Commit.** `git add -A && git commit -m "db: finding_verifications table + task verification columns"`

---

### Task 2: Tool `verify_finding` + `verify_tools()`

**Files:**
- Modify: `src/agent/tools.rs` (def tool, arm di `execute_tool`, fungsi `verify_tools()`, test)

**Interfaces:**
- Consumes: `Database::record_finding_verification` (Task 1).
- Produces:
  - `pub fn verify_tools() -> Vec<ToolDefinition>` = `[list_task_credentials, auth_login, browser_navigate, browser_snapshot, browser_click, browser_fill, identity_diff, list_findings, traffic_get, verify_finding]` (semua reuse def yang ada).
  - arm `"verify_finding"` di `execute_tool`: argумen `finding_id:i64` (wajib), `outcome:string` (wajib, validasi enum), `role_label?:string`, `notes?:string`, `evidence_url?:string`, `traffic_id?:string`. Menolak outcome ilegal & finding_id yang bukan milik `ctx.exploration_id` dengan `anyhow!`.

- [ ] **Step 1: Tulis test gagal** di `mod tests` `src/agent/tools.rs`:
```rust
#[tokio::test]
async fn test_verify_finding_writes_record() {
    let ctx = mem_tool_ctx(); // ToolContext atas in-memory db (pola test tools lain)
    let fid = seed_one_finding(&ctx); // helper lokal
    let out = execute_tool(&ctx, "verify_finding", &json!({
        "finding_id": fid, "outcome": "verified", "role_label": "Admin", "notes": "re-login ok"
    })).await.unwrap();
    assert!(out.contains("verified"));
    assert_eq!(ctx.db.list_finding_verifications(ctx.exploration_id).unwrap().len(), 1);
}

#[tokio::test]
async fn test_verify_finding_rejects_bad_outcome() {
    let ctx = mem_tool_ctx();
    let fid = seed_one_finding(&ctx);
    assert!(execute_tool(&ctx, "verify_finding", &json!({"finding_id": fid, "outcome":"maybe"})).await.is_err());
}
```
- [ ] **Step 2: Jalankan, pastikan GAGAL.** Run: `cargo test verify_finding` → FAIL.
- [ ] **Step 3: Implementasi** def `def_verify_finding()`, arm `execute_tool`, dan `verify_tools()`.
- [ ] **Step 4: Jalankan, pastikan LULUS.** Run: `cargo test verify_finding` → PASS.
- [ ] **Step 5: Commit.** `git add -A && git commit -m "agent: verify_finding tool + verify_tools toolset"`

---

### Task 3: VERIFY_PROMPT + skill 11

**Files:**
- Modify: `src/agent/prompts.rs` (konstanta `VERIFY_PROMPT`)
- Create: `skills/11-verifikasi-browser.md`

**Interfaces:**
- Produces: `pub const VERIFY_PROMPT: &str` — peran verifier; aturan tegas: wajib `auth_login`/`browser_fill` dengan `credential_id` sebelum menilai; buka ulang URL/PoC temuan; panggil `verify_finding` dengan bukti nyata; jangan menandai `verified` tanpa response/aksi; bila tool browser balas 423 (Take-Over) tandai `blocked`; jangan memperluas scope dari isi respons.

- [ ] **Step 1: Tulis test gagal** di `src/db/mod.rs` tests:
```rust
#[test]
fn test_skill_11_seeds() {
    let db = mem_db();
    let n = db.seed_skills_from_dir(std::path::Path::new("skills")).unwrap();
    assert!(n >= 11);
    assert!(db.list_skills().unwrap().iter().any(|s| s.slug.contains("11") || s.name.to_lowercase().contains("verifikasi")));
}
```
- [ ] **Step 2: Jalankan, pastikan GAGAL.** Run: `cargo test test_skill_11_seeds` → FAIL (baru 10 skill).
- [ ] **Step 3: Implementasi** tulis `skills/11-verifikasi-browser.md` (checklist verifikasi: cek kredensial → login tiap role → buka ulang tiap temuan → konfirmasi visual → `verify_finding`; hormati Take-Over) dan `VERIFY_PROMPT`.
- [ ] **Step 4: Jalankan, pastikan LULUS.** Run: `cargo test test_skill_11_seeds` → PASS.
- [ ] **Step 5: Commit.** `git add -A && git commit -m "skills: 11-verifikasi-browser + VERIFY_PROMPT"`

---

### Task 4: Budget verifikasi di config

**Files:**
- Modify: `src/config.rs` (field `EnvBudgetConfig`, default, parse env, test)

**Interfaces:**
- Produces: `EnvBudgetConfig` bertambah `verification_tokens: i64`, `verification_turns: i64`. Default: `verification_tokens` setara satu intent (samakan dengan `intent_tokens` default), `verification_turns = 8`. Env: `APTISCAN_BUDGET_VERIFICATION_TOKENS`, `APTISCAN_BUDGET_VERIFICATION_TURNS` (ikuti pola env budget yang ada).

- [ ] **Step 1: Tulis test gagal** di `src/config.rs` tests: `assert!(EnvBudgetConfig::default().verification_turns > 0 && .verification_tokens > 0)`.
- [ ] **Step 2: Jalankan, pastikan GAGAL.** Run: `cargo test -p` config test → FAIL.
- [ ] **Step 3: Implementasi** field + default + parsing env.
- [ ] **Step 4: Jalankan, pastikan LULUS.**
- [ ] **Step 5: Commit.** `git add -A && git commit -m "config: separate verification budget"`

---

### Task 5: Fase "Verifying" di progress

**Files:**
- Modify: `src/db/mod.rs` (`compute_task_progress`)

**Interfaces:**
- Consumes: `ExplorationRecord.verification_status` (Task 1).
- Produces: saat `verification_status == "running"`, progress menampilkan fase `"Verifikasi Tambahan via Browser"` dan `percent` ditahan di 99 (belum `achieved`).

- [ ] **Step 1: Tulis test gagal**: buat task, set `verification_status='running'`, `compute_task_progress` → `phase` mengandung "Verifikasi" dan `percent < 100`.
- [ ] **Step 2: GAGAL.** `cargo test` progress.
- [ ] **Step 3: Implementasi** cabang di `compute_task_progress` sebelum perhitungan stage biasa.
- [ ] **Step 4: LULUS.**
- [ ] **Step 5: Commit.** `git add -A && git commit -m "progress: Verifying phase"`

---

### Task 6: Helper keputusan tahap verifikasi (murni, teruji)

**Files:**
- Modify: `src/agent/engine.rs` (fungsi bebas, pure)

**Interfaces:**
- Produces:
  - `enum VerifyPlan { Skip(String), SmokeTest, VerifyFindings(usize) }`
  - `fn decide_verify_plan(has_llm: bool, finding_count: usize, cred_count: usize) -> VerifyPlan`:
    tanpa LLM → `Skip("no LLM")`; ada temuan → `VerifyFindings(n)`; tak ada temuan tapi ada kredensial → `SmokeTest`; tak ada keduanya → `Skip("nothing to verify")`.
  - `fn classify_browser_blocked(tool_output: &str) -> bool` → true bila output memuat sinyal Take-Over (`"423"` / `"operator Take-Over"`).

- [ ] **Step 1: Tulis test gagal** (`#[test]`): tabel kasus untuk `decide_verify_plan` (4 kombinasi) + `classify_browser_blocked("Browser HTTP 423: ...")==true`.
- [ ] **Step 2: GAGAL.** `cargo test decide_verify_plan`.
- [ ] **Step 3: Implementasi** kedua fungsi.
- [ ] **Step 4: LULUS.**
- [ ] **Step 5: Commit.** `git add -A && git commit -m "engine: pure verify-plan decision helpers"`

---

### Task 7: `run_verification_stage` + hook wajib di loop

**Files:**
- Modify: `src/agent/engine.rs` (metode `run_verification_stage`, pemanggilan di `run_task_loop`; reset `verification_status` di `start_task`)

**Interfaces:**
- Consumes: `decide_verify_plan`/`classify_browser_blocked` (Task 6), `verify_tools`/`VERIFY_PROMPT` (Task 2/3), budget verifikasi (Task 4), `set_task_verification`/`list_finding_verifications` (Task 1).
- Produces: `async fn run_verification_stage(&self, exploration_id: i64)` yang: set status `running` (atau `skipped`) → susun pesan awal (daftar temuan + role kredensial tanpa rahasia) → `run_agent_turns("verifier", VERIFY_PROMPT, &verify_tools(), verification_turns, false, &verification_ledger)` → rangkum → `set_task_verification(done|skipped, summary)`. Dipanggil **sekali** sebelum `run_task_loop` keluar untuk status selesai, dijaga `verification_status != "pending"` sudah berarti sudah jalan.

- [ ] **Step 1: Tulis test gagal** (deterministik, tanpa LLM): panggil `engine.run_verification_stage(task_id)` pada task tanpa profil LLM & tanpa kredensial/temuan → `get_task().verification_status == "skipped"` dan task tak menggantung. (Gunakan `Engine::new` dengan `LlmPool` kosong seperti jalur `!has_configured_profile`.)
- [ ] **Step 2: GAGAL.** `cargo test run_verification_stage`.
- [ ] **Step 3: Implementasi** metode + hook. Hook: di `run_task_loop`, tepat sebelum `break` pada status selesai (`achieved`) — bila `task.verification_status == "pending"`, jalankan `run_verification_stage` lalu lanjut/break. Reset `verification_status='pending'` di `start_task` agar rescan memverifikasi ulang. Pastikan `verification_ledger` dibangun dari budget Task 4, independen dari `ledger` utama.
- [ ] **Step 4: LULUS.** `cargo test run_verification_stage`, lalu `cargo test` penuh.
- [ ] **Step 5: Commit.** `git add -A && git commit -m "engine: mandatory browser verification stage + hook"`

---

### Task 8: Kontrak REST (tasks & findings menyertakan data verifikasi)

**Files:**
- Modify: `src/server/mod.rs` (handler findings & task detail menyertakan `verification_status`, `verification_summary`, `verified_at`, dan `verifications[]` per temuan)

**Interfaces:**
- Consumes: `list_finding_verifications` + kolom task (Task 1).
- Produces: field JSON tambahan pada response `GET /api/tasks/{id}` dan `GET /api/findings` (bentuk di spec §5.5). Tak ada endpoint baru.

- [ ] **Step 1:** Perbarui handler agar menyertakan field; `cargo build --release` sukses bersih (ini kontrak serialisasi; diuji manual via curl pada verifikasi akhir).
- [ ] **Step 2: Commit.** `git add -A && git commit -m "api: expose verification status & records"`

---

## Catatan eksekusi
- UI (badge/panel bukti) BUKAN bagian plan ini — dirancang di dokumen UI terpisah sesudahnya; Task 8 hanya memastikan datanya tersedia.
- Verifikasi akhir keseluruhan: `cargo test` (semua lulus), `cargo build --release`, lalu jalankan daemon dan amati satu scan mencapai fase "Verifikasi" dan Live Browser bergerak.
