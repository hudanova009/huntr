# 02 — Keamanan Konfigurasi & Pemasangan (OWASP WSTG-CONF)
Tujuan: Temukan pengaturan server, header, CORS, dan framework yang tidak aman.
Daftar periksa:
1. Periksa header keamanan: `Strict-Transport-Security`, `Content-Security-Policy`, `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`.
2. Uji CORS dengan mengirim `Origin: https://evil.example`, lalu lihat apakah `Access-Control-Allow-Origin` memantulkan origin sembarang bersama `Access-Control-Allow-Credentials: true`.
3. Uji metode HTTP lain (`OPTIONS`, `PUT`, `DELETE`, `TRACE`, `PATCH`) dan header pengganti metode (`X-HTTP-Method-Override`, `X-Original-URL`).
4. Kirim masukan rusak yang tidak berbahaya untuk melihat apakah stack trace, SQL, atau mode debug framework bocor (`APP_DEBUG=true`).
5. Laporkan hanya konfigurasi yang dampaknya bisa dibuktikan atau menjadi bagian dari rangkaian serangan.
