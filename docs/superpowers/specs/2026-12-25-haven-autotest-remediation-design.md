# Rancangan: HAVEN — Output Bahasa Indonesia, Remediasi Standalone, Bug Fungsional & Peta-Uji Otomatis

**Tanggal:** 2026-12-25
**Status:** Rancangan (menunggu persetujuan sebelum perencanaan & implementasi)
**Pemilik:** hudanova014
**Bahasa dokumen:** Bahasa Indonesia (dokumen untuk pemilik proyek)

---

## 1. Maksud & alasan (why)

HAVEN sudah bisa memindai target web, menemukan kerentanan, memverifikasi lewat
browser ber-login, dan **membuat patch kode red/green via SSH**. Namun dari uji
nyata atas target contoh (SP-Lapor) muncul 4 kebutuhan dari pemilik:

1. **Coverage dangkal** — hanya sebagian kecil celah ditemukan.
2. **Output berbahasa Inggris** — ingin **Bahasa Indonesia teknis untuk programmer**.
3. **Halaman "Hasil & Perbaikan" terlalu "confirm-centric"** — programmer bingung.
   Diinginkan: temuan **menjelaskan** (di mana, dampak, perbaikan), dan patch
   bisa diterapkan **ke folder kode lokal** (standalone) maupun SSH, dengan diff
   merah/hijau yang **tetap sebatas rencana sampai programmer meng-approve**.
4. **Pengujian otomatis ala Claude Code** — HAVEN **menyusun sendiri** peta uji
   blackbox (keamanan **dan** fungsionalitas), lalu **menjalankannya sendiri**
   di browser memakai kredensial yang sudah dimasukkan.

Tujuan akhirnya: HAVEN berguna bukan cuma untuk pentester, tapi juga untuk
**programmer standalone** yang baru selesai membuat program — membuka folder
proyeknya, dibedah, diuji sendiri, dan diberi usulan perbaikan siap-approve.

## 2. Kondisi sekarang (temuan telusur kode)

- **Prompt agen** (`src/agent/prompts.rs`) seluruhnya Bahasa Inggris → temuan
  berbahasa Inggris.
- **Remediasi** (`src/agent/remediation.rs`) **sudah ada**: via SSH/SFTP mencari +
  membaca file, membuat patch `search_block`→`replace_block`, membangun unified
  diff, menyimpan `FindingPatchRecord`. Prompt remediasi **sudah** minta
  `root_cause` Bahasa Indonesia.
- **UI Findings** (`web/src/app/pages/findings/findings.html`) **sudah** punya:
  diff red/green ala GitLab (unified + split), tombol Buat Patch (SSH),
  Accept & Apply, Retest, Rollback, Copy Diff, serta badge/field dampak.
  Tombol **"✓ Confirm"** (set status temuan) tampil menonjol → sumber kebingungan.
- **Verifikasi browser ber-login** (`VERIFY_PROMPT`, modul skill 11) **sudah ada**,
  memakai kredensial task — tetapi **hanya memverifikasi ulang** temuan, belum
  **memburu** celah baru, dan kemarin tak terjangkau karena scan mandek.
- **Kenapa coverage dangkal:** (a) planner **goal-driven** — begitu satu goal
  "terbukti" oleh satu temuan, ia `prove_goal` dan pindah, bukan mengenumerasi
  semua instance; (b) **rate-limit free-tier** memotong ronde; (c) scan **mandek
  sebelum** tahap terautentikasi yang justru menangkap IDOR/mass-assign/SSTI-bio.
- **Daemon lokal** (`haven.exe`) punya akses disk penuh → remediasi folder lokal
  **tak butuh desktop app**; UI web cukup diberi input/pemilih path yang dilayani
  daemon.

## 3. Tujuan / Non-tujuan / Anti-tujuan

**Tujuan**
- Semua output agen yang dibaca manusia dalam Bahasa Indonesia teknis.
- Kartu temuan menjelaskan dulu (lokasi, dampak, perbaikan); "Confirm" sekunder.
- Remediasi bisa mentarget **folder lokal** (standalone) selain SSH.
- Jenis temuan baru **"Bug Fungsional"** dengan diff merah/hijau approve-gated.
- HAVEN menyusun & menjalankan **peta uji otomatis** (keamanan + fungsional)
  per-role memakai kredensial yang ada.

**Non-tujuan (untuk sekarang)**
- Versi desktop (Tauri/Electron). Ditunda; web + daemon sudah cukup.
- Auto-apply patch tanpa persetujuan. **Selalu** tunggu approve programmer.
- Mengubah taksonomi kerentanan (OWASP) — nama kelas standar tetap.

**Anti-tujuan (tanda kegagalan walau "jalan")**
- Patch diterapkan ke kode tanpa klik approve.
- HAVEN keluar scope / menyentuh folder di luar root yang dipilih.
- Temuan "dikonfirmasi" tanpa penjelasan yang bisa dipahami programmer awam.

## 4. Batasan (constraints)

- **Human-in-the-loop mutlak** untuk penerapan patch (lokal maupun SSH).
- **Confinement path**: operasi file lokal dikurung ke root folder terpilih.
- **Fase 4 bergantung throughput LLM**: free-tier yang ke-429 membuat pengujian
  panjang tersendat; butuh provider tak ter-rate-limit atau Gemini yang beres.
- Localhost-only untuk daemon; kredensial target diperlakukan sebagai milik operator.

## 5. Pendekatan terpilih: 4 fase berurutan, tiap fase berdiri sendiri

Dipilih karena lingkup mencakup beberapa subsistem independen; tiap fase
menghasilkan perangkat lunak yang langsung bisa dipakai & diuji. Urutan disetujui
pemilik: **1 → 2 → 3 → 4**, tetap **web**.

### Fase 1 — Bahasa Indonesia + rombak kartu temuan (kecil, cepat terasa)
**A. Bahasa.** Tambah direktif ke prompt (`WORKER_PROMPT`, `VERIFY_PROMPT`,
`PLANNER_PROMPT`, `GOALS_PROMPT`, `PENTEST_SOLO_PROMPT`): semua teks yang dibaca
manusia — `name`, `summary`, narasi `poc`, `measured_impact`, `remediation`,
deskripsi fact/intent — ditulis **Bahasa Indonesia teknis (register programmer)**;
kode/payload/HTTP tetap verbatim; nama kelas standar (SQL Injection, XSS, nama
header) dibiarkan. `vuln_class` tetap kanonik (OWASP). *Tanpa* perubahan skema DB.

**B. Kartu temuan** (`web/src/app/pages/findings/findings.html|ts` + css). Susun ulang:
- Kepala: badge severity + nama + kelas.
- **📍 Di mana** (endpoint/parameter/file), **💥 Dampak** (`measured_impact`),
  **🔁 Bukti/PoC** (dapat dilipat), **🛠️ Perbaikan disarankan** (`remediation`).
- Aksi utama: **"🔧 Analisis Kode & Buat Patch"**.
- Kontrol status (dulu tombol hijau "✓ Confirm") → dipindah ke baris sekunder/
  pemilih status kecil berlabel jelas (mis. "Tandai status: baru/ditinjau/ditutup"),
  tidak lagi menonjol.

### Fase 2 — Remediasi folder lokal (berdampingan dengan SSH)
- Abstraksi **"sumber kode"** dengan dua implementasi: **SSH/SFTP (ada)** dan
  **Filesystem lokal (baru)**. Tool remediasi (`remote_search_code`,
  `remote_read_file`, apply/rollback) dialihkan sesuai konfigurasi task.
- Konfigurasi task: tambah opsi **"path kode lokal"** di samping konfigurasi SSH.
- UI: input path + **API daemon untuk menelusuri/memvalidasi direktori** (pemilih
  folder dalam web). Apply menulis file + simpan cadangan untuk rollback.
- Keamanan: kurung semua operasi ke root terpilih.

### Fase 3 — Jenis temuan "Bug Fungsional"
- Perluas model temuan dengan penanda **tipe** (keamanan | fungsional). Bug
  fungsional memuat: nama, langkah reproduksi, **perilaku diharapkan vs aktual**,
  prioritas, perbaikan disarankan.
- **Pakai ulang** infra patch (buat/diff/apply) — tetap **approve-gated**.
- UI: tab/filter memisah **Kerentanan** vs **Bug Fungsional**; pola kartu sama.

### Fase 4 — Penyusun + pelari peta-uji otomatis (besar)
- Agen/tahap baru: dari target + kredensial + aset ter-discover, HAVEN **menyusun
  peta uji**: (a) alur **fungsional** per-role dengan perilaku diharapkan yang ia
  simpulkan sendiri; (b) kasus **keamanan** 11 modul di bawah tiap identitas login.
- **Menjalankan sendiri** via browser + HTTP, mencatat lulus/gagal + bukti,
  memunculkan temuan **Kerentanan** dan **Bug Fungsional**.
- Mengangkat coverage (poin 1) karena enumerasi di bawah autentikasi; menjawab
  "HAVEN menguji sendiri" (poin 4). **Rancangan rinci dibuat saat fase ini tiba.**

## 6. Yang diserahkan ke pembangun (keputusan kecil)
- Pelabelan ulang status temuan (Fase 1B) — kata persisnya.
- Apakah `vuln_class` ditampilkan dengan label Indonesia di UI (kanonik tetap EN).
- Bentuk pemilih folder (ketik path vs pohon direktori) di Fase 2.
- Nama kolom/tipe untuk penanda "fungsional" di Fase 3.

## 7. Urutan eksekusi (setelah rancangan disetujui)
Per fase: `writing-plans` → rencana per-tugas → implementasi TDD → review.
Mulai dari **Fase 1**. Fase berikutnya dirancang-rinci saat tiba gilirannya.
