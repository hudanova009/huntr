# HUNTR + foxguard — Integrasi Graybox Statis (Rancangan)

Tanggal: 2026-12-25 · Branch: `aptiscan` · Status: **Rancangan — menunggu persetujuan**

> Tanda **[usulan]** menandai keputusan yang saya (penulis rancangan) ambil sendiri; Anda bisa menolak/mengubahnya.

---

## Tujuan

Menambahkan lapisan analisis kode statis (SAST) ke HUNTR dengan memanfaatkan
**foxguard** (0sec-labs/foxguard, Apache-2.0, Rust) — **hanya jika** sebuah website
sudah punya folder kode lokal. foxguard memberi HUNTR dua hal yang tidak bisa
didapat dari luar: **peta kode** (daftar route + route yang tak terjaga otentikasi)
dan **dugaan awal** (lead) titik rawan injeksi/rahasia. HUNTR tetap membuktikan
semuanya dari luar (blackbox); foxguard hanya mempercepat dan mengarahkan.

## Latar — kenapa sekarang

Anda meminta mempelajari 0security dan apakah bisa diharmonisasikan dengan HUNTR
(graybox: goals/intent/facts/findings + blackbox Playwright). Inti 0security yang
relevan adalah **foxguard** sebagai pra-pindai statis. Saya menjalankan uji coba
foxguard pada sampel SP-Lapor (40 lubang sengaja ditanam, salinan kode saja,
folder asli tidak disentuh):

- **28 dugaan dalam 0,3 detik, tanpa biaya AI.** Injeksi: 14 dari 21 cocok, plus
  8 lead SQLi nyata tambahan. Rahasia/kripto: MD5, secret JWT hardcoded, JWT
  `alg=none`, dan kunci Stripe palsu di route `.env`.
- **`foxguard graph --missing-guard` memetakan 34 route** dan menandai **8 route
  tanpa penjaga otentikasi** — termasuk `/api/admin/users` dan `/api/complaints/:id`,
  yaitu lubang IDOR yang **tidak** ditemukan oleh mesin aturan statis.
- **Titik buta statis:** XSS, path traversal, open redirect, upload, host-header,
  dan **semua** kelas logika/otorisasi (IDOR, CSRF, mass-assignment, race) — ini
  justru wilayah kuat blackbox HUNTR.
- **Ukuran:** biner Windows 67,8 MB, tetapi **terkompresi `xz -6` → 7,0 MB**.

Kesimpulan: foxguard dan HUNTR saling melengkapi, bukan bersaing. foxguard
memberi **peta + dugaan**; HUNTR **mengonfirmasi dari luar** dan menutup kelas
logika/otorisasi. Nilai terbesar justru peta `--missing-guard`: ia mengarahkan
worker blackbox langsung ke route yang paling mungkin bocor.

## Sasaran

1. Saat sebuah website punya **folder kode lokal**, HUNTR menjalankan foxguard
   (read-only) di awal scan dan menyuntikkan hasilnya ke otak scan.
2. Hasil foxguard masuk sebagai **peta kode** (route, route tak terjaga, titik
   masuk) + **dugaan** berlabel `foxguard (statis)` ke lapisan **Goal Decomposer**
   dan **Planner** (`GOALS_PROMPT` / `PLANNER_PROMPT`), bukan langsung ke daftar
   Temuan.
3. Sebuah dugaan statis **hanya naik menjadi Temuan** setelah worker blackbox
   membuktikannya dari luar (sama seperti aturan HUNTR sekarang: Temuan butuh
   bukti/PoC dari luar).
4. Website **tanpa** folder kode berperilaku **persis seperti sekarang** — tidak
   ada perubahan, tidak ada foxguard.
5. foxguard dipanggil sebagai biner anak (seperti sidecar Playwright
   `browser-agent`), sehingga bisa dipaket ke dalam `huntr.exe` nanti (~7 MB
   terkompresi, aman untuk rencana satu-file).

## Bukan sasaran

- **SSH/remote code belum masuk lingkup awal.** Menyalin kode server lewat SSH
  sebelumnya sudah ditetapkan bukan-sasaran; foxguard tahap ini hanya untuk
  folder kode lokal. (Bisa jadi tahap lanjutan.)
- foxguard **bukan** mesin vonis. Ia tidak pernah menerbitkan Temuan sendiri.
- **Tidak** mengganti blackbox. Blackbox tetap jalur utama pembuktian.
- **Tidak** menambal otomatis dari lead statis. Perbaikan/patch tetap lewat alur
  persetujuan manusia yang sudah ada (klik approve programmer — mutlak).
- **Tidak** memakai Nuclei/ZAP/Strix milik 0security. Kita ambil **hanya**
  foxguard; sisa pembuktian tetап milik HUNTR.

## Yang tidak boleh terjadi

- Dugaan statis tampil sebagai **Temuan** tanpa bukti dari luar.
- foxguard membaca/menyentuh berkas **di luar path jail** folder yang dipilih.
- foxguard berjalan pada website yang **tidak** punya folder kode.
- foxguard **menulis** apa pun ke folder kode (ia murni baca).
- Menambahkan ~68 MB mentah ke `huntr.exe` (wajib pakai versi terkompresi ~7 MB).
- Website tanpa folder jadi berubah/rusak karena fitur ini.
- Kunci API LLM atau data pribadi ikut terkirim ke mana pun (foxguard tidak
  butuh jaringan; dijalankan offline).

## Pendekatan yang dipertimbangkan

**A — foxguard opsional, dipicu folder kode (DIPILIH).** Jalан hanya bila folder
kode lokal ada. Hasil jadi peta + dugaan untuk Planner. Menjaga aturan HUNTR
(Temuan dibuktikan dari luar), tidak mengubah website tanpa folder, dan ukuran
terkompresi kecil.

**B — SAST selalu nyala.** Ditolak: banyak target tidak punya folder kode
(blackbox murni), dan membiasakan AI pada lead statis bisa membuatnya condong ke
titik yang "terlihat di kode" dan melewatkan kelas logika yang justru kekuatannya.

**C — Alат statis terpisah (laporan sendiri, di luar otak scan).** Ditolak:
menghilangkan inti harmonisasi. Justru nilai terbesar foxguard adalah **menyuap
Planner** dengan peta route tak-terjaga agar blackbox terarah.

**[usulan]** Pilih **A**.

## Cara kerja (alur)

Mengikuti alur scan HUNTR yang sudah ada: menu *Mulai scan* → **Goal Decomposer**
(`GOALS_PROMPT` → `set_goals`/`set_constraints`) → **Planner** (`PLANNER_PROMPT` →
`add_intent`, `todo_write`) → **Workers** (`WORKER_PROMPT` → probe nyata
`web_fetch`/`raw_http`/`race_http`/`browser_navigate`/`bash_exec`, catat
`facts`/`findings`).

Penambahan foxguard:

1. **Pemicu.** Saat scan dimulai dan website punya folder kode lokal (fitur
   *local code* di pengaturan website, sudah ada dan ber-path-jail), HUNTR
   menjalankan foxguard **sekali di awal**, read-only, pada root folder itu.
2. **Perintah foxguard yang dipakai [usulan]:**
   - `foxguard graph --missing-guard --format json` → peta route + route tanpa
     penjaga otentikasi + titik masuk/sink. (Nilai tertinggi.)
   - `foxguard scan --format json` → lead injeksi (SQLi/cmd/SSRF/eval-SSTI).
   - `foxguard secrets --format json` → rahasia hardcoded (opsional, murah).
3. **Normalisasi → fakta & dugaan.** Keluaran JSON foxguard diubah menjadi:
   - **Peta kode**: ringkasan route (metode, path, berkas:baris handler) +
     daftar route *tak terjaga* → disuntikkan ke konteks Goal Decomposer &
     Planner sebagai *fact* berlabel sumber `foxguard (statis)`.
   - **Dugaan** (lead): tiap lead jadi entri berstatus **dugaan**, bukan Temuan,
     dengan asal `foxguard (statis)`, lokasi `berkas:baris`, dan kelas dugaan.
4. **Planner terarah.** Planner memakai daftar route tak-terjaga untuk membuat
   `intent` yang mengarahkan worker menguji route itu **dari luar** (mis. coba
   akses `/api/complaints/:id` milik user lain → uji IDOR). Peta ini mengatasi
   titik buta statis: foxguard menandai route "tak terjaga", blackbox yang
   membuktikan apakah benar bisa diakses lintas-pengguna.
5. **Promosi dugaan → Temuan.** Worker yang berhasil membuktikan sebuah dugaan
   dari luar membuat Temuan nyata (dengan bukti/PoC) seperti biasa, dan menandai
   bahwa dugaan statis terkait **terkonfirmasi**. Dugaan yang tidak terbukti tetap
   dugaan (tidak pernah jadi Temuan) dan ditampilkan terpisah sebagai "petunjuk
   statis belum terbukti".
6. **Patch/remediasi.** Tidak berubah: tetap butuh klik approve programmer. Lokasi
   `berkas:baris` dari foxguard boleh dipakai untuk mempercepat usulan patch,
   tetapi tidak pernah diterapkan otomatis.

## Dari mana biner foxguard diambil

- **Dev/web sekarang:** biner anak di jalur yang dipin (`deploy/foxguard.pin`
  sudah menunjuk `foxguard-v0.15.0`; SHA-256 diverifikasi). Dipanggil seperti
  `node server.mjs` pada sidecar browser — lewat `Command::new` dengan path jelas.
- **Satu-file `huntr.exe` (rencana terpisah):** sertakan foxguard **terkompresi
  (~7 MB)**, diekstrak ke folder program saat pertama jalan. Masih di bawah batas
  ukuran rancangan exe.
- **[usulan]** Jika biner foxguard tidak ada/tak cocok hash: fitur ini **mati
  diam-diam** (scan jalan blackbox murni, dengan catатан satu baris di aktivitas
  "analisis statis dilewati: foxguard tidak tersedia"). Tidak pernah menggagalkan
  scan.

## Dampak ke UI (kecil)

- Di kartu/aktivitas scan: satu baris saat foxguard jalan ("Analisis statis: N
  route dipetakan, M tanpa penjaga, K dugaan").
- **Dugaan statis** ditampilkan jelas-beda dari **Temuan** (mis. seksi/label
  "Petunjuk statis" vs "Temuan"), agar aturan "Temuan dibuktikan dari luar" tetap
  terbaca pengguna.
- Tidak ada menu baru wajib; fitur mengikuti folder kode yang sudah ada.

## Keamanan & batasan (tetap berlaku)

- foxguard **read-only**, dijalankan di dalam **path jail** folder terpilih, tanpa
  jaringan.
- Patch tidak pernah otomatis — klik approve programmer mutlak.
- Kunci API LLM eksternal tetap dimasukkan sendiri oleh pengguna (aturan tidak
  berubah; foxguard tidak butuh LLM).
- Sampel SP-Lapor tetap hanya `127.0.0.1`, tidak boleh dipublikasikan.

## Yang sudah diputuskan vs diserahkan ke pembangun

**Diputuskan di rancangan ini:** pendekatan A (opsional, pemicu folder);
foxguard tak pernah menerbitkan Temuan; dugaan→Temuan hanya lewat bukti luar;
perintah `graph --missing-guard` + `scan` (+`secrets` opsional); mati-diam bila
biner tak ada; folder lokal saja (SSH ditunda); patch tetap manual.

**Diserahkan ke pembangun (pilihan wajar, tak mengubah perilaku):** format persis
struct hasil normalisasi; apakah `secrets` ikut di rilis pertama atau menyusul;
kata-kata label UI "Petunjuk statis"; apakah peta route masuk sebagai satu fact
besar atau beberapa fact per-route; batas jumlah dugaan yang disuntikkan ke prompt
(agar tidak membengkak).

## Keputusan setelah builder check (dipastikan — **[usulan]**)

Peninjau segar mengangkat empat celah. Tiga saya putuskan di sini karena murni
mekanisme internal yang tak mengubah apa yang Anda dapat:

1. **Jalur masuk hasil foxguard ke otak scan.** Hasil dinormalkan menjadi *fact*
   dan disemai ke penyimpanan fakta scan **sebelum bangun Planner pertama** —
   saluran yang sama dipakai intel operator. Ditambahkan satu sumber fakta baru
   `static_analysis` (migrasi enum kecil) agar asal `foxguard (statis)` terbaca
   jelas; model kepercayaan "Temuan dibuktikan dari luar" tetap utuh karena fakta
   statis tak pernah jadi Temuan tanpa bukti luar.
2. **Tempat "dugaan" dan aturan promosi.** Dugaan = entitas tersimpan ringan baru
   (status `belum_terbukti`/`terkonfirmasi`), ditautkan balik dari Temuan blackbox
   yang membuktikannya. Aturan korelasi: cocokkan berdasarkan **kelas + lokasi
   (route/berkas)**; worker yang membuktikan lubang menyebut id dugaan yang ia
   konfirmasi (daftar dugaan ada di konteksnya). Ditampilkan di seksi terpisah
   "Petunjuk statis".
3. **Skema JSON & CLI foxguard nyata.** Normalizer dibangun terhadap keluaran
   **nyata** biner yang dipin (v0.15.0) — subperintah `graph`/`scan`/`secrets`
   sudah dikonfirmasi ada dan dijalankan saat uji coba, keluaran JSON-nya direkam
   sebagai contoh uji. `config.rs` mendapат field `foxguard_path` dan menghormati
   `deploy/foxguard.pin` (path + SHA-256).

## Keputusan keamanan (ditetapkan pemilik — 2026-12-25)

**Pengurungan foxguard ke dalam path jail.** Path jail HUNTR sekarang bersifat
*leksikal* dan hanya mengikat pembaca milik HUNTR sendiri — biner anak seperti
foxguard tidak otomatis terikat olehnya.

**Dipilih: v1 "percaya + verifikasi empiris".** foxguard dijalankan dengan root
folder yang sudah divalidasi, **tanpa jaringan**, read-only. Pembangun wajib
membuktikan lewat uji bahwa foxguard (a) tidak membuat koneksi keluar dan (b)
tidak membaca di luar folder yang diberikan. Sandbox tingkat OS (restricted
token / Job object) ditetapkan sebagai opsi tahap lanjutan, bukan untuk v1.

---

*Rancangan ini mengikuti alur superpowers: setelah Anda setujui, lanjut ke
`superpowers:writing-plans` lalu eksekusi. Belum ada kode yang ditulis.*
