# HAVEN: Konsep Baru Berbasis Website

Tanggal: 2026-12-25 · Branch: `aptiscan` · Status: arah disetujui pemilik; dokumen ini menunggu persetujuan.

Tanda **[usulan]** berarti keputusan penulis, bukan permintaan pemilik. Silakan dikoreksi.

## 1. Tujuan

Programmer cukup melakukan tiga hal: menambah website, menjalankan scan, lalu mengonfirmasi perbaikan.

Yang mengganggu saat ini:

- Halaman hasil mencampur temuan dari semua scan.
- Folder/SSH diatur belakangan, di dalam tiap scan.
- Patch harus diminta satu per satu untuk setiap temuan.
- Dua scan bisa berjalan bersamaan, tetapi tampilannya tidak mendukung.

### Sasaran

1. Website menjadi pusat. Scan, temuan, dan perbaikan melekat padanya.
2. Satu website bisa discan berulang, dan hasil antar-scan bisa dibandingkan.
3. Saat temuan muncul, usulan perbaikan dua kolom ikut disiapkan tanpa klik.
4. Dua scan berjalan bersamaan dan bisa dipantau dari navbar atas.
5. Tampilan lebih mudah, tetap profesional dan elegan.

### Bukan sasaran

- Aplikasi desktop, banyak pengguna, atau login.
- HAVEN me-restart atau men-deploy aplikasi milik pengguna.
- Menyalin seluruh kode server lewat SSH.
- Memakai kode sumber untuk mencari celah. Pencarian celah tetap dari luar; kode hanya dibaca untuk memperbaiki.

### Yang tidak boleh terjadi

- Kode berubah tanpa klik konfirmasi programmer.
- Konfirmasi satu perbaikan menghapus perbaikan lain.
- Temuan yang tidak muncul lagi diklaim "sudah diperbaiki" tanpa bukti.

## 2. Kondisi kode saat ini

| Bagian | Fakta | Akibat untuk desain |
|---|---|---|
| Scan | `explorations`, tanpa pengelompokan website | Perlu tabel `websites` |
| Kode dan akun uji | Tersimpan per scan, terhapus bersama scan | Pindah ke website |
| Mesin scan | Sudah bisa menjalankan banyak scan | Multi-scan terutama pekerjaan tampilan |
| Browser | Satu sesi per scan, sudah bisa screenshot | Tinggal menambah pengambilan sekali jalan |
| Akhir scan | Scan hanya selesai bila semua tujuan "terbukti" | Scan ulang di website yang sudah bersih bisa tidak pernah selesai |
| Batas pengujian | Hanya memeriksa host, tidak memeriksa port | Scan `:3000` boleh menyentuh `:4350` |
| Aset | Tabel global; semua scan melaporkan 47 aset | Hitungan per scan harus dibatasi |
| Tautan langsung | URL seperti `/findings` dijawab status 404 berisi halaman | Diperbaiki bersama rute baru |

### Tiga bug patch yang harus dibereskan dulu

1. **File terpotong.** AI hanya menerima 10.000 karakter pertama. Di `sample/server.js`, rute `/search` ada di karakter 13.529. Catatan pemakaian LLM menunjukkan 7 panggilan berhasil tanpa satu pun usulan patch.
2. **Patch saling menimpa.** Patch menyimpan isi seluruh file. Menerapkan patch kedua pada file yang sama mengembalikan bagian yang sudah diperbaiki patch pertama. Rollback punya masalah serupa.
3. **"FIXED" palsu.** Uji ulang menyatakan perbaikan berhasil bila jawaban server berubah menjadi kode 400 ke atas. Patch yang membuat aplikasi crash (500) dinyatakan berhasil, sedangkan perbaikan SQLi yang benar (tetap 200) tidak pernah.

Pesan error buatan commit `0ed15c7` ("model AI belum aktif/terbatas") juga keliru dan diganti dengan sebab sebenarnya.

## 3. Pendekatan

| Pilihan | Kelebihan | Kekurangan |
|---|---|---|
| **A. Tabel `websites` baru (dipilih)** | Makna jelas; konfigurasi punya satu tempat | Perlu migrasi data |
| B. Memakai ulang tabel `companies` | Kolom `company_id` sudah ada | Artinya organisasi, bukan website; membingungkan |
| C. Mengelompokkan scan berdasarkan alamat di tampilan saja | Paling cepat | Folder/SSH, akun, dan screenshot tidak punya tempat |

Pemilik menyetujui rancangan yang memakai pilihan A.

## 4. Model data

### Website

`websites`: `id`, `name`, `url`, `url_key` (unik), `screenshot` (PNG, boleh kosong), `screenshot_at`, `screenshot_error`, `created_at`, `updated_at`.

`url_key` adalah alamat yang dinormalkan: skema dan host huruf kecil, port bawaan dibuang, query dan fragmen dibuang, garis miring akhir dibuang, **path dipertahankan**. Dua aplikasi di satu host dengan path berbeda adalah dua website. **[usulan]**

`extra_scope` pada website menyimpan alamat tambahan yang boleh diuji, misalnya API di domain lain. **[usulan]**

Alamat wajib `http://` atau `https://`. Menambah alamat yang sudah ada ditolak dengan tautan ke website tersebut.

### Milik website

Akun uji, SSH, dan folder lokal pindah ke tabel `website_credentials`, `website_ssh_targets`, dan `website_local_code`. Isinya berlaku untuk semua scan website itu. Folder lokal tetap diutamakan bila keduanya terisi. Rahasia tetap terenkripsi dan tidak pernah dikirim ke tampilan.

### Scan

`explorations` mendapat `website_id`. Setiap scan selalu punya website. Scan yang dibuat lewat CLI atau API lama dicarikan website berdasarkan alamatnya, atau dibuatkan: domain menjadi `https://…`, IP menjadi `http://…`. Scan baru tanpa alamat ditolak.

Setiap scan mencatat jenisnya (`scan_type`). Scan lama berjenis `custom`.

Menghapus scan tidak menghapus website. Bila scan itu punya patch yang sudah diterapkan, HAVEN memperingatkan bahwa tombol Batalkan ikut hilang; file `.haven.bak` tetap ada. Menghapus website menghapus semua scan dan konfigurasinya di HAVEN, dengan konfirmasi. File proyek tidak pernah disentuh.

### Migrasi

- Salinan database dibuat di sebelah file asli sebelum migrasi pertama.
- Migrasi berjalan sekali dalam satu transaksi. Bila gagal, HAVEN berhenti dengan pesan jelas dan data lama utuh.
- Scan dikelompokkan memakai `url_key` dari alamat URL pertamanya; bila tidak ada URL, dari domain/IP pertamanya; bila tidak ada keduanya, scan itu menjadi website sendiri dengan alamat kosong, yang harus diisi sebelum scan ulang.
- Konfigurasi SSH/folder yang bertentangan: milik scan terbaru yang dipakai. Akun uji digabung; kembar (peran dan username sama) diambil yang terbaru.
- Data sekarang menjadi dua website: `127.0.0.1:4350` (scan 1) dan `127.0.0.1:3000` (scan 2 dan 3).

## 5. Patch yang aman

### Membaca

AI membaca file per halaman. Setiap halaman terdiri dari baris utuh, paling banyak 10.000 karakter, dengan keterangan "baris X–Y dari Z" dan cara meminta lanjutannya. Hasil pencarian sudah memuat nomor baris, sehingga AI bisa langsung melompat. File cadangan `.haven.bak` tidak ikut dicari.

### Mengusulkan

Patch menyimpan **potongan** (`search_block`, `replace_block`), bukan hanya isi file. Usulan ditolak dan AI diminta memperbaiki bila:

- potongan tidak ditemukan, atau ditemukan lebih dari sekali;
- potongan pengganti kosong atau sama dengan aslinya;
- file bukan teks UTF-8.

Perbedaan akhir baris Windows/Linux disesuaikan otomatis dan gaya file asli dipertahankan.

### Menerapkan dan membatalkan

- **Terapkan:** baca file saat itu, ganti potongannya, tulis. Perbaikan lain di file yang sama tetap ada.
- **Bila potongan sudah tidak cocok:** file tidak disentuh dan programmer diberi tahu bahwa usulan perlu dibuat ulang.
- **Batalkan:** potongan baru dikembalikan ke potongan lama. Perbaikan lain tetap ada.
- Penerapan dijalankan satu per satu.
- `.haven.bak` berisi file sebelum HAVEN pertama kali mengubahnya dan tidak pernah ditimpa.
- Bila cabang git otomatis aktif, satu scan memakai satu cabang: `haven-fix/scan-<id>`. **[usulan]**

### Uji ulang

HAVEN mengulang langkah PoC lewat browser dan AI, memakai mesin verifikasi yang sudah ada, lalu melaporkan satu dari tiga hasil: **[usulan]**

- **Sudah tertutup:** PoC tidak berhasil lagi *dan* halamannya tetap berfungsi. Hanya hasil ini yang menghasilkan `verified_fixed`.
- **Masih terbuka:** PoC masih berhasil, disertai pengingat menjalankan ulang aplikasi.
- **Tidak pasti:** selain itu, termasuk server menjawab 5xx. Programmer yang memutuskan.

Sampai fitur ini ada (tahap 3), uji ulang hanya menampilkan jawaban server apa adanya dan tidak pernah menyatakan "fixed".

### Status

`proposed` → `applied` → `verified_fixed`, atau `rejected`, atau `rolled_back`. Menolak patch tidak mengubah status temuan.

### Kegagalan

Pesan menyebut sebab sebenarnya: LLM error, AI berhenti tanpa usulan, batas langkah habis, atau usulan terakhir ditolak karena alasan tertentu.

## 6. Perbaikan otomatis selama scan

Setiap scan yang websitenya punya sumber kode menjalankan pekerja perbaikan di samping pekerja scan.

1. Saat scan mulai, HAVEN memeriksa bahwa folder/SSH bisa dibaca. Kegagalan tampil sebagai peringatan; scan tetap berjalan.
2. Setiap temuan baru, keamanan maupun fungsional, masuk antrean.
3. Pekerja mencari kode penyebab dan menyimpan usulan patch.
4. Kartu temuan menampilkan salah satu: *Mencari kode…*, *Siap ditinjau*, *Gagal* dengan sebab dan tombol **Coba lagi**, atau *Sumber kode belum diatur* dengan tautan ke pengaturannya.

Aturan:

- Satu pekerja per scan, supaya LLM lokal tidak kewalahan. **[usulan]**
- Antrean tersimpan di database dan dilanjutkan setelah HAVEN dinyalakan ulang.
- Pencarian celah selesai tidak menghentikan antrean. Progres menampilkan keduanya terpisah.
- Menjeda scan menjeda antreannya. Antrean yang masih berjalan setelah scan selesai juga bisa dijeda. Memulai scan ulang menghentikan antrean scan lama.
- Bila dua temuan disebabkan kode yang sama, AI bisa menautkan temuan ke patch yang sudah ada. Konfirmasi satu patch berlaku untuk semua temuan tertautnya.
- Bila patch yang menunggu menjadi tidak cocok karena patch lain diterapkan, usulan barunya disiapkan otomatis dan **tetap menunggu konfirmasi**.
- Patch tetap boleh dikonfirmasi sebelum verifikasi selesai, dengan label "belum diverifikasi".

## 7. Scan ulang dan perbandingan

### Kapan scan selesai

Scan selesai setelah verifikasi browser tuntas, dan pencariannya berhenti karena salah satu sebab berikut, yang ditampilkan: **[usulan]**

- semua tujuan terbukti;
- tiga ronde perencanaan berturut-turut tanpa pekerjaan maupun temuan baru ("tidak ada lagi yang diuji");
- batas pemakaian habis;
- pemilik menekan **Selesaikan scan**.

### Scan aktif

Scan disebut aktif selama mencari celah atau memverifikasi. Scan yang dijeda dan antrean perbaikan setelah scan selesai tidak dihitung aktif. Satu website hanya boleh punya satu scan aktif; melanjutkan scan yang dijeda mengikuti aturan yang sama.

### Perbandingan

Hasil dibandingkan dengan scan selesai terakhir **berjenis sama**; membandingkan jenis berbeda akan menyesatkan. **[usulan]**

| Label | Arti |
|---|---|
| Baru | Tidak ada di scan sebelumnya |
| Masih ada | Ditemukan lagi |
| Tidak muncul lagi | Ada sebelumnya, tidak ditemukan sekarang |

Pencocokan memakai jenis temuan, kelompok celah (SQLi, XSS, kontrol akses, dan seterusnya), serta metode dan path dari PoC. Nama bebas buatan AI tidak dipakai karena berubah-ubah. Bila path tidak terbaca, temuan dianggap **Baru**. **[usulan]**

Untuk temuan yang masih ada: **[usulan]**

- tanda "bukan celah" atau "diabaikan" dari scan sebelumnya ikut terbawa;
- bila perbaikannya sudah ada di kode, HAVEN tidak membuat patch baru, melainkan mengingatkan bahwa aplikasi mungkin belum dijalankan ulang;
- bila usulan lama belum diputuskan dan masih cocok dengan kode, usulan itu dipakai lagi.

Patch dari scan lama tetap bisa dibatalkan, tetapi tidak bisa lagi dikonfirmasi.

Temuan scan sebelumnya diberikan kepada perencana sebagai hal pertama yang diuji ulang. Label "Tidak muncul lagi" baru tampil setelah scan selesai, dan selalu disertai catatan bahwa ini bukan bukti sudah diperbaiki. **[usulan]**

Setelah patch diterapkan, HAVEN menampilkan pengingat: "Jalankan ulang aplikasi Anda bila perlu, lalu Scan ulang."

## 8. Tampilan

### Halaman awal

```
HAVEN                      [Scan aktif: 2 ▾]  [☀]  [⚙ Pengaturan]

Website Anda                 [Besar|Kecil|Detail]   [+ Tambah Website]
┌──────────────────┐ ┌──────────────────┐
│   screenshot     │ │   screenshot     │
│ SP-Lapor         │ │ Portal Desa      │
│ 127.0.0.1:3000   │ │ Scan berjalan 60%│
│ 4 temuan terbuka │ │ ▓▓▓▓▓▓░░░░       │
└──────────────────┘ └──────────────────┘
```

- **Besar:** kartu dengan screenshot. **Kecil:** kartu ringkas. **Detail:** tabel berisi alamat, scan terakhir, jumlah temuan per tingkat, sumber kode. Pilihan diingat di browser. Jumlah temuan terbuka diambil dari scan selesai terakhir, atau dari scan berjalan bila belum ada yang selesai.
- Tanpa sidebar. Bila belum ada website, tampil ilustrasi dan ajakan menambah.

### Tambah website

Satu panel dengan tiga bagian: **Website** (nama, alamat), **Sumber kode** (Folder lokal / SSH / Nanti saja, dengan tombol Cek), dan **Akun uji** (opsional, boleh lebih dari satu).

Website langsung tersimpan dan screenshot menyusul di latar. Bila gagal, kartu menampilkan gambar pengganti dan tombol **Ambil ulang**.

### Detail website

```
Beranda › SP-Lapor › Scan #3 ▾             [Scan aktif: 2 ▾] [☀] [⚙]
┌────────────────┬──────────────────────────────────────────────┐
│ Ringkasan      │                                              │
│ Progres        │   isi halaman                                │
│ Temuan (4)     │                                              │
│ Browser        │                                              │
│ Lalu lintas    │                                              │
│ Persetujuan    │                                              │
│ Riwayat scan   │                                              │
│ Atur website   │                                              │
└────────────────┴──────────────────────────────────────────────┘
```

- **Belum pernah discan:** ilustrasi, teks "Belum ada hasil scan", dan tombol **Mulai Scan**.
- **Sedang berjalan atau dijeda:** halaman Progres terbuka lebih dulu: tahap, persentase, aktivitas, dan antrean perbaikan.
- **Selesai:** halaman Temuan terbuka lebih dulu.
- Semua halaman sidebar hanya menampilkan data scan yang dipilih. Pemilih scan ada di breadcrumb.
- Enam jenis scan yang ada sekarang tetap tersedia saat Mulai Scan; "Web OWASP Top 10" menjadi pilihan awal.

### Fitur lama yang dipertahankan **[usulan]**

| Fitur | Tempat baru |
|---|---|
| Graf tujuan dan petunjuk operator | Progres |
| Uji beda hak akses antar-akun | Atur website, bagian Akun uji |
| Unduh laporan | Tombol di Temuan |
| Tandai bukan celah, diabaikan, sudah diperbaiki | Menu pada kartu temuan |
| Tujuan bebas dan opsi mode | "Opsi lanjutan" saat Mulai Scan |
| Aturan persetujuan global, profil kecepatan, playbook, lab | Pengaturan |

### Kartu temuan

Penjelasan, dampak, dan bukti di atas. Di bawahnya dua kolom: kiri kode bermasalah (merah), kanan kode perbaikan (hijau), dengan nomor baris dan beberapa baris konteks. Di layar sempit kolom bertumpuk.

Tombol: **Konfirmasi & Terapkan** dan **Tolak**. Setelah diterapkan: **Uji ulang** dan **Batalkan perbaikan**.

### Multi-scan

Dropdown "Scan aktif" ada di semua halaman, berisi nama website, tahap, dan persentase. Scan selesai yang masih menyiapkan perbaikan ikut tampil dengan keterangan itu. Memilih satu baris memindahkan isi halaman ke scan itu dan mempertahankan menu yang sedang dibuka.

Batas awal dua scan sekaligus, bisa diubah di Pengaturan. Scan ketiga ditolak dengan pesan jelas. **[usulan]**

### Gaya

Warna, tema terang/gelap, dan font yang ada dipertahankan. Ikon garis menggantikan emoji pada menu dan tombol. Semua teks berbahasa Indonesia.

## 9. Keamanan yang tetap berlaku

- Semua akses file dibatasi di dalam folder yang dipilih.
- Kunci LLM hanya diisi sendiri oleh pemilik di Pengaturan.
- Pengujian dibatasi pada host **dan port** website serta lingkup tambahannya. Path tidak dibatasi, karena login atau API sering berada di path lain. **[usulan]**
- HAVEN tetap hanya mendengarkan di `127.0.0.1`.

## 10. Urutan pengerjaan

Setiap tahap punya rencana sendiri dan menghasilkan aplikasi yang tetap berfungsi.

1. **Fondasi:** website, migrasi, konfigurasi per website, dan patch yang aman (bagian 4 dan 5). Tampilan lama tetap bekerja lewat rute API lama.
2. **Tampilan:** halaman awal, tambah website dan screenshot, detail, breadcrumb, sidebar, kartu dua kolom (bagian 8 tanpa dropdown). Tampilan lama dihapus.
3. **Perbaikan otomatis dan scan ulang** (bagian 6 dan 7), termasuk akhir scan, uji ulang berbasis bukti, dan batas port.
4. **Multi-scan:** dropdown, batas jumlah scan.

## 11. Ukuran keberhasilan

- Dengan SP-Lapor dan LLM yang mendukung tool-calling, temuan di `/search` mendapat usulan patch tanpa klik.
- Dua patch pada `server.js` bisa dikonfirmasi berurutan dan keduanya ada di file akhir.
- Setelah patch diterapkan dan aplikasi dijalankan ulang, scan kedua menampilkan label perbandingan.
- Temuan satu website tidak pernah muncul di website lain.

## 12. Diserahkan kepada pelaksana

Nama komponen, pembagian file, bentuk ilustrasi, selang pembaruan progres, dan rincian teks kecil.

## 13. Bahasa (ditambahkan 25 Desember 2026 atas permintaan pemilik)

Pengaturan bahasa: Indonesia (awal) dan Inggris. Berlaku untuk seluruh HAVEN, bukan hanya tampilan: pesan server, teks yang ditulis AI (nama temuan, penjelasan, dampak, rekomendasi, alasan perbaikan), laporan, panduan uji bawaan, dan perintah terminal.

- Pilihan disimpan di server dan berlaku untuk semua orang yang membuka HAVEN itu.
- AI memakai bahasa yang berlaku setiap kali dipanggil. Scan yang sedang berjalan memakai bahasa baru mulai langkah berikutnya.
- Temuan, aktivitas, dan alasan perbaikan yang sudah ada tetap dalam bahasa saat dibuat; tidak diterjemahkan otomatis.
- Panduan uji yang sudah diubah pengguna tidak diganti.
- Tidak ikut berganti: alamat halaman, nama kolom CSV, nilai di database, payload, kode, dan nama baku kerentanan.
