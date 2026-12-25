# Rencana Implementasi — Integrasi foxguard (HUNTR)

> **Untuk pekerja agentik:** REQUIRED SUB-SKILL: gunакan superpowers:subagent-driven-development atau superpowers:executing-plans untuk mengeksekusi rencana ini tugas-demi-tugas. Langkah memakai sintaks checkbox (`- [ ]`).

**Goal:** Saat sebuah website punya folder kode lokal, HUNTR menjalankan foxguard (SAST, read-only) di awal scan dan menyuntikkan peta route + dugaan statis ke otak scan sebagai *fakta* dan *dugaan* — tak pernah sebagai Temuan sampai dibuktikan dari luar.

**Architecture:** Modul baru `src/foxguard/` memanggil biner foxguard sekali (`graph --missing-guard`, `scan`, `secrets`), mem-parse JSON nyata ke struct Rust, lalu menormalkannya jadi (a) node `fact` (`source:"static_analysis"`) berisi ringkasan peta + route tak-terjaga, dan (b) node `fact` ber-payload `lead` (dugaan) berstatus `belum_terbukti`. Hook di `engine.rs` menanam ini sebelum Goal Decomposer. Saat worker memanggil `report_finding`, dugaan yang cocok (kelas + lokasi route/berkas) ditandai `terkonfirmasi`. Endpoint + bagian UI "Petunjuk statis" menampilkan dugaan terpisah dari Temuan.

**Tech Stack:** Rust (Tokio/Axum, rusqlite), Angular 22 (vitest), biner foxguard v0.15.0 (Apache-2.0).

**Spec:** `docs/superpowers/specs/2026-12-25-huntr-foxguard-integrasi-design.md`

## Global Constraints

- foxguard dipanggil **read-only, tanpa jaringan**, dengan argumen **hanya** subperintah + path root folder (tidak ada URL/argumen jaringan). Root diperoleh dari `resolve_code_source` → `CodeSource::Local(LocalCodeTarget.app_root_path)` dan divalidasi `localfs::validate_root`. SSH di luar lingkup (lewati).
- Jika biner foxguard tidak ada atau SHA-256 tak cocok `deploy/foxguard.pin`, fitur **mati diam-diam**: scan jalan blackbox murni, satu baris aktivitas "analisis statis dilewati".
- **Dugaan tidak pernah jadi Temuan tanpa bukti luar.** Promosi hanya terjadi saat `report_finding` (bukti/PoC luar) membuat Temuan yang cocok dengan dugaan.
- **Tanpa migrasi DB baru** untuk sumber fakta: fakta = node `exploration_nodes` (`kind='fact'`), `source` string bebas; dugaan = node `fact` ber-payload `{"kind":"lead", ...}` dengan `source:"static_analysis"`.
- Patch/remediasi tetap manual (klik approve programmer) — tidak disentuh rencana ini.
- Semua string yang dilihat pengguna dwibahasa via `web/src/app/i18n/{id,en}.ts` dan makro `tr!` di Rust.
- Kedua suite tetap hijau: server `cargo test --config 'profile.dev.package.huntr.debug=0'`; web `cd web && npx ng test --watch=false`.
- Fixture JSON nyata ada di `docs/superpowers/specs/foxguard-sample-output/{graph,scan,secrets}.json` (graph: 34 route, 8 `missingGuard:true`; scan: 28; secrets: 1). Tes membacanya via `env!("CARGO_MANIFEST_DIR")`.

## Review Focus

- **JSON foxguard rusak/terpotong** (`truncated:true`, field hilang): parser harus mengembalikan error yang ditangani hook sebagai "lewati", **tidak** mem-panik dan **tidak** menggagalkan scan. → diuji di Task 1 & 4.
- **Folder besar / foxguard lambat:** panggilan foxguard dibatasi waktu (timeout); melewati batas = lewati, scan lanjut. → diuji di Task 3.
- **Format path Windows** foxguard (`"server.js"` pada graph vs `".\\db.js"` pada scan): dinormalkan konsisten agar korelasi dugaan↔Temuan cocok. → diuji di Task 2 & 5.
- **Dugaan yang tak pernah terbukti:** tetap berstatus `belum_terbukti`, tak pernah muncul sebagai Temuan. → diuji di Task 5 (kasus tanpa finding cocok).
- **Website sumber kode SSH-saja / tanpa folder:** foxguard dilewati bersih, perilaku lama utuh. → diuji di Task 4.

---

## Struktur file

- `src/foxguard/mod.rs` — modul publik: tipe laporan, `run()`, `locate_binary()`, normalisasi.
- `src/foxguard/parse.rs` — struct deserialisasi + `parse_graph/parse_scan/parse_secrets`.
- `src/foxguard/normalize.rs` — `to_seeds()` → fakta + dugaan.
- `src/config.rs` — tambah field `foxguard_path: Option<String>` + env `HUNTR_FOXGUARD_PATH`.
- `src/agent/engine.rs` — tambah `seed_foxguard()` + panggilan sebelum `set_goals`.
- `src/agent/tools.rs` — tambah `"static_analysis"` ke enum `source` `def_record_fact`; korelasi dugaan di handler `report_finding`.
- `src/agent/prompts.rs` — tambah panduan dugaan + sumber `static_analysis`.
- `src/db/mod.rs` — `list_static_leads()`, `confirm_lead()` (update payload node + edge).
- `src/server/websites.rs` — endpoint `GET .../static-leads`.
- `web/src/app/api/huntr-api.ts` — metode `staticLeads()`.
- `web/src/app/pages/website/static-leads.ts` (+ `.spec.ts`) — bagian "Petunjuk statis".
- `deploy/foxguard.pin` — path + SHA-256 rilis terpin (sudah ada; dipakai `locate_binary`).

---

### Task 1: Parser JSON foxguard

**Files:**
- Create: `src/foxguard/mod.rs`, `src/foxguard/parse.rs`
- Modify: `src/main.rs` (daftarkan `mod foxguard;`)
- Test: inline `#[cfg(test)]` di `parse.rs`, membaca fixture di `docs/superpowers/specs/foxguard-sample-output/`.

**Interfaces:**
- Produces: `pub struct GraphOutput { pub routes: Vec<Route>, #[serde(default)] pub truncated: bool }`; `pub struct Route { pub method: String, pub path: String, pub file: String, pub line: u32, #[serde(default)] pub middleware: Vec<String>, #[serde(default, rename = "missingGuard")] pub missing_guard: bool, #[serde(default, rename = "sinksReachable")] pub sinks_reachable: Vec<String> }`; `pub struct ScanOutput { #[serde(default)] pub findings: Vec<ScanFinding> }`; `pub struct ScanFinding { pub rule_id: String, #[serde(default)] pub cwe: String, pub severity: String, pub description: String, pub file: String, pub line: u32, #[serde(default)] pub snippet: String, #[serde(default)] pub confidence: f32 }`. Fungsi `pub fn parse_graph(s: &str) -> Result<GraphOutput>`, `pub fn parse_scan(s: &str) -> Result<ScanOutput>`, `pub fn parse_secrets(s: &str) -> Result<ScanOutput>` (secrets memakai bentuk yang sama dengan scan).

- [ ] **Step 1 — tes gagal:** `fn parses_real_graph_fixture()`: baca `graph.json`, `parse_graph` → `routes.len()==34`, dan route dengan `path=="/api/admin/users"` punya `missing_guard==true`; hitung `routes.iter().filter(|r| r.missing_guard).count()==8`.
- [ ] **Step 2:** jalankan, pastikan gagal (tipe belum ada).
- [ ] **Step 3:** definisikan struct + `parse_graph` (serde_json).
- [ ] **Step 4 — tes gagal:** `fn parses_real_scan_fixture()`: `scan.json` → `findings.len()==28`, ada `rule_id=="js/no-weak-crypto"`. `fn parses_real_secrets_fixture()`: `secrets.json` → `findings.len()==1`, `rule_id` diawali `"secret/"`.
- [ ] **Step 5:** implementasi `parse_scan`/`parse_secrets`.
- [ ] **Step 6 — tes gagal lalu hijau:** `fn malformed_json_is_error_not_panic()`: `parse_graph("{ not json")` → `Err`, bukan panic.
- [ ] **Step 7:** jalankan semua, hijau. **Commit** `foxguard: parser JSON (graph/scan/secrets) terhadap fixture nyata`.

### Task 2: Normalisasi → fakta + dugaan

**Files:**
- Create: `src/foxguard/normalize.rs`
- Test: inline di `normalize.rs`.

**Interfaces:**
- Consumes: `GraphOutput`, `ScanOutput` (Task 1).
- Produces: `pub struct Seeds { pub map_fact: FactSeed, pub leads: Vec<LeadSeed> }`; `pub struct FactSeed { pub summary: String, pub detail: String }`; `pub struct LeadSeed { pub summary: String, pub vuln_class: String, pub route: Option<String>, pub file: String, pub line: u32, pub rule_id: String, pub severity: String }`. Fungsi `pub fn to_seeds(graph: &GraphOutput, scan: &ScanOutput, secrets: &ScanOutput) -> Seeds`. Normalisasi path: `pub fn norm_path(p: &str) -> String` yang menyeragamkan `.\\x` dan `x` → `x` (buang prefiks `./`/`.\`, ubah `\`→`/`).

- [ ] **Step 1 — tes gagal:** `fn map_fact_lists_unguarded_routes()`: `to_seeds` dari fixture → `map_fact.detail` memuat ke-8 path tak-terjaga termasuk `/api/admin/users` dan `/api/complaints/:id`, dan `map_fact.summary` menyebut "34 route, 8 tanpa penjaga".
- [ ] **Step 2:** jalankan, gagal.
- [ ] **Step 3:** implementasi bagian peta `to_seeds` (kumpulkan `routes` yang `missing_guard`).
- [ ] **Step 4 — tes gagal:** `fn leads_come_from_scan_and_secrets()`: jumlah `leads` == 28 + 1; tiap lead punya `file` ter-normalisasi (tanpa `.\`), `vuln_class` dipetakan dari `rule_id`/`cwe` (mis. `js/no-weak-crypto`→`"kripto-lemah"`, `secret/*`→`"rahasia"`), dan `severity` terbawa.
- [ ] **Step 5:** implementasi pemetaan lead + `norm_path` + tabel `rule_id`→`vuln_class`.
- [ ] **Step 6 — tes gagal lalu hijau:** `fn norm_path_unifies_windows_and_posix()`: `norm_path(".\\db.js")==norm_path("db.js")=="db.js"`.
- [ ] **Step 7:** hijau. **Commit** `foxguard: normalisasi output jadi fakta peta + dugaan`.

### Task 3: Temukan & jalankan biner foxguard

**Files:**
- Modify: `src/config.rs` (field `foxguard_path`), `src/foxguard/mod.rs` (`locate_binary`, `run`)
- Test: inline di `mod.rs`; satu tes integrasi memakai `sample/` repo + biner terpin **bila tersedia** (di-skip bila tidak).

**Interfaces:**
- Consumes: `parse_*` (Task 1), `to_seeds` (Task 2), `AppConfig`.
- Produces: `pub fn locate_binary(cfg: &AppConfig) -> Option<PathBuf>` (urutan: `cfg.foxguard_path` → `HUNTR_FOXGUARD_PATH` → path dari `deploy/foxguard.pin` dengan verifikasi SHA-256 → `None`). `pub fn run(bin: &Path, app_root: &Path, timeout: Duration) -> Result<Seeds>` — spawn `bin graph --missing-guard <root>`, `bin scan <root>`, `bin secrets <root>`, batasi waktu, parse, `to_seeds`. `cfg.foxguard_path: Option<String>` (env `HUNTR_FOXGUARD_PATH`) di `config.rs`.

- [ ] **Step 1 — tes gagal:** `fn missing_binary_returns_none()`: `locate_binary` dengan `foxguard_path=Some("tidak/ada.exe")` dan tanpa pin valid → `None`.
- [ ] **Step 2:** jalankan, gagal.
- [ ] **Step 3:** tambah field config + `locate_binary` (termasuk baca `deploy/foxguard.pin` + cek SHA-256; mismatch → `None`).
- [ ] **Step 4 — tes gagal:** `fn command_passes_only_subcommand_and_root()`: fungsi pembangun argumen `graph_args(root)` → tepat `["graph","--missing-guard", root]` (tanpa flag jaringan). *(Memenuhi syarat keamanan "percaya+verifikasi": argumen hanya root.)*
- [ ] **Step 5:** implementasi `run` memakai `std::process::Command ... .output()` dengan timeout (mis. `wait_timeout`/thread + kill), lewati subperintah yang gagal/kosong tanpa menggagalkan keseluruhan.
- [ ] **Step 6 — tes integrasi (di-skip bila biner tak ada):** `fn runs_on_repo_sample_if_binary_present()`: bila `locate_binary` → `Some`, `run(bin, Path::new("sample"), 60s)` → `leads` tak kosong dan `map_fact.detail` memuat `/api/admin/users`. Bila `None`, tes lulus-lewati.
- [ ] **Step 7:** hijau (`cargo test`). **Commit** `foxguard: lokasi biner terpin + eksekusi berbatas-waktu`.

### Task 4: Hook penyemaian di scan + prompt

**Files:**
- Modify: `src/agent/engine.rs` (`seed_foxguard` + panggilan di `search` sebelum `set_goals`), `src/agent/tools.rs` (enum `source`), `src/agent/prompts.rs` (panduan dugaan), `src/db/mod.rs` (`list_static_leads`)
- Test: inline di `engine.rs`/`db` dengan DB sementara + folder lokal = `sample/`.

**Interfaces:**
- Consumes: `foxguard::{locate_binary, run, Seeds}`, `remediation::resolve_code_source`, `db.add_node`, `db.add_edge`.
- Produces: `async fn seed_foxguard(&self, exploration_id: i64)` di `Engine` — resolve kode; jika `CodeSource::Local(l)` dan biner ada → `run` → `add_node(exploration_id,"fact",{"summary","source":"static_analysis","detail"},prio,"confirmed",Some("foxguard"))` untuk peta, dan satu node `fact` per dugaan `{"kind":"lead","summary","vuln_class","route","file","line","rule_id","severity","status":"belum_terbukti","source":"static_analysis"}`. Bila bukan Local atau biner `None` → kembali diam. `pub fn list_static_leads(&self, exploration_id: i64) -> Result<Vec<ExplorationNode>>` (node `kind='fact'` yang payload `source=="static_analysis"` dan `kind=="lead"`).

- [ ] **Step 1 — tes gagal:** `fn seed_inserts_facts_and_leads_for_local_folder()`: siapkan task+website dengan `upsert_website_local_code(website_id, "sample", false)`; panggil `seed_foxguard`; assert ada node `fact` peta ber-`source=static_analysis` dan `list_static_leads` > 0. *(Di-skip bila biner tak ada.)*
- [ ] **Step 2:** jalankan, gagal.
- [ ] **Step 3:** implementasi `seed_foxguard` + `list_static_leads`; panggil `self.seed_foxguard(exploration_id).await;` di `search` tepat sebelum `self.set_goals(...)` (engine.rs:441).
- [ ] **Step 4 — tes gagal:** `fn no_local_folder_seeds_nothing()`: website tanpa local code → `seed_foxguard` tak membuat node apa pun; `list_static_leads`==0 (tanpa butuh biner).
- [ ] **Step 5:** pastikan cabang non-Local/`None` kembali lebih awal.
- [ ] **Step 6 — prompt & schema:** tambah `"static_analysis"` ke enum `source` `def_record_fact` (tools.rs:1122) dan satu kalimat di `GOALS_PROMPT`/`PLANNER_PROMPT` (prompts.rs): dugaan `static_analysis` adalah **hipotesis** yang wajib dibuktikan dari luar sebelum jadi Temuan, dan arahkan ke route `missingGuard`. Tambah ringkasan peta ke input `set_goals` (engine.rs:627) bila ada.
- [ ] **Step 7:** jalankan semua `cargo test`, hijau. **Commit** `foxguard: semai fakta+dugaan ke scan sebelum goal-decomposer`.

### Task 5: Promosi dugaan → terkonfirmasi

**Files:**
- Modify: `src/db/mod.rs` (`confirm_lead`), `src/agent/tools.rs` (handler `report_finding`)
- Test: inline di `db`/`tools`.

**Interfaces:**
- Consumes: `list_static_leads`, `create_finding`/`add_node` (`report_finding`).
- Produces: `pub fn confirm_lead(&self, exploration_id: i64, finding_node_id: i64, vuln_class: &str, route_or_file: &str) -> Result<usize>` — tandai payload dugaan cocok `status="terkonfirmasi"`, tambah edge `finding_node_id --confirms--> lead_node_id`; kembalikan jumlah yang dikonfirmasi. Dipanggil di akhir handler `report_finding` (tools.rs ~:375) memakai `vuln_class` + lokasi.

- [ ] **Step 1 — tes gagal:** `fn finding_confirms_matching_lead()`: buat satu node dugaan (`vuln_class="idor"`, `route="/api/complaints/:id"`, `status="belum_terbukti"`); panggil `confirm_lead` dengan kelas+route cocok; assert payload jadi `terkonfirmasi` dan ada edge `confirms`.
- [ ] **Step 2:** jalankan, gagal.
- [ ] **Step 3:** implementasi `confirm_lead` (cocokkan `vuln_class` sama DAN (`route` sama ATAU `norm_path(file)` termuat di lokasi), hati-hati hanya menandai yang `belum_terbukti`).
- [ ] **Step 4 — tes gagal:** `fn unmatched_finding_leaves_lead_unproven()`: finding kelas lain → dugaan tetap `belum_terbukti`, tak ada edge. **(Invarian inti.)**
- [ ] **Step 5:** pastikan tidak ada promosi lintas-kelas.
- [ ] **Step 6:** sambungkan panggilan di handler `report_finding`; `fn report_finding_triggers_confirmation()` end-to-end kecil.
- [ ] **Step 7:** hijau. **Commit** `foxguard: promosi dugaan jadi terkonfirmasi lewat Temuan bukti-luar`.

### Task 6: Endpoint API daftar dugaan

**Files:**
- Modify: `src/server/websites.rs` (route baru), `src/server/mod.rs` bila perlu daftarkan
- Test: inline tes HTTP (pola uji server yang ada).

**Interfaces:**
- Consumes: `db.list_static_leads`.
- Produces: `GET /api/websites/:id/scans/:eid/static-leads` → JSON array `{summary, vuln_class, route, file, line, severity, status}` (dipetakan dari payload node). Handler `async fn list_static_leads(...)`.

- [ ] **Step 1 — tes gagal:** `fn static_leads_endpoint_returns_seeded_leads()`: semai 2 node dugaan via DB, panggil handler, assert 2 item dengan field benar dan `status`.
- [ ] **Step 2–4:** jalankan gagal → implementasi handler + route → hijau.
- [ ] **Step 5:** **Commit** `foxguard: endpoint daftar dugaan per-scan`.

### Task 7: UI "Petunjuk statis"

**Files:**
- Create: `web/src/app/pages/website/static-leads.ts` (+ `static-leads.spec.ts`)
- Modify: `web/src/app/api/huntr-api.ts` (metode `staticLeads(websiteId, scanId)`), halaman website yang menampung (mis. `findings.ts`/`overview.ts`) untuk menyertakan bagian ini, i18n `id.ts`/`en.ts`.
- Test: `static-leads.spec.ts` (vitest).

**Interfaces:**
- Consumes: endpoint Task 6 via `HuntrApi`.
- Produces: komponen `StaticLeadsSection` yang menampilkan dugaan **terpisah dari Temuan**, menandai `belum_terbukti` vs `terkonfirmasi`, dengan label i18n "Petунjuk statis (foxguard)".

- [ ] **Step 1 — tes gagal:** `static-leads.spec.ts`: dengan stub `HuntrApi.staticLeads` mengembalikan 2 dugaan (satu terkonfirmasi), komponen merender 2 baris, label kelas/severity, dan badge status; menampilkan teks kosong bila tak ada.
- [ ] **Step 2–4:** jalankan gagal → implementasi komponen + metode api + i18n → hijau (`npx ng test`).
- [ ] **Step 5:** pastikan bagian ini terpisah visual dari daftar Temuan (bukan bercampur). **Commit** `foxguard: bagian UI Petunjuk statis terpisah dari Temuan`.

### Task 8: Verifikasi keamanan "percaya + verifikasi"

**Files:**
- Create: `docs/superpowers/specs/foxguard-verifikasi-keamanan.md` (catatan hasil uji)
- Test: inline (argumen) + prosedur manual terdokumentasi.

- [ ] **Step 1:** tes `command_passes_only_subcommand_and_root` (Task 3 Step 4) sudah mengunci: tak ada argumen jaringan.
- [ ] **Step 2 — uji empiris (manual, dicatat):** jalankan foxguard pada `sample/` dengan koneksi keluar dipantau (mis. `netstat`/firewall-log) dan konfirmasi **tidak ada koneksi keluar**; konfirmasi hanya berkas di dalam `sample/` yang dibaca (foxguard mencetak `root` di output — assert `root` == path yang diberikan). Catат hasil di `foxguard-verifikasi-keamanan.md`.
- [ ] **Step 3:** **Commit** `foxguard: catatan verifikasi keamanan (tanpa jaringan, dalam folder)`.

---

## Penutup

Setelah tugas terakhir: jalankan kedua suite penuh (`cargo test --config 'profile.dev.package.huntr.debug=0'` dan `cd web && npx ng test --watch=false`), lalu review seluruh branch (reviewer segar bila ada). Perbaiki temuan Critical/Important satu lintasan (tiap perbaikan RED→GREEN + suite hijau); Minor dicatat.

## Self-review (diisi penulis)

- **Cakupan spec:** peta+route tak-terjaga (Task 2/4), dugaan injeksi/rahasia (Task 1/2/4), opsional-folder (Task 4), mati-diam (Task 3), dugaan≠Temuan tanpa bukti luar (Task 5, invarian diuji), UI terpisah (Task 7), keamanan percaya+verifikasi (Task 3/8), biner terpin (Task 3). SSH sengaja di luar (lewati) — sesuai Bukan-sasaran.
- **Konsistensi tipe:** `Seeds/FactSeed/LeadSeed` dari Task 2 dipakai Task 3/4; `list_static_leads`/`confirm_lead` dari Task 4/5 dipakai Task 6; `staticLeads()` dari Task 7 memakai endpoint Task 6. `norm_path` dipakai Task 2 & 5 (korelasi).
- **Tanpa migrasi DB:** dugaan sebagai node `fact` ber-payload `lead` + `source:"static_analysis"` — tak mengubah skema; `kind='fact'` sudah diizinkan CHECK.
- **Review Focus:** JSON rusak (T1/T4), timeout (T3), path Windows (T2/T5), dugaan tak terbukti (T5), SSH/tanpa folder (T4) — tiap satu punya tes.
