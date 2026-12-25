# Tahap 3: keputusan yang diambil saat pengerjaan

Rencana: `docs/superpowers/plans/2026-12-25-huntr-website-tahap3-perbaikan-otomatis.md`. Setiap baris: keputusan, alasannya, lalu akibatnya bila ternyata tidak cocok. Semuanya bisa diubah.

## Scan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Jeda, selesaikan, dan hapus menghentikan AI seketika. | Dua scan satu website tidak boleh bekerja bersamaan. | Langkah yang sedang berjalan diulang setelah "Lanjutkan". |
| Putaran yang mencapai tujuan atau mendapat petunjuk Anda dihitung "ada kemajuan". | Kalau tidak, scan berakhir terlalu cepat. | Scan bisa berjalan beberapa putaran lebih lama. |
| AI yang dihentikan karena mengulang-ulang dihitung "tidak menemukan apa-apa". | Kalau tidak, scan tidak pernah selesai. | Belum terlihat ada. |
| Uji fungsi (bawaan mati) tidak berjalan pada scan yang dijeda. | Browser uji dipakai bersama. | Tidak ada. |
| Permintaan izin dari scan yang berhenti ditutup sebagai "tidak dijawab". | Tidak ada lagi yang menunggunya. | AI bertanya lagi setelah "Lanjutkan". |
| Setelah HUNTR menyala ulang, per website hanya scan terbaru yang lanjut. | Versi lama mengizinkan beberapa sekaligus. | Scan yang lebih lama dijeda. |
| "Selesaikan scan" yang ditekan dua kali ditolak pada kali kedua. | Agar jelas scan sudah selesai. | Tidak ada. |
| "Lanjutkan" dan "Selesaikan scan" nonaktif saat scan lain website itu berjalan. | Keduanya memakai browser uji yang sama. | Tunggu scan lain selesai. |
| Database disalin otomatis sebelum struktur baru dipasang. | Bisa kembali bila ada masalah. | Satu file `.bak` tambahan. |
| Verifikasi, uji fungsi, dan perbaikan tidak mengurangi batas AI untuk pencarian saat scan dilanjutkan. | Pencarian tidak boleh habis jatah karena perbaikan. | Pemakaian total bisa melewati batas sebesar bagian itu. |

## Batas alamat

| Keputusan | Alasan | Akibat |
|---|---|---|
| Alamat tanpa port mengizinkan port 80 dan 443. | Kebanyakan website memindahkan pengunjung dari http ke https. | Port bawaan yang satunya ikut diuji. |
| Alamat HUNTR sendiri selalu ditolak, juga saat Turbo. | AI bisa mengonfirmasi perbaikan lewat API HUNTR. | HUNTR tidak bisa menscan dirinya sendiri. |
| Pengalihan ke host lain, beberapa alamat dalam satu perintah, dan `file://` ikut diperiksa. | Semuanya jalan memutar melewati batas yang sama. | Beberapa permintaan izin tambahan. |
| Tidak ada kunci rahasia pada API HUNTR; perintah shell yang menyebut port HUNTR ditolak. | Shell AI berjalan dengan hak pengguna Anda, jadi bisa membaca kunci apa pun. | Shell yang menyamarkan angka port masih bisa lolos. Penutupnya: aturan "tanya" untuk `bash_exec` dan Turbo mati. |
| Perintah yang menyebut 8787–8789 untuk hal lain juga ditolak. | HUNTR tidak bisa membedakannya. | Target di port itu hanya bisa diuji lewat alat web, bukan shell. |

## Perbaikan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Layanan AI yang tidak bisa dihubungi dianggap "sibuk": perbaikan menunggu, bukan gagal. | AI lokal sering dinyalakan belakangan. | Dengan alamat AI yang salah, antrean menunggu sampai dibetulkan. |
| Menjeda scan atau antrean menghentikan perbaikan yang sedang dibuat. | Scan yang dijeda tidak boleh memakai AI. | Perbaikan itu dimulai lagi dari awal. |
| Mengatur folder kode langsung menyiapkan perbaikan untuk temuan scan terbaru. | Temuan lama tidak tertinggal tanpa perbaikan. | AI terpakai tanpa klik setelah folder diatur. |
| Folder atau server yang tidak terbaca langsung dinyatakan gagal beserta sebabnya. | AI tidak perlu mencari sia-sia. | Satu koneksi SSH tambahan per perbaikan. |
| Temuan "Bukan celah", diabaikan, atau sudah diperbaiki dilewati antrean. | Tidak ada yang membutuhkannya. | Tidak ada. |
| Alasan AI saat satu perbaikan menutup beberapa temuan ikut ditampilkan. | Anda bisa menilai apakah alasannya masuk akal. | Tidak ada. |
| "Siapkan perbaikan lain" selalu membuat yang baru. | Anda baru saja menolak yang ada. | Bisa muncul dua usulan mirip. |
| Usulan yang sudah disisihkan tidak dipakai lagi walau kodenya cocok kembali. | Penggantinya sudah disiapkan. | Anda menilai usulan yang baru. |
| Pemeriksaan usulan lain yang gagal hanya dicatat. | File sudah berubah dengan benar. | Usulan yang tidak cocok baru ketahuan saat dikonfirmasi, dan ditolak. |
| Bila perbaikan sudah ada di kode, Anda tetap bisa meminta yang lain. | Perbaikan pertama bisa saja tidak mempan. | Tidak ada. |
| "2 dari 5 disiapkan" hanya menghitung yang siap; yang gagal disebut terpisah. | Agar angkanya jujur. | Tidak ada. |
| Temuan yang sudah ditutup tidak menampilkan bagian perbaikan. | Lebih tenang dibaca. | Usulannya terlihat lagi setelah "Buka lagi". |

## Uji ulang

| Keputusan | Alasan | Akibat |
|---|---|---|
| "Sudah tertutup" hanya bila serangannya benar-benar dikirim, gagal, dan halamannya masih berfungsi. | Kata AI saja tidak cukup. | Lebih sering "Tidak pasti". |
| Yang dicocokkan: metode, alamat, nama isian, dan tanda serangan. Header dan peran login tidak. | Keduanya tidak selalu tercatat. | Serangan yang hanya ada di header atau peran masih bergantung pada kata AI. |
| Bukti tanpa alamat selalu "Tidak pasti". | Tidak ada yang menunjukkan serangannya diulang. | Bug fungsional semacam itu Anda coba dan tandai sendiri. |
| Perbaikan untuk beberapa temuan diuji dengan semua serangannya. | "Terbukti" berlaku untuk semuanya. | Satu serangan yang masih berhasil membuat semuanya tetap terbuka. |
| Hasil "Masih terbuka" mencabut bukti lama; membatalkan perbaikan membuka lagi temuannya. | Status tidak boleh lebih baik dari kenyataan. | Tidak ada. |
| Scan baru menghentikan uji ulang; uji ulang paling lama 15 menit. | Browser uji dipakai bersama. | Uji ulangnya Anda mulai lagi. |
| Jawaban halaman yang tersimpan dilupakan sebelum uji ulang. | Jawaban lama bisa menyesatkan. | Beberapa permintaan terulang. |

## Perbandingan antar-scan

| Keputusan | Alasan | Akibat |
|---|---|---|
| "Bukan celah" dan "Abaikan" terbawa hanya bila tempat, jenis, dan isiannya sama. Untuk jenis yang luas (akses, login, pengaturan, informasi, logika, fungsional) namanya juga harus mirip. | Celah yang tersembunyi karena keliru lebih berbahaya. | Kadang Anda menekan "Bukan celah" lagi. |
| Kartunya menyebut di scan mana keputusan itu dibuat. | Agar bisa diperiksa. | Tidak ada. |
| Usulan perbaikan lama dipakai lagi dengan pencocokan yang lebih longgar. | Anda tetap memutuskannya sendiri. | Bisa muncul usulan untuk celah tetangga di alamat yang sama. |
| Pembanding adalah scan selesai terakhir dengan jenis yang sama, juga bila diselesaikan lebih awal. | Begitu bunyi desainnya. | Setelah scan singkat, lebih banyak temuan berlabel "Baru". |
| Temuan yang diabaikan dan duplikat tidak masuk "Tidak muncul lagi". | Itu bukan kabar baru. | Tidak ada. |
| Perbaikan di scan lama hanya bisa dibatalkan atau diuji ulang. | Scan yang lebih baru sudah dimulai. | Scan lama yang dilanjutkan memberi temuan tanpa perbaikan. |
| Perbandingan tampil di Ringkasan, Temuan, dan laporan, bukan di Beranda atau Riwayat. | Rencana tidak menyebut teks untuk keduanya. | Satu klik untuk membandingkan scan lama. |
| Laporan CSV berisi satu baris untuk tiap temuan yang tidak muncul lagi, bertanda `gone`. | Agar CSV lengkap. | Saat menghitung baris, perhatikan kolom itu. |

## Hal kecil yang ditunda

- HUNTR tidak memeriksa header `Host`, sehingga website jahat dengan trik DNS (DNS rebinding) bisa menjangkau API-nya dari browser Anda. Sudah ada sebelum tahap ini.
- Petunjuk untuk AI tetap berlaku sampai scan selesai, jadi setelah ada petunjuk, AI perencana tidak lagi masuk mode hemat. Sudah ada sebelum tahap ini.
- Pada percakapan panjang, AI lupa langkah awalnya karena riwayat dipendekkan untuk layanan gratis. Akibat terburuk saat uji ulang: "Tidak pasti".
- Pembantu browser dari versi lama tetap dipakai bila masih menyala saat HUNTR diperbarui. Hentikan proses `node server.mjs` milik HUNTR saat memperbarui.
