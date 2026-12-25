# 03 — Login & Pengelolaan Sesi (OWASP WSTG-ATHN & WSTG-SESS)
Tujuan: Uji alur login, cookie sesi, token JWT, dan pemulihan kata sandi.
Daftar periksa:
1. Mulai dari `list_task_credentials`, lalu pakai `auth_login` atau `browser_navigate`/`browser_fill`/`browser_click` untuk mendapat sesi login sungguhan bagi setiap peran uji.
2. Periksa cookie sesi: `HttpOnly`, `Secure`, atau `SameSite` yang hilang, ID sesi yang mudah ditebak, atau session fixation (ID sesi tidak berubah sebelum dan sesudah login).
3. Bila memakai JWT: buka header/payload, uji `alg: none`, penghapusan tanda tangan, rahasia HMAC yang lemah, injeksi `kid`, dan token kedaluwarsa yang masih diterima.
4. Uji cara melewati login (SQLi di form login, tipe data kata sandi berupa array/kosong, manipulasi jawaban) dan ketiadaan pembatasan percobaan atau penguncian akun.
5. Periksa reset kata sandi dan OTP: kebocoran token, host header poisoning, atau token reset yang bisa dipakai ulang.
6. Pastikan logout benar-benar mematikan sesi/token di server.
