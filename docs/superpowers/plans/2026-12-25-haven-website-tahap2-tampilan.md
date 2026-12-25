# HUNTR Tahap 2: Tampilan Berbasis Website — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mengganti seluruh tampilan lama dengan halaman daftar website, detail per website dan per scan, serta kartu temuan dua kolom yang dikonfirmasi dengan satu klik.

**Architecture:** Alamat halaman memuat website dan scan (`/website/3/scan/5/temuan`), sehingga setiap halaman hanya meminta data scan di alamatnya. Satu `WebsiteStore` per website memegang data bersama dan satu pewaktu; halaman memuat datanya lewat `perScan`, yang membuang jawaban milik scan sebelumnya. Server hanya ditambah: screenshot website, saringan per scan, dan tautan langsung.

**Tech Stack:** Angular 22.3 (standalone, signals, tanpa pustaka UI tambahan), vitest + jsdom, Rust/Axum 0.8, Playwright sidecar.

**Spec:** `docs/superpowers/specs/2026-12-25-huntr-website-first-design.md` (bagian 4, 8, dan 13, tanpa dropdown "Scan aktif"; urutan di bagian 10)

## Global Constraints

- Branch `aptiscan`; tidak ada commit ke `main`.
- Kode pengguna hanya berubah setelah klik **Konfirmasi & Terapkan** atau **Batalkan perbaikan**.
- Kunci LLM hanya diisi pemilik di Pengaturan. Tes dan uji coba tidak pernah mengisinya.
- Semua teks yang dibaca pengguna tersedia dalam bahasa Indonesia dan Inggris: tampilan, pesan server, teks AI, laporan, panduan uji, dan perintah terminal. Bahasa awal Indonesia. Contoh teks di rencana ini memakai versi Indonesia.
- Teks tampilan hanya boleh berasal dari kamus (`i18n/id.ts`, `i18n/en.ts`); teks server yang dibaca pengguna memakai `tr!("…", "…")`.
- Alamat halaman, nilai di database, nama kolom CSV, dan instruksi teknis untuk AI tidak ikut berganti bahasa.
- Ikon garis (`<app-icon>`) menggantikan emoji.
- Warna, tema terang/gelap, dan font yang ada dipertahankan. Kunci `haven_theme` tetap.
- Setiap halaman sidebar hanya menampilkan data scan yang dipilih.
- Rute API lama tetap ada di server; yang dihapus hanya pemakaiannya di tampilan.
- Permintaan berkala dan formulir yang menampilkan error sendiri memakai `QUIET` agar tidak memunculkan notifikasi ganda.
- Perintah tes tampilan: `npx ng test --watch=false` di `web/`. Perintah tes server: `cargo test`.

## Review Focus

1. Pindah scan saat jawaban scan lama belum datang: data lama tidak pernah muncul di scan baru. → Task 7
2. Alamat berisi scan milik website lain atau yang sudah dihapus (`/website/1/scan/3`): pesan jelas, bukan data website lain. → Task 7
3. Website mati saat ditambahkan, atau alamatnya diganti saat gambar sedang diambil: website tetap tersimpan, dan gambar alamat lama tidak dipakai. → Task 3
4. HUNTR mati atau dinyalakan ulang saat scan dipantau: data terakhir tetap tampil dengan keterangan terputus, lalu pulih sendiri. → Task 7
5. Tombol Simpan atau Mulai Scan ditekan dua kali: hanya satu website atau satu scan yang dibuat. → Task 6, Task 7
6. Bahasa diganti saat scan berjalan atau panduan uji sudah diubah pengguna: teks AI berikutnya memakai bahasa baru, dan panduan yang diubah pengguna tidak tertimpa. → Task 2

## Yang sengaja tidak dibawa dari tampilan lama

Halaman Ringkasan global (skor kesiapan, diagram donat), mengubah tujuan dan alamat scan yang sudah dibuat, mengubah mode saat scan berjalan, pilihan diff satu kolom, dan Salin diff. Tidak satu pun ada di daftar "Fitur lama yang dipertahankan" pada desain.

## File Structure

Semua jalur tampilan relatif terhadap `web/src/app/`.

| File | Tanggung jawab |
|---|---|
| `src/i18n.rs` (baru) | Bahasa yang berlaku di server dan makro `tr!` |
| `skills/id/*.md`, `skills/en/*.md` | Panduan uji bawaan dalam dua bahasa |
| `src/server/screenshots.rs` (baru) | Ambil, simpan, dan sajikan gambar website; sebab gagal yang mudah dibaca |
| `src/server/mod.rs`, `src/server/websites.rs`, `src/db/*` | Saringan per scan, tautan langsung, kolom tambahan |
| `i18n/{id,en}.ts`, `core/language.service.ts` (baru) | Kamus tampilan dan pilihan bahasa |
| `ui/{icon,menu,dialog,confirm,topbar}.ts` (baru) | Komponen dasar yang dipakai semua halaman |
| `ui/{code-source-form,account-fields}.ts` (baru) | Formulir yang sama di Tambah Website dan Atur website |
| `core/{theme.service,labels,scan-status,goal-templates,diff-pairs}.ts` (baru) | Logika murni dan teks label |
| `core/{website-store,per-scan,patch-jobs}.ts` (baru) | Data website, pemuatan per scan, pembuatan patch yang tetap berjalan saat pindah halaman |
| `pages/home/*` (baru) | Daftar website dan panel tambah |
| `pages/website/*` (baru) | Kerangka, Ringkasan, Progres, Temuan, Browser, Lalu lintas, Persetujuan, Riwayat, Atur |
| `pages/settings/*` | Topbar, tab aturan persetujuan, teks Indonesia |
| `pages/{dashboard,tasks,findings,approvals,traffic,wire-lab}/` | Dihapus di Task 12 |

---

### Task 1: Server menyajikan data milik satu scan

**Files:**
- Modify: `src/db/mod.rs`, `src/server/mod.rs`, `src/server/websites.rs`

**Interfaces — Produces:**
- `Database::search_traffic` (tanda tangan tetap): saringan scan, host, dan kata kunci dijalankan di SQL sebelum `LIMIT`. Sekarang scan lama kehilangan rekaman begitu scan lain menambah 500 baris.
- `Database::list_pending_approvals(&self, task_id: Option<i64>, only_pending: bool)`; `GET /api/intercept/pending?task_id=&all=`
- `coverage_summary` dan `progress.assets_count` hanya menghitung aset yang tertaut ke scan itu (`exploration_anchors`). Perencana AI membaca angka yang sama.
- `Database::list_website_assets(&self, task_id: i64, asset_type: Option<&str>, limit: usize)`: aset dari semua scan milik website yang sama. Alat AI `list_assets` memakainya; sekarang alat itu memperlihatkan aset website lain, dan batas pengujian belum memeriksa port (tahap 3).
- Setiap scan di `/api/websites` dan `/api/websites/{id}` mendapat `applied_patches: number` (patch `applied` atau `verified_fixed`) dan `pending_approvals: number`.
- `POST /api/code-source/check` menerima `website_id`. Bila `ssh.secret` kosong, rahasia tersimpan dipakai hanya jika host, port, dan username sama dengan yang tersimpan. Bila berbeda: `ok: false`, "Isi ulang sandi atau kunci SSH karena alamat server berubah."
- Tautan langsung: alamat tanpa ekstensi file → 200 `index.html`; file yang tidak ada → 404; `/api/<tidak dikenal>` → 404 JSON `{"error":"alamat API tidak dikenal"}`. Jawaban HTML membawa `cache-control: no-cache`.
- Teks tahap: "Siap dijalankan", "Menyusun tujuan", "Memetakan halaman", "Menguji (2/5 tugas)", "Membuktikan temuan (1/3 tujuan)", "Merencanakan ronde berikutnya (5/5 tugas)", "Memverifikasi temuan lewat browser", "Selesai".

- [ ] **Step 1: Tulis tes yang gagal**

```rust
// db: old_scan_traffic_survives_newer_scans
//   1 rekaman untuk scan A, lalu 600 untuk scan B → search_traffic(Some(A), None, None, 100).len() == 1
// db: assets_are_counted_per_scan
//   aset x di scan A, aset y di scan B → compute_task_progress(A).assets_count == 1
// db: ai_sees_only_assets_of_its_website
//   scan A1 dan A2 di website A, B di website B → list_website_assets(A2) berisi aset A1 dan A2, tanpa B
// server: pending_approvals_are_per_scan
//   satu permintaan per scan → ?task_id=A mengembalikan 1; website A: last_scan.pending_approvals == 1
// server: scan_reports_applied_patches — patch applied + patch proposed → applied_patches == 1
// server: deep_links_open_the_app
//   "/website/3/scan/5/temuan" → 200, text/html, cache-control no-cache
//   "/main-lama.js" → 404;  "/api/tidak-ada" → 404 dan body["error"] == "alamat API tidak dikenal"
// server: saved_ssh_secret_only_for_same_server
//   host lain, secret kosong → ok == false dan pesan memuat "Isi ulang sandi"
```

- [ ] **Step 2: Pastikan gagal** — `cargo test` → ketujuh tes baru gagal karena perilakunya belum ada.
- [ ] **Step 3: Implementasikan.** Pencarian teks memakai `instr(lower(kolom), lower(?))` agar `%` dan `_` tidak punya arti khusus.
- [ ] **Step 4: Pastikan lulus** — `cargo test` → semua lulus.
- [ ] **Step 5: Commit** — `feat(api): per-scan data and deep links for the new UI`

### Task 2: Dua bahasa di server

**Files:**
- Create: `src/i18n.rs`, `skills/id/*.md`, `skills/en/*.md` (berkas `skills/*.md` lama dipindah ke bahasanya)
- Modify: `src/main.rs`, `src/db/{mod,websites,migrate}.rs`, `src/server/*.rs`, `src/agent/{prompts,engine,remediation}.rs`, `src/report/mod.rs`, `src/{website,patching}.rs`, `src/{localfs,ssh,llm,browser,security}/…` untuk pesan yang sampai ke pengguna

**Interfaces — Produces:**
- `i18n::Lang { Id, En }` dengan `parse(&str) -> Option<Lang>` dan `code() -> &'static str`; `i18n::current() -> Lang`; `i18n::set_current(Lang)`. Dalam tes nilainya per thread, supaya tes tidak saling mengganggu.
- `tr!("teks Indonesia {}", "English text {}", arg…) -> String`
- `Database::language() -> Lang` (kunci `language` di tabel `settings`; awal `Id`) dan `Database::set_language(Lang) -> Result<()>` yang juga memanggil `set_current`. `bootstrap_runtime` memuatnya, sehingga perintah terminal memakai bahasa yang sama.
- `GET /api/language` → `{"language":"id"}`; `PUT /api/language {"language":"en"}` → nilai baru; nilai lain → 400.
- `prompts::localized(base) -> String` memakai bahasa yang berlaku saat dipanggil, dan menyuruh AI memakai bahasa itu walau tujuan atau catatan lama berbahasa lain. Pembuat patch memakainya juga (`root_cause`).
- `Database::sync_builtin_skills(&self, dir: &Path, lang: Lang) -> Result<usize>`: panduan bawaan yang belum diubah pengguna diganti ke bahasa itu; yang sudah diubah dibiarkan. Dipanggil saat mulai dan saat bahasa diganti.
- Teks tahap, sebab gagal, laporan Markdown, dan aktivitas mesin memakai `tr!`. Alasan gagal screenshot disimpan mentah dan diterjemahkan saat dibaca (Task 3).

- [ ] **Step 1: Tulis tes yang gagal**

```rust
// server: language_is_saved_and_changes_messages
//   PUT en → GET "en"; GET /api/tasks/999 → error "Scan not found"; PUT id → "Scan tidak ditemukan"; PUT "fr" → 400
// prompts: ai_writes_in_the_chosen_language — En: memuat "English", tidak memuat "Bahasa Indonesia"; Id: sebaliknya
// remediation: skrip LLM menerima prompt berbahasa terpilih
// report: report_follows_language — En "## Findings" dan "**Recommendation**"; Id "## Temuan" dan "**Rekomendasi**"
// db: edited_playbooks_survive_a_language_change
//   ubah satu panduan, ganti bahasa → yang diubah tetap, yang lain berbahasa baru; ganti kembali → pulih
// db: phase_follows_language — "Memetakan halaman" ↔ "Mapping pages"
```

- [ ] **Step 2: Pastikan gagal** — `cargo test` → tes baru gagal karena bahasa belum ada.
- [ ] **Step 3: Implementasikan.** Pastikan tidak ada logika yang bergantung pada isi pesan (`contains("…")` pada teks yang kini berganti bahasa).
- [ ] **Step 4: Pastikan lulus** — `cargo test` → semua lulus.
- [ ] **Step 5: Commit** — `feat(i18n): Indonesian and English for messages, AI output and reports`

### Task 3: Screenshot website

**Files:**
- Create: `src/server/screenshots.rs`
- Modify: `browser-agent/server.mjs`, `src/browser/mod.rs`, `src/db/websites.rs`, `src/server/mod.rs`, `src/server/websites.rs`, `src/main.rs`

**Interfaces — Produces:**
- Sidecar `POST /capture {url}` → `{ screenshot_b64 }`. Konteks baru tanpa cookie, ukuran 1280×800, batas 25 detik, konteks selalu ditutup. Ditangani sebelum `getSession` agar tidak membuat sesi scan.
- `BrowserClient::capture(&self, url: &str) -> Result<Vec<u8>>`
- `Database::save_website_screenshot(&self, id: i64, url: &str, png: &[u8]) -> Result<bool>` dan `save_website_screenshot_error(&self, id: i64, url: &str, raw: &str) -> Result<bool>` (pesan mentah): `false` bila website terhapus atau alamatnya sudah bukan `url`. Kegagalan tidak menghapus gambar yang sudah ada.
- `Database::get_website_screenshot(&self, id: i64) -> Result<Option<Vec<u8>>>`; `WebsiteRecord.screenshot_at: Option<String>`; `update_website` membuang gambar bila alamat berubah.
- `pub(super) fn start_capture(st: &AppState, id: i64)`: satu pekerjaan per website, dicatat di `AppState.screenshot_jobs: Arc<Mutex<HashSet<i64>>>`. Bila penyimpanan mengembalikan `false` dan website masih ada, pengambilan diulang dengan alamat terbaru.
- `GET /api/websites/{id}/screenshot` → `image/png` atau 404. `POST` → 202; website tanpa alamat → 400. Ringkasan website mendapat `screenshot_pending: bool`.
- `POST /api/websites` dan `PUT` yang mengubah alamat memanggil `start_capture`.
- `fn screenshot_reason(raw: &str) -> String`, dipakai saat `screenshot_error` dikirim ke tampilan, jadi ikut berganti bahasa:

| Isi pesan asli | Teks |
|---|---|
| `ERR_CONNECTION_`, `ERR_ADDRESS_UNREACHABLE` | Website tidak bisa dihubungi. Pastikan alamatnya benar dan aplikasinya menyala. |
| `ERR_NAME_NOT_RESOLVED` | Nama domain tidak ditemukan. Periksa penulisan alamatnya. |
| `Timeout` | Website terlalu lama menjawab. |
| `not installed` | Browser HUNTR belum terpasang. Jalankan npm install di folder browser-agent. |
| `unknown route` | Browser HUNTR masih versi lama. Tutup HUNTR dan browser-agent, lalu jalankan lagi. |
| lainnya | Gambar tidak bisa diambil: *baris pertama, paling banyak 160 karakter* |

- [ ] **Step 1: Amankan tes yang ada.** `app()` di `src/server/websites.rs` memakai `BrowserClient::new(port tertutup, folder kosong)`, sehingga tes tidak pernah membuka Chrome atau menghubungi `a.id`.
- [ ] **Step 2: Tulis tes yang gagal** dengan sidecar tiruan (Axum di port 0: `/health`, dan `/capture` yang mengembalikan base64 dari `url`)

```rust
// picture_follows_after_adding: POST /websites langsung 201 dengan screenshot_pending == true;
//   setelah selesai GET screenshot == b"http://a.id/", content-type image/png, screenshot_pending == false
// dead_site_is_still_saved: /capture menjawab 500 "net::ERR_CONNECTION_REFUSED" →
//   website ada, has_screenshot == false, screenshot_error diawali "Website tidak bisa dihubungi."
// new_address_wins: tahan /capture pertama, PUT alamat b.id, lepaskan → GET screenshot == b"http://b.id/"
// failed_retake_keeps_old_picture: berhasil lalu gagal → gambar tetap ada, screenshot_error terisi
// one_job_per_website: dua POST saat tertahan → /capture dipanggil sekali
```

- [ ] **Step 3: Pastikan gagal** — `cargo test screenshots` → gagal karena rute belum ada (404).
- [ ] **Step 4: Implementasikan.**
- [ ] **Step 5: Pastikan lulus** — `cargo test` → semua lulus.
- [ ] **Step 6: Coba sidecar sungguhan** pada SP-Lapor: jalankan `node server.mjs` dengan `HUNTR_BROWSER_PORT=8799` di `browser-agent/`, kirim `/capture` untuk `http://127.0.0.1:3030`, simpan PNG di scratchpad, lihat gambarnya, lalu hentikan prosesnya. Harapan: halaman SP-Lapor terlihat; `/state?task_id=default` tetap `active: false`.
- [ ] **Step 7: Commit** — `feat(website): screenshot taken when a website is added`

### Task 4: Komponen dasar tampilan

**Files:**
- Create: `ui/icon.ts`, `ui/menu.ts`, `ui/dialog.ts`, `ui/confirm.ts`, `ui/topbar.ts`, `core/theme.service.ts`, `core/labels.ts`, `core/scan-status.ts`, beserta `*.spec.ts`
- Modify: `app.ts`, `app.html`, `app.css`, `app.spec.ts`, `app.routes.ts` (`pengaturan` → halaman Settings yang ada), `core/http-error.interceptor.ts`, `src/styles.css`, `api/huntr-api.ts`

**Interfaces — Produces:**
- `i18n/id.ts` mengekspor `const id = {…}` dan `type Dict = typeof id`; `i18n/en.ts` mengekspor `const en: Dict`. Teks yang belum diterjemahkan gagal saat kompilasi. Teks dengan angka berupa fungsi.
- `LanguageService` (root): `lang: Signal<'id' | 'en'>`, `t: Signal<Dict>`, `load(): void` (dari server saat aplikasi dibuka), `use(lang): Observable<void>` (simpan ke server; bila gagal, bahasa kembali). Salinan di `localStorage.haven_bahasa` dipakai sampai server menjawab. Atribut `lang` dan judul halaman ikut berganti.
- `<app-icon name="…" />` dengan tipe `IconName`; nama yang tidak dikenal gagal saat kompilasi.
- `<app-menu [label]>`: tombol dan daftar; tertutup setelah memilih, menekan Escape, atau mengklik di luar.
- `<app-dialog [title] (closed)>`: memakai `<dialog>`. `showModal` tidak ada di jsdom, jadi jatuh ke atribut `open`.
- `ConfirmService.ask(q: { title: string; message: string; confirmLabel: string; danger?: boolean }): Promise<boolean>`; tutup atau Escape = `false`.
- `<app-topbar>`: merek (ke `/`), tempat breadcrumb, penanda "AI belum diatur" ke `/pengaturan?tab=ai` bila `llm_configured` salah, tombol tema, tombol Pengaturan.
- `App` tinggal `<router-outlet>`, notifikasi, dan dialog konfirmasi. Halaman membawa `<app-topbar>` sendiri.
- `QUIET: HttpContextToken<boolean>`
- `labels.ts` menerima kamus sebagai argumen pertama: `SEVERITIES`, `severityLabel` (Kritis, Tinggi, Sedang, Rendah, Info), `findingStatusLabel` (`open` Terbuka, `confirmed` Dikonfirmasi, `fixed` Sudah diperbaiki, `false_positive` Bukan celah, `ignored` Diabaikan), `patchStatusLabel` (`proposed` Menunggu keputusan, `applied` Diterapkan, `verified_fixed` Terbukti tertutup, `rejected` Ditolak, `rolled_back` Dibatalkan), `relativeTime(lang, iso: string, now?: Date): string`
- `scan-status.ts`:
  - `type ScanPage = 'ringkasan' | 'progres' | 'temuan' | 'browser' | 'lalu-lintas' | 'persetujuan'`
  - `isActive(scan: TaskRecord): boolean`: `running`, atau `achieved` dengan verifikasi `pending`/`running`
  - `statusLabel(t: Dict, scan: TaskRecord): string`: Belum dimulai, Berjalan, Dijeda, Memverifikasi, Selesai, Gagal, Dibatalkan
  - `landingPage(scan: TaskRecord): ScanPage`: `temuan` bila sudah selesai, selain itu `progres`
- `TaskRecord` mendapat `applied_patches?` dan `pending_approvals?`; `WebsiteRecord` mendapat `screenshot_at` dan `WebsiteSummary` mendapat `screenshot_pending`.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// scan-status: { achieved, 'running' } → isActive true, 'Memverifikasi', landing 'progres'
//   { achieved, 'done' } dan { achieved, 'skipped' } → false, 'Selesai', 'temuan'
//   { paused, 'pending' } → false, 'Dijeda', 'progres'
// labels: severityLabel(id, 'high') === 'Tinggi', severityLabel(en, 'high') === 'High'; relativeTime 5 menit → '5 menit lalu' / '5 minutes ago'
// language: use('en') → teks topbar 'Settings', html lang 'en', PUT /api/language; PUT gagal → kembali 'id'
// language: server menjawab 'en' sedangkan localStorage 'id' → 'en'
// menu: buka → item terlihat; Escape → hilang; klik item → hilang
// confirm: ask() + klik confirmLabel → true; + Batal → false; + tutup → false
// interceptor: permintaan QUIET gagal → toasts() kosong; permintaan biasa gagal → 1 notifikasi
// topbar: llm_configured false → tautan 'AI belum diatur'; true → tidak ada
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → gagal karena modul belum ada.
- [ ] **Step 3: Implementasikan.** Tes merek di `app.spec.ts` pindah ke `topbar.spec.ts`. Halaman lama tetap bisa dibuka lewat alamatnya sampai Task 12.
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false` dan `npm run build` → lulus.
- [ ] **Step 5: Commit** — `feat(ui): shared topbar, menu, dialog and labels`

### Task 5: Halaman awal

**Files:**
- Create: `pages/home/home.{ts,html,css}`, `pages/home/home.spec.ts`
- Modify: `app.routes.ts` (`''` → `Home`), `api/huntr-api.ts`

**Interfaces:**
- Consumes: `screenshot_*` (Task 3), komponen Task 4.
- Produces: `HuntrApi.screenshotUrl(site: WebsiteRecord): string` (`…/screenshot?v=<screenshot_at>`), `HuntrApi.captureScreenshot(id: number)`. Tampilan disimpan di `localStorage.haven_tampilan_website`: `besar` (awal), `kecil`, `detail`.

Kartu: gambar, nama, alamat, lalu satu baris keadaan. Bila scan aktif: status, persentase, dan bilah. Bila selesai: "4 temuan terbuka" dan jumlah per tingkat. Bila belum pernah: "Belum pernah discan". Bila ada izin yang menunggu: "Menunggu persetujuan Anda". Tabel Detail: website dan alamat, scan terakhir, temuan per tingkat, sumber kode. Seluruh kartu bisa diklik, tetapi hanya judulnya yang berupa tautan, sehingga tombol di dalam kartu tetap berfungsi.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// kosong → 'Belum ada website' dan tombol 'Tambah Website'
// pilih 'Kecil' → localStorage 'kecil'; komponen baru membuka 'kecil'; nilai 'aneh' → 'besar'
// scan aktif 60% → 'Berjalan' dan '60%'; selesai High 1 + Low 3 → '4 temuan terbuka'; tanpa scan → 'Belum pernah discan'
// screenshot_pending → 'Mengambil gambar…'; error → sebabnya dan 'Ambil ulang' memanggil captureScreenshot(id)
//   tanpa gambar dan tanpa error → 'Ambil gambar'
// pewaktu palsu: ada scan aktif atau gambar tertunda → listWebsites dipanggil lagi setelah 5 detik; selain itu tidak
// muat pertama gagal → 'HUNTR tidak bisa dihubungi' dan 'Coba lagi'; pemuatan berkala gagal → kartu tetap ada
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → gagal karena `Home` belum ada.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — tes dan `npm run build` lulus.
- [ ] **Step 5: Commit** — `feat(ui): home page listing websites`

### Task 6: Tambah website

**Files:**
- Create: `pages/home/add-website.{ts,html}`, `ui/code-source-form.ts`, `ui/account-fields.ts`, beserta `*.spec.ts`
- Modify: `pages/home/home.html`, `api/huntr-api.ts`

**Interfaces — Produces:**
- `interface CodeSourceValue { kind: 'local' | 'ssh' | 'none'; local: LocalCodeInput; ssh: SshInput }`, `emptyCodeSource(): CodeSourceValue`, `codeSourcePayload(v: CodeSourceValue): { local_code?: LocalCodeInput; ssh?: SshInput }` (hanya jenis yang dipilih)
- `<app-code-source-form [(value)] [websiteId] [hasSavedSecret]>`: pilihan Folder lokal / SSH / Nanti saja, dan tombol **Cek** yang menampilkan isi folder atau sebab gagal
- `<app-account-fields [(accounts)]>` untuk `CredentialInput[]`: peran, username, sandi; alamat login, header, cookie, dan catatan di "Opsi lanjutan"
- `<app-add-website (saved) (closed)>`

Bagian panel: **Website** (nama, alamat, dan alamat tambahan yang boleh diuji di "Opsi lanjutan"), **Sumber kode**, **Akun uji**. Setelah tersimpan, panel tertutup dan kartu baru muncul di daftar.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// 'Nanti saja' → payload tanpa local_code dan ssh; 'Folder lokal' → hanya local_code, walau kolom SSH pernah diisi
// alamat '127.0.0.1:3000' → 'Awali alamat dengan http:// atau https://', createWebsite tidak dipanggil, isian tetap
// klik Simpan dua kali sebelum dijawab → createWebsite dipanggil sekali
// jawaban 409 { error, website_id: 7 } → pesan server dan tautan ke '/website/7'
// jawaban 400 → pesan server; semua isian, termasuk akun uji, tetap ada
// baris akun yang seluruhnya kosong tidak dikirim
// Cek → { ok: true, entries: ['server.js'] } menampilkan 'server.js'; ok false menampilkan message
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false`.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — tes dan `npm run build` lulus.
- [ ] **Step 5: Commit** — `feat(ui): add a website with its code source and test accounts`

### Task 7: Kerangka website, Ringkasan, dan Mulai Scan

**Files:**
- Create: `core/website-store.ts`, `core/per-scan.ts`, `core/goal-templates.ts`, `pages/website/{website-shell,landing,scan-view,overview,start-scan}.ts` (dengan `.html`/`.css` bila perlu), beserta `*.spec.ts`
- Modify: `app.routes.ts`

**Interfaces — Produces:**

```ts
@Injectable() // disediakan oleh WebsiteShell, bukan root
class WebsiteStore {
  readonly website: Signal<WebsiteSummary | null>;
  readonly scans: Signal<TaskRecord[]>;        // terbaru dulu
  readonly state: Signal<'memuat' | 'ada' | 'tidak-ada' | 'gagal'>;
  readonly offline: Signal<boolean>;           // pemuatan terakhir gagal, data lama masih tampil
  readonly scanId: Signal<number | null>;      // dari alamat; tanpa itu yang terakhir dibuka; tanpa itu yang terbaru
  readonly scan: Signal<TaskRecord | null>;    // null bila scanId bukan milik website ini
  readonly tick: Signal<number>;               // naik setiap kali halaman perlu memuat ulang
  open(websiteId: number): void;
  selectScan(id: number): void;
  refresh(): void;
}
interface PerScan<T> { readonly data: Signal<T | null>; readonly failed: Signal<boolean>; refresh(): void }
function perScan<T>(load: (scanId: number) => Observable<T>): PerScan<T>; // dipanggil di konteks injeksi
```

- `perScan`: scan berganti → `data` langsung `null` dan jawaban lama dibuang (`switchMap`); `tick` naik → dimuat ulang tanpa mengosongkan; gagal saat sudah ada data → data tetap.
- Pewaktu `WebsiteStore`: 4 detik selama ada scan aktif atau `offline`; berhenti bila tidak ada; dilewati saat tab tersembunyi; semua permintaannya `QUIET`.
- Rute: `website/:wid` → `WebsiteShell`, dengan anak `''` (`Landing`), `riwayat`, `atur`, dan `scan/:sid` (`ScanView`) yang beranak `ringkasan | progres | temuan | browser | lalu-lintas | persetujuan`.
- `goal-templates.ts`: enam jenis dari `pages/tasks/tasks.ts`; `id` tetap; nama, ringkasan, judul, dan tujuan ada di kedua kamus; `icon: IconName`.
- `<app-start-scan [website] (closed)>`.

Perilaku:
- Breadcrumb: `Beranda › <nama> › Scan #3 ▾`. Memilih scan lain mempertahankan halaman yang sedang dibuka.
- Sidebar: Ringkasan, Progres, Temuan (jumlah), Browser, Lalu lintas, Persetujuan (jumlah menunggu), Riwayat scan, Atur website. Sebelum ada scan, hanya Riwayat scan dan Atur website. Di layar sempit menjadi baris yang bisa digeser.
- `Landing`: tanpa scan → ilustrasi, "Belum ada hasil scan", tombol **Mulai Scan**; ada scan → pindah ke `landingPage` scan terbaru dengan `replaceUrl`.
- Mulai Scan: enam jenis, awal "Web OWASP Top 10". Opsi lanjutan: nama, tujuan, catatan, "Kunci lingkup pengujian" (aktif), "Setujui otomatis perintah di dalam lingkup (Turbo)", "Gilir beberapa AI". Tujuan yang diubah dikirim dengan `scan_type: 'custom'`, supaya tidak dibandingkan dengan jenis bawaan di tahap 3.
- **Scan ulang** nonaktif selama website punya scan aktif. Website tanpa alamat menampilkan "Isi alamat website dulu" ke Atur website.
- Ringkasan: status, waktu mulai, jenis dan tujuan, jumlah temuan per tingkat, sumber kode, tombol Scan ulang.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// perScan: minta scan 1, pindah ke 2, jawaban 2 lalu jawaban 1 → data milik 2; tepat setelah pindah data() === null
// perScan: data ada, tick naik, permintaan gagal → data tetap, failed() false
// store: '/website/1/scan/3' dengan scans [1] → scan() null; ScanView: 'Scan ini tidak ada di website ini'
// store: website 404 atau alamat '/website/abc' → state 'tidak-ada'; pemuatan berkala gagal → offline true, website tetap; pulih → offline false
// store: aktif → getWebsite dipanggil lagi setelah 4 detik; semua selesai → tidak lagi; destroy → tidak lagi
// shell: 'Koneksi ke HUNTR terputus' tampil saat offline
// landing: selesai → '/website/1/scan/9/temuan'; berjalan → '…/progres'; tanpa scan → 'Belum ada hasil scan'
// pemilih scan: di '/website/2/scan/3/browser' memilih #2 → '/website/2/scan/2/browser'
// start-scan: klik dua kali → createWebsiteScan sekali, scan_type 'web-owasp'; tujuan diubah → 'custom'
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false`.
- [ ] **Step 3: Implementasikan.** Rute memakai `paramsInheritanceStrategy: 'always'`.
- [ ] **Step 4: Pastikan lulus** — tes dan `npm run build` lulus.
- [ ] **Step 5: Commit** — `feat(ui): website pages with breadcrumb, sidebar and scan start`

### Task 8: Progres

**Files:**
- Create: `pages/website/progress.{ts,html}`, `pages/website/progress.spec.ts`
- Modify: `core/scan-status.ts`, `app.routes.ts`

**Interfaces — Produces:** `scanStages(scan: TaskRecord): { label: string; state: 'selesai' | 'jalan' | 'dijeda' | 'menunggu' }[]` untuk Menyusun tujuan (`total_goals > 0`), Memetakan halaman (`assets_count > 0`), Menguji (status `achieved`), dan Memverifikasi temuan (selesai bila `verification_status` bukan `pending`/`running`). Tahap pertama yang belum selesai bernilai `jalan` bila scan aktif, `dijeda` bila dijeda.

Isi halaman (antrean perbaikan menyusul di tahap 3): persentase dan tahap; **Jeda** atau **Lanjutkan**; "AI sedang mengerjakan" (tugas `running`); aktivitas terbaru dengan pilihan rincian; **Petunjuk untuk AI**; "Peta pengujian" yang terlipat, berisi tujuan, tugas, fakta, dan temuan.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// scanStages: belum ada tujuan + running → ['jalan','menunggu','menunggu','menunggu']
//   achieved + 'running' → ['selesai','selesai','selesai','jalan']; achieved + 'done' → semua 'selesai'
//   paused dengan tujuan dan aset → ['selesai','selesai','dijeda','menunggu']
// berjalan → 'Jeda' memanggil pauseTask; dijeda → 'Lanjutkan' memanggil startTask; keduanya lalu refresh
// aktivitas terbaru tampil paling atas; petunjuk kosong tidak dikirim; setelah terkirim kolom kosong
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → tes baru gagal karena halamannya belum ada.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false` dan `npm run build` → lulus.
- [ ] **Step 5: Commit** — `feat(ui): scan progress page`

### Task 9: Temuan dan kartu dua kolom

**Files:**
- Create: `core/diff-pairs.ts`, `core/patch-jobs.ts`, `pages/website/{findings,finding-card,diff-view}.ts` (dengan `.html`/`.css` bila perlu), beserta `*.spec.ts`
- Modify: `app.routes.ts`, `api/huntr-api.ts` (`FindingRecord.verifications?`)

**Interfaces — Produces:**
- `toPairs(lines: DiffLine[]): { left: DiffLine | null; right: DiffLine | null }[]` (dipindah dari `findings.ts` lama)
- `<app-diff-view [patch]>`: kiri kode bermasalah (merah), kanan kode perbaikan (hijau), dengan nomor baris. Dua panel terpisah yang masing-masing bisa digeser; di bawah 900px bertumpuk dan baris pengisi disembunyikan. Tanpa `diff_lines`, tampil `unified_diff`.
- `PatchJobs` (root): `start(findingId: number): void`, `busy(findingId: number): boolean`, `error(findingId: number): string`, `finished: Signal<number>`. Pembuatan patch bisa memakan beberapa menit, jadi statusnya bertahan saat berpindah halaman. Tahap 3 menggantinya dengan antrean di server.
- `<app-finding-card [finding] [codeSource] [websiteId] (changed)>`

Kartu: tingkat, nama, status; penjelasan, dampak, bukti (terlipat bila lebih dari 12 baris), hasil verifikasi per akun; lalu perbaikan.

| Keadaan | Yang tampil |
|---|---|
| Sumber kode belum diatur | "Sumber kode belum diatur" dan tautan Atur website |
| Belum ada patch | **Siapkan perbaikan** |
| Sedang dibuat | "Mencari kode penyebab…" |
| Gagal | Sebab dari server dan **Coba lagi** |
| `proposed`, `rolled_back` | Diff, **Konfirmasi & Terapkan**; `proposed` juga **Tolak** |
| `applied`, `verified_fixed` | Diff, **Uji ulang**, **Batalkan perbaikan**, dan "Jalankan ulang aplikasi Anda bila perlu, lalu Scan ulang." |
| `rejected` | "Usulan ditolak. Kode Anda tidak diubah." dan **Siapkan perbaikan** |

**Konfirmasi & Terapkan** langsung bekerja tanpa dialog kedua; tombol itulah konfirmasinya. Patch terbaru yang tampil; yang lama di "Usulan sebelumnya". Menu kartu: Bukan celah, Abaikan, Sudah diperbaiki, Buka lagi. Halaman: urut dari tingkat tertinggi, saringan Semua/Keamanan/Fungsional, temuan yang ditandai bukan celah atau diabaikan disembunyikan di balik "Tampilkan yang diabaikan (n)", dan **Unduh laporan** (Markdown, CSV, JSON).

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// toPairs: [ctx, del a, del b, ins c, ctx] → 4 pasang; pasang ketiga { left: b, right: null }
// diff-view: server.js 2 baris hapus + 1 tambah → kolom kiri 2 baris merah, kanan 1 baris hijau, nomor baris benar
// konfirmasi: satu klik → applyPatch sekali, ConfirmService.ask tidak dipanggil; tombol nonaktif sampai dijawab
// applyPatch gagal "…perlu dibuat ulang" → pesan tampil di kartu, bukan 'Diterapkan'
// Tolak → rejectPatch, lalu 'Usulan ditolak. Kode Anda tidak diubah.'
// PatchJobs: start(5), kartu dihancurkan dan dibuat lagi → tetap 'Mencari kode penyebab…'; selesai → diff tampil
// tanpa sumber kode → tidak ada 'Siapkan perbaikan'; ada tautan '/website/2/atur'
// urutan: Low, Critical, High → Critical, High, Low
// kosong + aktif → 'Belum ada temuan. Scan masih berjalan.'
// kosong + selesai → 'Tidak ada temuan di scan ini.' dan 'Ini bukan jaminan website bebas celah.'
// listFindings selalu dipanggil dengan id scan yang dipilih
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → tes baru gagal karena halamannya belum ada.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false` dan `npm run build` → lulus.
- [ ] **Step 5: Commit** — `feat(ui): findings with two-column fixes and one-click confirm`

### Task 10: Browser, Lalu lintas, Persetujuan

**Files:**
- Create: `pages/website/{browser,traffic,approvals}.{ts,html}`, beserta `*.spec.ts`
- Modify: `app.routes.ts`, `api/huntr-api.ts`

**Interfaces — Produces:** `HuntrApi.searchTraffic(q: { task_id?: number; host?: string; q?: string })`, `HuntrApi.listPendingApprovals(q: { task_id?: number; all?: boolean })`; pemanggil lama disesuaikan.

Fungsi dipindahkan dari `tasks.ts` (browser) dan `findings.ts` (lalu lintas, persetujuan) tanpa mengurangi kemampuan: buka alamat, klik/gulir/ketik di gambar, ambil alih, jendela Chrome asli; cari dan kirim ulang rekaman; izinkan dan tolak. Persetujuan memisahkan yang menunggu dari riwayatnya. Aturan persetujuan pindah ke Pengaturan (Task 12).

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// browser: klik di tengah gambar 640×400 → browserInteract(3, { kind: 'click', x: 640, y: 400 })
// browser: aksi untuk scan 3 dijawab setelah pindah ke scan 2 → gambar scan 3 tidak tampil
// browser: gambar dimuat ulang tiap 1,8 detik hanya saat sesi aktif; berhenti saat halaman ditutup
// lalu lintas: searchTraffic selalu membawa task_id; pindah scan → rincian yang terbuka tertutup
// persetujuan: listPendingApprovals({ task_id: 3, all: true }); 'Izinkan' → decideApproval(id, true) lalu store.refresh()
// persetujuan: yang sudah diputus tidak punya tombol
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → tes baru gagal karena halamannya belum ada.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false` dan `npm run build` → lulus.
- [ ] **Step 5: Commit** — `feat(ui): browser, traffic and approvals per scan`

### Task 11: Riwayat scan dan Atur website

**Files:**
- Create: `pages/website/{history,website-settings,access-check}.{ts,html}`, beserta `*.spec.ts`
- Modify: `app.routes.ts`

**Interfaces — Consumes:** `CodeSourceForm`, `AccountFields` (Task 6), `ConfirmService` (Task 4), `applied_patches` (Task 1).

- Riwayat: nomor, jenis, waktu, status, jumlah temuan; **Buka**, **Jeda**/**Lanjutkan**, **Hapus**. Bila `applied_patches > 0`, dialog hapus memuat: "Scan ini punya 2 perbaikan yang sudah diterapkan. Kode Anda tidak berubah, tetapi tombol Batalkan perbaikan ikut hilang. File .huntr.bak tetap ada."
- Atur website: **Website** (nama, alamat, alamat tambahan, Ambil ulang gambar), **Sumber kode**, **Akun uji** (daftar, tambah, hapus, dan "Uji beda hak akses"), **Hapus website** (menyebut jumlah scan yang ikut terhapus dan bahwa file proyek tidak disentuh).
- Menyimpan sumber kode: Folder lokal → simpan folder, SSH tersimpan dibiarkan. SSH → simpan SSH, *lalu* hapus folder lokal, karena folder lokal selalu diutamakan. Nanti saja → hapus keduanya setelah konfirmasi.
- "Uji beda hak akses" memakai scan yang sedang dipilih; tanpa scan tampil "Jalankan scan sekali dulu." Keterangannya menyebut bahwa hanya akun dengan header atau cookie login yang ikut diuji. Baris tamu dikenali tanpa membedakan huruf besar, karena server mengirim `Guest (Unauthenticated)` dan tampilan lama tidak pernah menandainya.

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// hapus scan dengan applied_patches 2 → pesan memuat '2 perbaikan'; 0 → tidak memuat '.huntr.bak'
// batal di dialog → deleteTask tidak dipanggil
// hapus scan yang sedang dipilih → scan terbaru lain terpilih; scan terakhir → Landing 'Belum ada hasil scan'
// SSH: saveWebsiteSsh gagal → deleteWebsiteLocalCode tidak dipanggil
// SSH tersimpan + kolom sandi kosong → checkCodeSource membawa website_id
// alamat kembar → pesan 409 dan tautan ke website itu
// hapus website → setelah berhasil pindah ke '/'
// uji hak akses: 'Guest (Unauthenticated)' status 200 → ditandai 'Bisa dibuka tanpa login'
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → tes baru gagal karena halamannya belum ada.
- [ ] **Step 3: Implementasikan.**
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false` dan `npm run build` → lulus.
- [ ] **Step 5: Commit** — `feat(ui): scan history and website settings`

### Task 12: Pengaturan, pembersihan, dan uji nyata

**Files:**
- Modify: `pages/settings/settings.{ts,html}`, `app.routes.ts`, `api/huntr-api.ts`, `src/index.html`, `src/styles.css`, `README.md`, `screenshots/*`
- Create: `pages/settings/approval-rules.{ts,html}`, beserta spec
- Delete: `pages/{dashboard,tasks,findings,approvals,traffic,wire-lab}/`

- Rute `/pengaturan` dengan `?tab=ai|bahasa|kecepatan|aturan|panduan|lab`; awal `ai`. Breadcrumb `Beranda › Pengaturan`.
- Tab **Bahasa / Language** (nama tab sama di kedua bahasa agar mudah ditemukan): pilihan Bahasa Indonesia dan English, dengan keterangan bahwa pilihan ini berlaku untuk tampilan, pesan, laporan, dan teks AI berikutnya, sedangkan temuan yang sudah ada tetap dalam bahasa saat dibuat.
- Alamat lama dialihkan: `tasks`, `findings`, `traffic`, `approvals` → `/`; `settings` → `/pengaturan`; `wire-lab` → `/pengaturan?tab=lab`.
- Metode `HuntrApi` per scan yang tidak dipakai lagi dihapus (`createTask`, `updateTask`, `updateTaskFlags`, SSH, folder, akun, dan sumber kode per scan).
- `index.html`: `lang="id"`, judul awal "HUNTR — Uji Keamanan Website".

- [ ] **Step 1: Tulis tes yang gagal**

```ts
// '/pengaturan?tab=aturan' → aturan tampil; tambah aturan → createInterceptRule lalu daftar dimuat ulang
// '/settings' → '/pengaturan'; '/findings' → '/'
// tab bahasa: pilih English → PUT en, judul tab lain menjadi bahasa Inggris tanpa memuat ulang; gagal → pilihan kembali
```

- [ ] **Step 2: Pastikan gagal** — `npx ng test --watch=false` → ketiga tes baru gagal.
- [ ] **Step 3: Implementasikan dan hapus halaman lama.**
- [ ] **Step 4: Pastikan lulus** — `npx ng test --watch=false`, `npm run build`, `cargo test` → lulus. Pencarian emoji di `web/src` (`[\x{1F300}-\x{1FAFF}\x{2600}-\x{27BF}]`) → tidak ada hasil.
- [ ] **Step 5: Commit** — `feat(ui): settings page and removal of the old screens`
- [ ] **Step 6: Coba pada salinan** (salin database, kunci, dan `sample/` seperti tahap 1; `HUNTR_ADDR=127.0.0.1:8797`, `HUNTR_PROXY_ADDR=127.0.0.1:8798` setelah memastikan port itu kosong). Buka di browser dan bandingkan dengan harapan:
  - Beranda: dua website; `:3000` menampilkan 4 temuan terbuka. Tambah SP-Lapor `http://127.0.0.1:3030` dengan folder salinan → gambarnya muncul tanpa memuat ulang halaman.
  - Website itu belum punya scan → halaman kosong. Mulai Scan → pindah ke Progres dan aktivitas bertambah. Bila kuota LLM habis, cukup sampai scan tercatat dan sebabnya terlihat.
  - Temuan scan #3: masukkan satu patch `proposed` ke salinan database, Konfirmasi → berkas salinan berubah; Batalkan → kembali sama persis.
  - `/website/1/scan/3/temuan` → "Scan ini tidak ada di website ini". Muat ulang halaman di alamat dalam → tetap terbuka.
  - Hentikan server salinan saat halaman terbuka → "Koneksi ke HUNTR terputus"; nyalakan lagi → pulih.
  - Bahasa: teks setiap halaman diambil dalam kedua bahasa lalu dibandingkan; baris yang sama persis hanya boleh nama, alamat, angka, atau isi temuan. Ganti ke English, unduh laporan → berbahasa Inggris; panduan uji berbahasa Inggris.
  - Setiap halaman diperiksa di tema terang dan gelap, lebar 1280 dan 375, tanpa error konsol.
  - Ambil gambar README baru dari sini, lalu hapus semua salinan.
- [ ] **Step 7: Commit** — `docs: new screenshots and UI description`
- [ ] **Step 8: Pasang di HUNTR asli.** Pastikan tidak ada scan aktif, hentikan daemon dan sidecar yang dijalankannya, `cargo build --release`, jalankan lagi. Harapan: 2 website, 3 scan, 5 temuan seperti sebelumnya; Beranda terbuka tanpa error konsol.

---

## Setelah semua task

Review seluruh branch oleh pembaca segar memakai dokumen desain dan bagian Review Focus, perbaiki temuan penting dengan TDD, push, lalu tulis rencana tahap 3 (perbaikan otomatis dan scan ulang).
