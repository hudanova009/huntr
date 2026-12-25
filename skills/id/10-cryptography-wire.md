# 10 — Kriptografi & Uji HTTP Mentah (OWASP WSTG-CRYP)
Tujuan: Periksa kelemahan kriptografi dan perbedaan tafsir HTTP antara proxy dan server.
Daftar periksa:
1. Periksa token, tautan reset, dan ID: keacakan yang lemah, urutan yang mudah ditebak, rahasia yang hanya di-base64, atau hash MD5/SHA1 tanpa salt.
2. Periksa data sensitif yang dikirim lewat HTTP biasa atau bocor di alamat (`?token=...`).
3. Pakai `raw_http` untuk menguji injeksi header Host, cache poisoning lewat `X-Forwarded-Host`, injeksi header CRLF, dan kejanggalan CL.TE/TE.CL pada reverse proxy.
