# 01 — Pemetaan & Pengumpulan Informasi (OWASP WSTG-INFO)
Tujuan: Petakan seluruh permukaan serangan target, tetap di dalam lingkup yang diizinkan.
Daftar periksa:
1. Periksa header jawaban halaman utama (`Server`, `X-Powered-By`, `Set-Cookie`, `CSP`, `CORS`).
2. Cek `/robots.txt`, `/sitemap.xml`, `/.well-known/security.txt`, `/swagger.json`, `/openapi.json`, `/api-docs`.
3. Untuk aplikasi SPA (Angular/React/Vue), ambil bundle `<script src="...">` (atau pakai `browser_navigate` + `browser_snapshot`) untuk menemukan rute tersembunyi `/api/*`, `/admin/*`, dan rute internal lain.
4. Coba berkas sensitif yang mungkin terbuka: `/.env`, `/.git/HEAD`, `/backup.zip`, `/phpinfo.php`, `/actuator/env`, `/debug`.
5. Catat setiap domain, layanan, dan endpoint yang ditemukan dengan `insert_assets`.
