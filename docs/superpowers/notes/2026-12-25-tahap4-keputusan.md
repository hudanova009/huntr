# Tahap 4: keputusan yang diambil saat pengerjaan

Rencana: `docs/superpowers/plans/2026-12-25-haven-website-tahap4-scan-bersamaan.md`. Setiap baris: keputusan, alasannya, lalu akibatnya bila ternyata tidak cocok. Semuanya bisa diubah.

## Batas scan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Satu daftar dipakai untuk menghitung tempat dan untuk menu "Scan aktif". | Yang memakai tempat harus selalu terlihat. | Tidak ada. |
| Setelah HAVEN menyala ulang, dipilih dulu scan mana yang lanjut, baru dijalankan. | Kalau dilanjutkan satu per satu, scan saling menolak. | Scan yang tidak muat dijeda. |
| Alamat API lama `POST /tasks` menolak bila tempat penuh dan tidak meninggalkan scan kosong. | Sama dengan tombol "Mulai Scan". | Skrip lama mendapat pesan galat, bukan scan yang tidak pernah berjalan. |
| "Scan ulang" tetap bisa ditekan saat tempat penuh. | Dialognya menjelaskan scan mana yang berjalan dan menaut ke Pengaturan. | Satu klik tambahan. |
| Pilihan batas berdiri sendiri di tab Kecepatan. | Kecepatan kembali ke bawaan setelah menyala ulang, batas ini tidak. | Tidak ada. |

## Saat AI sibuk

| Keputusan | Alasan | Akibat |
|---|---|---|
| Penyusunan tujuan dicoba terus selama AI hanya sibuk. | Tanpa tujuan, scan berakhir terlalu cepat. | Scan menunggu di "Menyusun tujuan" sampai AI menjawab. |
| Verifikasi dicoba paling banyak 20 kali, berjarak 30 detik, lalu berakhir dan menyebutkan sebabnya. | Verifikasi memakai tempat, jadi tidak boleh menunggu selamanya. | Bila AI mati lebih lama, sisa temuan belum diverifikasi. |
| Penolakan AI yang ditulis di dalam jawaban "200 OK" dianggap penolakan. | Kalau tidak, scan selesai tanpa menguji apa-apa. | Tidak ada. |

## Setelah HAVEN dimatikan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Permintaan persetujuan yang tertinggal ditutup saat HAVEN menyala. | Tidak ada lagi yang menunggunya, tetapi tetap tampil selamanya. | AI bertanya lagi bila masih perlu. |
| Verifikasi yang terputus dilanjutkan berdampingan. | Yang kedua tidak perlu menunggu yang pertama. | Tidak ada. |
| Scan yang sudah dihapus tidak boleh mengakses apa pun lagi. | Batas alamatnya ikut terhapus. | Tidak ada. |

## Data antar-scan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Jawaban website yang diingat hanya berlaku untuk scan dan login yang sama. | Halaman admin milik satu scan bisa terbaca sebagai "terbuka tanpa login" di scan lain. | Sedikit lebih banyak permintaan ke website. |
| Setiap scan punya folder sementara sendiri untuk perintah shell. | File login dua scan bisa saling menimpa. | File itu hilang setelah HAVEN menyala ulang. |

## Tampilan

| Keputusan | Alasan | Akibat |
|---|---|---|
| Menu "Scan aktif" ikut diperbarui setiap kali Anda menekan tombol di halaman. | Agar tidak menunggu 5 detik. | Satu permintaan kecil tambahan per klik. |
| Saat HAVEN tidak bisa dihubungi, menu menampilkan "–" dan "HAVEN belum menjawab." | Angka 0 akan terbaca seolah semuanya selesai. | Tidak ada. |
| Di layar ponsel, "Beranda" dan sebagian tulisan di bagian atas disembunyikan. | Agar "Scan #5" tetap terbaca. | Kembali ke Beranda lewat logo. |
| Hasil verifikasi ditulis di halaman Progres. | Sebabnya dulu tidak terlihat di mana pun. | Tidak ada. |
| Logo baru diambil dari `HAVEN.logo.png` milik Anda. | Permintaan Anda. | Logo lama masih ada di riwayat Git. |

## Yang sengaja dibiarkan

| Keputusan | Akibat |
|---|---|
| Uji ulang perbaikan tidak memakai tempat dan tidak tampil di menu. | Uji ulang bisa berjalan di samping dua scan. |
| Dua HAVEN dengan folder data yang sama tidak didukung. | Keduanya akan mengerjakan scan yang sama. |
| Sesi browser setiap scan tetap terbuka sampai HAVEN dimatikan. | Pemakaian memori naik setelah banyak scan. |
| Verifikasi tetap dibatasi 8 giliran AI, juga setelah menunggu. | Bila temuannya banyak, sebagian bisa belum diverifikasi. |
| Beranda baru tahu ada scan yang dimulai di tab lain setelah dimuat ulang. | Menu "Scan aktif" langsung tahu. |
| Daftar tahap bisa menulis "Memetakan halaman" saat menu menulis "Menguji". | Sedikit membingungkan. |
| Jeda dan selesai dalam waktu yang nyaris bersamaan bisa memulai dua verifikasi. | Temuan diperiksa dua kali. |

## Hal kecil yang ditunda

- Pesan "tempat penuh" juga menyarankan jeda atau selesai saat semua scan sedang diverifikasi, padahal saat itu hanya bisa menunggu atau mengubah batas.
- Uji fungsi (bawaan mati) tampil sebagai "Selesai 100%" walau masih memakai tempat.
- Alamat API lama `POST /tasks` meninggalkan website kosong bila scannya ditolak.
- Permintaan yang ditutup saat HAVEN menyala masih bisa ditandai "disetujui" dari halaman lama yang belum dimuat ulang. Tidak ada yang dijalankan.
- Scan yang dijeda karena HAVEN menyala ulang tidak menyebutkan sebabnya.
- Menu "Scan aktif" tidak menghitung perbaikan yang gagal.
- HAVEN tidak mau menyala bila folder `keys` tidak ikut dipindahkan bersama database, dan pesannya belum menyebut cara memperbaikinya.
- Alamat `git clone` di README masih GitHub, padahal repo itu belum ada.
