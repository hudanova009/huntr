<div align="center">

<img src="assets/huntr-logo.png" alt="HUNTR" width="160" height="160" />

# HUNTR

**Uji penetrasi otonom yang selalu menyimpan buktinya.**

*<strong>H</strong>udanova <strong>U</strong>nified <strong>N</strong>etwork <strong>T</strong>esting &amp; <strong>R</strong>emediation*

Keamanan ofensif multi-agen, self-hosted — ditulis dengan Rust. Perencana (planner) memecah sebuah tujuan menjadi intent, worker menjalankan tool HTTP dan browser sungguhan, dan setiap temuan ditautkan ke request dan response yang membuktikannya.

[![Release](https://img.shields.io/badge/release-v0.1.1-6C4BF5)](https://github.com/hudanova009/huntr/releases)
[![License](https://img.shields.io/badge/license-AGPL--3.0-6C4BF5)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-6C4BF5?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Angular](https://img.shields.io/badge/Angular-22-6C4BF5?logo=angular&logoColor=white)](https://angular.dev/)
[![SQLite](https://img.shields.io/badge/SQLite-WAL-6C4BF5?logo=sqlite&logoColor=white)](https://www.sqlite.org/)
[![Playwright](https://img.shields.io/badge/Playwright-sidecar-6C4BF5?logo=playwright&logoColor=white)](https://playwright.dev/)

[English](README.md) · **Bahasa Indonesia**

[Mulai cepat](#mulai-cepat) · [Tangkapan layar](#tangkapan-layar) · [Cara kerja](#cara-kerja) · [Fitur](#fitur) · [Instalasi](#instalasi) · [Konfigurasi](#konfigurasi) · [Keamanan](#keamanan--penafian)

</div>

---

HUNTR adalah platform uji penetrasi berbasis LLM yang self-hosted. Ini **bukan sekadar pembungkus chat di atas sebuah scanner**. Perencana memecah tujuan yang diizinkan menjadi intent; worker otonom menjalankan tool sungguhan — raw HTTP, recording proxy, dan browser Playwright langsung — terhadap target yang Anda miliki; lalu tahap verifikasi yang wajib membuka kembali setiap temuan, masuk ulang sebagai tiap akun uji, sebelum temuan itu sampai ke laporan.

- **Menjelajah, bukan sekadar mengobrol.** Worker mengendalikan browser dan HTTP sungguhan, memanen aset dan endpoint, lalu menelusuri attack surface yang ditemukan.
- **Dua graf, satu jejak audit.** *Asset graph* berisi apa yang ada dan *exploration graph* berisi apa yang sudah dicoba — sehingga cakupan dan bukti tak pernah menebak-nebak.
- **Temuan disertai bukti.** Tiap temuan ditautkan ke request/response tertangkap yang mereproduksinya. Tanpa bukti, bukan temuan.
- **Verifikasi itu wajib.** Setelah scan, agen masuk ulang sebagai tiap akun uji dan memeriksa kembali tiap temuan; yang tak bisa dibuktikan ditandai, bukan dikirim.
- **Netral-model dan tahan banting.** Kolam multi-LLM berotasi antar Groq, Gemini, OpenRouter, atau Ollama lokal dengan circuit breaker, jadi satu penyedia tumbang tak menghentikan scan.

---

## Tangkapan layar

|  |  |
| :---: | :---: |
| **Website Anda, dengan dua scan berjalan** | **Mulai scan** |
| ![Website Anda](screenshots/id/home.jpg) | ![Mulai scan](screenshots/id/start-scan.jpg) |
| **Progres langsung dengan bahasa sederhana** | **Perbaikan berdampingan, diterapkan hanya setelah dikonfirmasi** |
| ![Progres](screenshots/id/progress.jpg) | ![Perbaikan](screenshots/id/finding-fix.jpg) |

<details>
<summary>Tangkapan layar lain (layanan AI, panduan uji)</summary>

|  |  |
| :---: | :---: |
| **Layanan AI bebas pilih model** | **11 panduan uji OWASP WSTG, bisa dinonaktifkan** |
| ![Layanan AI](screenshots/id/ai-services.jpg) | ![Panduan uji](screenshots/id/playbooks.jpg) |

</details>

---

## Mulai cepat

Build satu binary Rust dan UI Angular, lalu jalankan daemon-nya:

```bash
# 1. Build UI operator Angular
cd web && npm install && npm run build && cd ..

# 2. Build binary rilis (SQLite sudah menyatu)
cargo build --release

# 3. Pasang dependensi browser sidecar (memakai Chrome/Edge sistem Anda)
cd browser-agent && npm install && cd ..

# 4. Buat config awal, lalu jalankan
./target/release/huntr init-config
./target/release/huntr serve
```

Buka **http://127.0.0.1:8787**, tambahkan layanan AI di **Pengaturan → Layanan AI** (key gratis Groq atau Gemini sudah cukup), lalu tambahkan website Anda dan mulai scan pertamanya. Bahasa diganti di **Pengaturan → Bahasa / Language**.

> **Izin dulu.** Arahkan HUNTR hanya ke sistem yang Anda miliki atau yang secara eksplisit Anda diizinkan untuk menguji. Lihat [Keamanan & penafian](#keamanan--penafian).

---

## Cara kerja

### Arsitektur dua-graf: asset graph + exploration graph

HUNTR menyimpan dua graf terpisah agar *apa yang ada* dan *apa yang sudah dicoba* tak pernah bercampur. Perencana membaca keduanya untuk menentukan intent berikutnya, dan laporan dibangun dari edge terverifikasi pada exploration graph.

```mermaid
flowchart LR
    G[Tujuan + scope yang diizinkan] --> P[Planner]
    P -->|intent| W[Worker]
    W -->|raw HTTP · proxy · Playwright| T[(Target)]
    W --> AG[Asset graph<br/>endpoint · parameter · akun]
    W --> EG[Exploration graph<br/>percobaan · bukti]
    AG --> P
    EG --> P
    EG --> V[Tahap verifikasi]
    V -->|login ulang per akun,<br/>buka ulang tiap temuan| R[Laporan MD · CSV · JSON]
```

### Loop mesin

```mermaid
sequenceDiagram
    participant Planner
    participant Worker
    participant Interceptor
    participant Target
    participant DB as SQLite (WAL)
    Planner->>Worker: kirim intent
    Worker->>Interceptor: aksi yang diajukan (panggilan tool)
    Interceptor-->>Worker: izinkan / tanya / tolak (scope + budget)
    Worker->>Target: raw_http / browser_navigate / bash_exec
    Target-->>Worker: response (ditangkap sebagai bukti)
    Worker->>DB: simpan fakta, aset, temuan
    Worker-->>Planner: hasil → intent berikutnya
```

### Tahan lama secara bawaan

Status tersimpan di **database SQLite mode WAL** tertanam — task, graf ganda, trafik tertangkap, brankas kredensial, dan temuan. Jika daemon restart di tengah scan, task yang berjalan dan verifikasi yang terputus akan **auto-resume** saat boot.

---

## Fitur

### Bukti, bukan log obrolan

- **Satu website, banyak scan.** Setiap website menyimpan scan, temuan, lalu lintas, akun uji, dan folder kodenya sendiri; scan ulang kapan saja dan pindah di antara hasilnya.
- **Dua scan sekaligus.** *Scan aktif* di bagian atas setiap halaman menunjukkan apa yang sedang berjalan dan sudah sampai mana, dan satu klik memindahkan Anda di antaranya. Batasnya bisa diubah di **Pengaturan → Kecepatan**; scan yang tidak muat ditolak beserta alasannya.
- **Temuan terikat trafik.** Tiap temuan merujuk request dan response persis yang ditangkap recording proxy atau tool raw-HTTP.
- **Browser langsung, terekam.** Sidecar Playwright mengendalikan Chrome/Edge sungguhan; operator bisa menonton langsung, mengambil alih sesi, atau membiarkan agen berjalan.
- **Laporan tiga format.** Ekspor scan apa pun sebagai Markdown, CSV, atau JSON — langsung dari UI atau `huntr report`.

### Kendali tanpa memperlambat

- **Scope lock.** Worker hanya boleh menyentuh host dan port di dalam scope yang diizinkan; selebihnya ditolak di interceptor.
- **Perintah shell perlu perhatian khusus.** Perintah yang menyebut port milik HUNTR sendiri ditolak dan yang menyebut host di luar scope menunggu persetujuan Anda, tetapi shell-nya berjalan dengan hak pengguna Anda dan bisa menyembunyikan alamat. Untuk perlindungan terkuat, tambahkan aturan *tanya* untuk `bash_exec` dan biarkan Turbo mati, karena Turbo menyetujui sendiri aturan *tanya*.
- **Persetujuan + Turbo.** Aksi berisiko berhenti untuk persetujuan secara bawaan; Turbo menyetujui otomatis aturan *tanya* yang dalam scope, sementara aturan *tolak* tetap memblokir.
- **Budget + circuit breaker.** Budget per-task dan circuit breaker multi-LLM menjaga sebuah run agar tak membengkak biaya atau macet pada penyedia yang mati.

### Dari temuan ke perbaikan

- **Perbaikan disiapkan sendiri.** Atur folder kode atau server SSH, lalu HUNTR mencari kode penyebab setiap temuan selagi scan masih berjalan. Satu perbaikan bisa menutup beberapa temuan yang sebabnya sama.
- **Hanya Anda yang mengubah kode.** Setiap perbaikan tampil sebagai diff merah/hijau berdampingan. Tidak ada yang ditulis sebelum Anda konfirmasi, satu klik membatalkannya, dan usulan yang tidak cocok lagi dengan filenya disiapkan ulang.
- **"Sudah tertutup" harus terbukti.** *Uji ulang* mengulang serangannya pada aplikasi yang berjalan, lalu HUNTR mencocokkan permintaan yang benar-benar dikirim dengan buktinya. Perbaikan baru dianggap terbukti bila serangan itu dikirim dan gagal, dan halamannya tetap berfungsi; aplikasi yang mati atau menjawab error, atau bukti tanpa alamat, menghasilkan "Tidak pasti".
- **Scan yang bisa dibandingkan.** Scan ulang lalu lihat mana yang baru, masih ada, dan tidak muncul lagi, di layar maupun di laporan. Yang sudah Anda tandai "Bukan celah" tetap begitu bila temuannya pasti sama, dan kartunya menyebut di scan mana Anda memutuskannya.
- **Scan yang benar-benar selesai.** Scan berhenti saat semua tujuan terbukti, saat tidak ada lagi yang bisa diuji, saat batas pemakaian AI habis, atau saat Anda menyelesaikannya, dan sebabnya ditampilkan.

### Aset dan cakupan

- **Asset graph.** Endpoint, parameter, teknologi, dan akun uji yang ditemukan, semuanya kelas satu.
- **11 modul skill OWASP WSTG.** Playbook recon, konfigurasi, auth/session, kontrol akses, injection/XSS, file/path, API, dan business-logic — masing-masing bisa diaktif/nonaktifkan.
- **Sadar akun uji.** Agen mengelola kredensial ujinya sendiri dan memakainya kembali untuk tahap verifikasi.

### Platform

- **Satu binary Rust.** API Axum 0.8, UI Angular 22 yang disajikan dari disk, recording proxy, dan browser sidecar — satu daemon.
- **Brankas rahasia terenkripsi.** API key dan kredensial tertangkap disegel dengan **AES-256-GCM**; sesi panel ditandatangani JWT.
- **Bahasa Indonesia dan Inggris.** Satu pengaturan mengganti tampilan, pesan, laporan, panduan uji, serta bahasa yang dipakai AI untuk menulis temuan dan perbaikan.
- **Lab HTTP.** Perakitan raw-HTTP dan harness race-condition / last-byte-sync untuk bug logika.

---

## Instalasi

> **Prasyarat:** toolchain Rust stabil terbaru, Node.js 18+ dan npm, serta Chrome atau Edge terpasang di sistem untuk browser sidecar. Tak perlu database terpisah atau unduhan Chromium — SQLite sudah menyatu dan sidecar memakai browser yang sudah terpasang.

### Satu berkas `.exe` siap pakai (Windows)

**[Unduh `HUNTR.exe` dari rilis terbaru](https://github.com/hudanova009/huntr/releases/latest)**, cocokkan SHA-256-nya dengan yang tertulis di halaman rilis, lalu klik dua kali. Tidak perlu memasang Rust atau Node.js; cukup Chrome atau Edge.

Untuk membuatnya sendiri, jalankan `buat-exe.bat` di PC build; hasilnya ada di `dist\HUNTR.exe`. Panduan penerima (SmartScreen, Smart App Control, antivirus, verifikasi SHA-256, impor data) ada di [`deploy/README-exe.md`](deploy/README-exe.md).

### Build dari sumber

```bash
git clone https://github.com/hudanova009/huntr.git
cd huntr

# UI Angular → web/dist/web/browser
cd web && npm install && npm run build && cd ..

# Daemon Rust → target/release/huntr
cargo build --release

# Dependensi browser sidecar
cd browser-agent && npm install && cd ..
```

### Menjalankan

```bash
./target/release/huntr init-config          # menulis huntr.json
./target/release/huntr serve                # API+UI :8787, proxy :8788, sidecar :8789
```

### CLI

| Perintah | Kegunaan |
| --- | --- |
| `huntr serve` | Menjalankan API, UI operator, recording proxy, dan browser sidecar |
| `huntr init-config` | Membuat `huntr.json` awal |
| `huntr new-task --title … --goal … --domain example.com` | Membuat task otonom dari CLI |
| `huntr add-llm --name … --format … --model …` | Menambah profil penyedia LLM |
| `huntr report --task-id 1 --format md` | Mengekspor laporan task (md · json · csv) |

---

## Konfigurasi

**Port.** Daemon mengikat tiga port loopback secara bawaan: `8787` (panel + API, menyajikan UI Angular), `8788` (recording HTTP proxy), dan `8789` (browser sidecar Playwright). Ganti dua yang pertama dengan `--addr` / `--proxy-addr`, atau matikan proxy dengan `--no-proxy`.

**Penyedia LLM.** Tambahkan penyedia di UI (**Pengaturan → Layanan AI**) atau dari CLI. Format yang didukung: `openai` (kompatibel OpenAI, mis. Groq / OpenRouter), `anthropic`, `openai-responses`, dan `ollama` (lokal, tanpa key). Tambahkan dua profil atau lebih untuk **failover** otomatis — jika satu penyedia error, kolam berotasi ke berikutnya menurut prioritas.

```bash
# Contoh: profil Groq sebagai mesin default
./target/release/huntr add-llm \
  --name groq-free \
  --format openai \
  --model openai/gpt-oss-120b \
  --base-url https://api.groq.com/openai/v1 \
  --api-key "$GROQ_API_KEY" \
  --default
```

**Database.** Berkas SQLite tertanam (mode WAL) dibuat saat pertama dijalankan; path diatur di `huntr.json`. Rahasia dienkripsi saat disimpan dengan kunci yang dibuat ke direktori key yang dikonfigurasi.

**Skill.** 11 playbook OWASP WSTG di-seed dari `skills/id` atau `skills/en` (mengikuti pengaturan bahasa) saat boot dan dapat diedit, dinonaktifkan, atau diperluas dari UI.

---

## Keamanan & penafian

HUNTR adalah **alat keamanan ofensif untuk pengujian yang berizin saja.**

- Gunakan hanya terhadap sistem yang Anda miliki atau yang **izin tertulisnya** jelas. Pemindaian atau eksploitasi tanpa izin melanggar hukum di sebagian besar yurisdiksi.
- Scope lock, persetujuan, dan aturan tolak adalah kendali keselamatan — bukan lisensi untuk mengarahkan alat ke sistem pihak ketiga.
- Seluruh pemrosesan bersifat **self-hosted**; target dan trafik tertangkap tetap di infrastruktur Anda. Tinjau kebijakan data penyedia LLM pilihan Anda sebelum mengirim bukti request/response ke model hosted, atau pakai Ollama lokal agar semuanya offline.

Penulis tidak bertanggung jawab atas penyalahgunaan. Anda bertanggung jawab untuk beroperasi dalam hukum dan izin Anda.

---

## Ucapan terima kasih

HUNTR berdiri di atas gagasan dua proyek open source. Terima kasih yang tulus kepada para pembuat dan kontributornya:

- **[ARTEX](https://github.com/BaaRai/ARTEX)** (AGPL-3.0), oleh BaaRai dan para kontributor, awalnya dibuat oleh [Autumn-27](https://github.com/Autumn-27). Fondasi HUNTR berasal dari sini: rancangan planner/worker, asset graph dan exploration graph yang terpisah, serta temuan yang terikat pada buktinya. HUNTR adalah penulisan ulang dengan Rust + Angular, dan sebagian mesinnya di-port dari kode Go milik ARTEX.
- **[0security](https://github.com/0sec-labs/0security)** (Apache-2.0), oleh 0sec-labs. Proyek ini menginspirasi penggabungan analisis kode statis dengan pengujian dari luar. HUNTR dapat menjalankan pemindai mereka, [foxguard](https://github.com/0sec-labs/foxguard) (Apache-2.0), secara opsional untuk memetakan folder kode lokal sebuah website sebelum scan.

HUNTR adalah proyek independen, tidak berafiliasi dengan maupun didukung resmi oleh keduanya.

---

## Lisensi

Dilisensikan di bawah **GNU Affero General Public License v3.0 atau setelahnya** (AGPL-3.0-or-later). Lihat [LICENSE](LICENSE).
