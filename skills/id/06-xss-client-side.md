# 06 — Serangan di Sisi Browser (XSS, CSRF, Open Redirect — OWASP WSTG-CLNT)
Tujuan: Temukan XSS (Reflected, Stored, DOM), CSRF, dan kepercayaan berlebihan pada sisi browser.
Daftar periksa:
1. Stored XSS: kirim payload penanda yang aman (misalnya `"><img src=x onerror=alert(1)>`) di form pengaduan, komentar, nama profil, atau judul, lalu pastikan tampil tanpa di-escape di halaman korban/admin (lewat `web_fetch` atau `browser_navigate`).
2. Reflected & DOM XSS: uji parameter pencarian, pesan galat, dan bagian hash alamat.
3. CSRF: periksa endpoint POST/PUT/DELETE yang memakai cookie; uji apakah permintaan tetap berhasil tanpa token CSRF atau dengan `Origin`/`Referer` yang dihapus atau dipalsukan.
4. Open Redirect: uji parameter `redirect`, `next`, `return_url`, `callback` dengan `https://evil.example` atau `//evil.example`.
5. Clickjacking: pastikan aksi sensitif tidak bisa dimuat dalam frame (`X-Frame-Options` / `frame-ancestors`).
