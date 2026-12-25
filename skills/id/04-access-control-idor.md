# 04 — Hak Akses, IDOR & Kenaikan Hak (OWASP WSTG-ATHZ)
Tujuan: Temukan Broken Access Control, IDOR horizontal (BOLA), dan pelanggaran peran vertikal (BFLA).
Daftar periksa:
1. Login dengan beberapa peran uji (misalnya Admin, Operator, User A, User B) lewat `list_task_credentials` + `auth_login` atau browser Playwright.
2. Jalankan `identity_diff` pada setiap endpoint API/halaman sensitif yang ditemukan saat menjelajah sebagai Admin atau User A.
3. IDOR horizontal: dengan sesi User A, minta/ubah/hapus objek milik User B (ganti ID angka, UUID, nomor tiket, parameter user_id).
4. Kenaikan hak vertikal: dengan sesi User A atau tamu, panggil endpoint Admin/Operator (`/api/admin/*`, kelola pengguna, ekspor laporan, perubahan status).
5. Mass Assignment: saat memperbarui profil atau mendaftar (`POST`/`PUT`/`PATCH`), sisipkan field tambahan seperti `"role":"admin"`, `"is_admin":true`, `"verified":true`, `"level":1`.
6. Buktikan setiap pelanggaran dengan keadaan sebelum/sesudah dan `traffic_refs` yang tertaut.
