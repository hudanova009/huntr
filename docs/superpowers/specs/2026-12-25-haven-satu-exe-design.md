# HUNTR dalam satu file .exe

Tanggal: 2026-12-25 · Branch: `aptiscan` · Status: menunggu persetujuan pemilik.

Tanda **[usulan]** berarti keputusan penulis, bukan permintaan pemilik. Silakan dikoreksi.

## 1. Tujuan

Pemilik dan tim programmernya bisa memakai HUNTR tanpa repot: **cukup sekali klik, semua sudah termuat**. Sekarang mereka harus memasang Rust dan Node.js, menjalankan beberapa perintah, lalu menyalakan HUNTR dari terminal.

### Sasaran

1. `HUNTR.exe` bisa diklik di PC yang tidak punya Rust, Node.js, atau folder proyek ini.
2. Pemilik membuat file itu dengan satu perintah di terminal.
3. Tetap satu proyek dan satu kode. Cara lama, `huntr.exe serve` dari folder proyek, tetap ada untuk mengembangkan HUNTR.
4. Data aman saat file `.exe` dipindah, diganti, atau dihapus.

### Bukan sasaran

- Jendela aplikasi sendiri. Tampilannya tetap halaman web di browser pemakai.
- Pemasang (Setup.exe), pembaruan otomatis, menyala bersama Windows, macOS, dan Linux.
- Tanda tangan digital, dan rilis untuk umum. File ini untuk tim sendiri, dan pemilik yang membagikannya.
- Data bersama antar-programmer. Setiap PC punya data sendiri.
- Perintah terminal lewat `HUNTR.exe` (`report`, `add-llm`, dan lainnya). **[usulan]** Versi proyek tetap punya perintah itu, dan bisa membaca data `HUNTR.exe` lewat `HUNTR_DATA_DIR` dan `HUNTR_KEY_DIR`.

### Yang tidak boleh terjadi

- Kunci AI, database, folder `keys`, atau `huntr.json` milik pemilik ikut masuk ke dalam `.exe`.
- Data pemakai hilang karena `.exe` diganti.
- `.exe` diklik lalu tidak terjadi apa-apa, tanpa penjelasan.
- Jendela terminal hitam muncul, juga sekejap, saat HUNTR bekerja.
- Pemakai mengira sudah memperbarui, padahal yang terbuka masih versi lama.

## 2. Keadaan sekarang

- `huntr.exe` (30 MB) berjalan tanpa pustaka tambahan, tetapi membaca `web/dist/web/browser`, `skills`, dan `browser-agent` dari folder tempat ia dijalankan. Database dan kunci juga ditulis di sana (`./data`, `./keys`).
- Kendali browser adalah program Node.js terpisah (`browser-agent/server.mjs`) dengan `playwright-core`. Program itu memakai Chrome atau Edge di folder `Program Files`. HUNTR menyalakannya dengan `node` dari PATH pada port 8789.
- Program itu tetap hidup setelah HUNTR dimatikan paksa, lalu dipakai lagi oleh HUNTR berikutnya walau versinya sudah lama.
- Port 8787 (halaman) dan 8788 (proxy perekam) tetap. Bila 8787 terpakai, HUNTR berhenti dengan pesan di terminal.
- Scan tidak boleh mengakses port milik HUNTR itu sendiri. HUNTR tidak punya login, jadi HUNTR lain di PC yang sama tidak terlindungi dari scan.
- Scan yang terputus dilanjutkan saat HUNTR menyala lagi. Database lama diperbarui otomatis setelah dicadangkan, dan database dari versi yang lebih baru ditolak.
- File kunci yang hilang diganti diam-diam dengan kunci baru. Ketidakcocokannya baru ketahuan saat menyala bila ada layanan AI yang tersimpan.
- `ANTHROPIC_API_KEY` atau `OPENAI_API_KEY` di PC langsung disimpan sebagai layanan AI bawaan.

## 3. Pilihan yang dipertimbangkan

| | A. Satu file, Node.js dibawa | B. Satu file tanpa Node.js | C. Pemasang |
|---|---|---|---|
| Kelebihan | Kendali browser yang sudah teruji tetap dipakai | Sekitar 31 MB, satu proses lebih sedikit | Ada di menu Start, mudah dihapus |
| Kekurangan | Sekitar 60 MB; membongkar file saat pertama dibuka | Seluruh kendali browser ditulis dan diuji ulang | Ada langkah pemasangan |

**Pemilik memilih A.** Pindah ke B nanti tidak mengubah cara pakainya.

## 4. Yang dialami pemakai

**Pertama kali.** Klik `HUNTR.exe`. File pendukung dibongkar sekali (beberapa detik), lalu halaman HUNTR terbuka di browser bawaan. Windows menampilkan pemberitahuan singkat bahwa HUNTR menyala dan ikonnya ada di dekat jam. Halaman itu menunjukkan bahwa layanan AI belum diatur; programmer mengisinya sendiri di Pengaturan. `HUNTR.exe` tidak mengambil kunci AI dari pengaturan PC (environment variable) tanpa ditanya. **[usulan]**

**Selama menyala.** Klik ikon HUNTR di dekat jam untuk membuka halamannya. Klik kanan menampilkan **Buka HUNTR**, **Buka folder data**, dan **Keluar**. Teksnya mengikuti bahasa HUNTR. Windows 11 sering menyembunyikan ikon baru di balik tanda "^", jadi tombol **Keluar dari HUNTR** juga ada di Pengaturan. **[usulan]** Menutup tab browser tidak menghentikan scan. Versi HUNTR terlihat di Pengaturan dan saat kursor diarahkan ke ikon.

**Klik lagi saat sudah menyala.** Versi yang sama hanya membuka halaman yang sedang berjalan.

**Klik versi lain saat yang lama masih menyala.** HUNTR bertanya: "HUNTR versi lain sedang menyala. Tutup dan pakai versi ini?" Bila ya, versi lama ditutup dengan rapi, lalu versi yang diklik menyala. **[usulan]** Kemampuan ini harus ada sejak `.exe` pertama, karena file yang sudah dibagikan tidak bisa mendapatkannya belakangan.

**Keluar.** Bila ada scan yang bekerja, HUNTR bertanya dulu: "1 scan sedang berjalan. Scan berhenti sekarang dan dilanjutkan saat HUNTR dibuka lagi." dengan pilihan Keluar atau Batal. Pertanyaan yang sama berlaku saat mengganti versi. Saat Windows dimatikan, HUNTR tidak bertanya. **[usulan]**

**Memperbarui.** Klik file yang baru. Data lama tetap ada.

**Menghapus.** Keluar, lalu hapus `HUNTR.exe` dan folder datanya.

## 5. Tempat file

Semuanya di `%LOCALAPPDATA%\HUNTR`, bukan di samping `.exe`. **[usulan]** Folder ini selalu bisa ditulis, dan tidak ikut hilang bersama file di folder Download.

| Isi | Tempat |
|---|---|
| Database dan bukti | `data\` |
| Kunci pembuka rahasia | `keys\` |
| Node.js dan kendali browser | `program\<sidik isi>\` |
| Catatan kejadian | `huntr.log`, dibatasi ukurannya |

- `huntr.json` dibaca dari folder ini bila ada, dan alamat folder relatif di dalamnya dihitung dari folder ini juga. `HUNTR_DATA_DIR` dan `HUNTR_KEY_DIR` tetap berlaku.
- Halaman web dan panduan uji dibaca langsung dari dalam `.exe`, jadi tidak dibongkar.
- Nama folder `program` berasal dari isinya, bukan nomor versinya, supaya file lama tidak pernah terpakai oleh versi baru.
- Pembongkaran harus selesai penuh atau tidak sama sekali. Setiap kali menyala, HUNTR memastikan isinya masih lengkap, dan membongkar ulang bila ada yang hilang. Folder lama dihapus setelah versi baru berhasil menyala.

## 6. Port dan proses

- **Satu PC hanya menyalakan satu HUNTR.** **[usulan]** Bila versi proyek sedang menyala, `HUNTR.exe` tidak ikut menyala dan meminta versi itu dihentikan dulu. Dengan begitu, scan tidak pernah bisa menyentuh HUNTR lain dan mengonfirmasi perbaikan di sana. Pengecualian hanya untuk pengujian otomatis.
- Bila 8787 atau 8789 dipakai program lain, `HUNTR.exe` memilih port kosong lain. Pemakai tidak perlu tahu nomornya, karena HUNTR sendiri yang membuka halamannya. Port yang benar-benar dipakai tetap terlarang bagi scan.
- `HUNTR.exe` hanya bisa dibuka dari PC itu sendiri (127.0.0.1), apa pun isi pengaturannya.
- Proxy perekam (8788) tidak dinyalakan di `HUNTR.exe`, karena alamatnya tidak tampil di halaman mana pun. Versi proyek tetap memilikinya. **[usulan]**
- Kendali browser ikut mati bersama HUNTR, juga saat HUNTR dimatikan paksa, termasuk browser yang dibukanya. Ini berlaku juga untuk versi proyek, sehingga kendali versi lama tidak terpakai lagi.
- Semua program yang dijalankan HUNTR (Node.js, Git, PowerShell, Git Bash) tidak menampilkan jendela terminal. Jendela browser untuk "Ambil alih" tetap tampil.
- Chrome yang dipasang hanya untuk satu pengguna Windows juga dikenali.
- Perintah AI memakai Git Bash bila ada, kalau tidak PowerShell, seperti sekarang.
- Permintaan "keluar" ke HUNTR hanya diterima dari halaman HUNTR sendiri atau dari `HUNTR.exe` lain di PC itu, bukan dari website lain atau dari scan.

## 7. Bila ada yang gagal

Kegagalan sebelum halaman terbuka ditampilkan sebagai kotak pesan yang menyebutkan sebab, langkah berikutnya, dan letak `huntr.log`:

- folder data tidak bisa ditulis, atau ruang disk habis;
- file pendukung hilang lagi setelah dibongkar ulang (kemungkinan dikarantina antivirus);
- database berasal dari HUNTR yang lebih baru;
- kunci di folder `keys` hilang atau tidak cocok, padahal ada rahasia apa pun yang tersimpan (layanan AI, akun uji, atau SSH). HUNTR tidak membuat kunci baru dalam keadaan ini. Aturan ini berlaku juga untuk versi proyek.

Setelah halaman terbuka, pesan yang ada tetap dipakai. Pesan yang menyuruh `npm install` atau memasang Node.js tidak boleh muncul di `HUNTR.exe`; gantinya menyarankan membuka ulang HUNTR dan memeriksa antivirus. Bila Chrome dan Edge tidak ada, pesannya meminta pemakai memasang salah satunya.

## 8. Membuat file .exe

`.\buat-exe.bat` di folder proyek. Dipilih `.bat`, karena PowerShell di PC pemilik menolak menjalankan skrip `.ps1`. Langkahnya:

1. Memastikan Rust dan Node.js ada. Bila tidak, berhenti dengan pesan yang jelas.
2. Memasang paket npm bila belum ada, lalu membangun halaman web.
3. Mengemas `node.exe` dari PC pembuat, `server.mjs`, `playwright-core`, dan lisensinya. Hanya file dalam daftar ini yang diambil; tidak ada folder yang disapu begitu saja.
4. Membangun `HUNTR.exe` dengan ikon logo HUNTR dan nomor versi.
5. Memeriksa hasilnya dengan menyalakannya sebentar di folder data sementara, tanpa Node.js di PATH.
6. Menulis `dist\HUNTR.exe`, lalu menampilkan versi, ukuran, dan SHA-256-nya.

- Semua hasil sementaranya ditulis ke folder terpisah, jadi HUNTR versi proyek boleh tetap menyala. Hanya langkah 5 yang memakai pengecualian pengujian dari bagian 6.
- `cargo build` biasa tetap jalan tanpa langkah pengemasan.
- Versi diambil dari `Cargo.toml` ditambah kode commit, misalnya `0.1.0 (4659688)`. Bila ada perubahan yang belum di-commit, ditambah tanda dan waktu pembuatannya. **[usulan]**
- Berkas lisensi Node.js tidak ada di pemasangan Windows, jadi salinan resminya disimpan sekali di proyek (perlu satu unduhan dari situs Node.js).
- `dist\` tidak masuk Git.
- Batas ukuran: paling besar 75 MB. Sasaran: Windows 10 dan 11, 64-bit (x64).

## 9. Data milik pemilik

`HUNTR.exe` tidak mencari data di folder proyek, jadi pertama kali dibuka isinya kosong, juga di PC pemilik. Supaya website dan scan yang sekarang ikut, folder `data` dan `keys` disalin sekali ke `%LOCALAPPDATA%\HUNTR` saat HUNTR mati. Salinan itu dilakukan hanya bila pemilik memintanya. Setelah itu keduanya terpisah. README menjelaskan langkahnya. **[usulan]**

## 10. Yang perlu diketahui pemakai

- Tanpa tanda tangan digital, Windows bisa menampilkan "Windows protected your PC" saat file dari internet dibuka pertama kali. README menjelaskan cara melanjutkannya.
- Pemilik mengirim SHA-256 bersama filenya, supaya penerima bisa mencocokkannya.
- Bila "Smart App Control" di Windows 11 menyala, file tanpa tanda tangan diblokir tanpa pilihan lanjut. Di PC seperti itu `HUNTR.exe` tidak bisa dipakai tanpa tanda tangan digital. Fitur ini mati di PC pemilik; PC tim perlu dicek.
- Antivirus bisa curiga pada alat uji keamanan. HUNTR tidak mencoba menghindarinya. Bila terjadi, admin PC yang memutuskan apakah HUNTR diizinkan.

## 11. Pengujian

- Tes otomatis: tempat file untuk kedua cara jalan, pembongkaran yang terputus dan file yang hilang, port yang terpakai, klik kedua dengan versi sama dan berbeda, permintaan keluar dari pihak yang tidak berhak, halaman dan panduan dari dalam `.exe`, kunci yang hilang, kendali browser ikut mati, dan isi paket sesuai daftar.
- Uji coba `HUNTR.exe` yang sebenarnya: folder data baru, tanpa Node.js di PATH, di luar folder proyek, dengan spasi dan huruf non-Latin pada nama folder. Menambah website, mengambil gambar, menjalankan scan dengan AI tiruan, keluar saat scan berjalan, lalu melanjutkannya.
- Semua tes yang sudah ada tetap lulus, dan versi proyek diuji sekali lagi.
- Uji terakhir oleh satu programmer di PC-nya sendiri. Penulis tidak punya PC bersih untuk ini.

## 12. Diserahkan kepada pembuat

Jenis kompresi, pustaka ikon di dekat jam, cara menandai build `.exe`, cara mengenali dan menutup HUNTR yang sudah menyala, pembagian modul, dan batas ukuran `huntr.log`.
