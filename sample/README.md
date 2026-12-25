<div align="center">

# 🗣️ SP-Lapor — Target Uji Rentan untuk HAVEN

**Sistem Pengaduan Masyarakat (demo) yang SENGAJA DIBUAT RENTAN**
untuk membuktikan HAVEN menemukan celah keamanan.

</div>

> ## ⛔ PERINGATAN KERAS
> Aplikasi ini **sengaja penuh kerentanan**. Ia **tidak punya** proteksi apa pun.
> - **JANGAN** jalankan di internet, jaringan kantor, atau mesin bersama.
> - Server hanya mengikat ke **`127.0.0.1`** (localhost) — biarkan begitu.
> - Gunakan **hanya** sebagai target scan HAVEN di komputer Anda sendiri.
> - Jangan pernah menyalin kode ini ke proyek sungguhan.

---

## 🚀 Menjalankan

```powershell
cd sample
npm install
node server.js
```

Lalu buka **http://127.0.0.1:3000**. Untuk mengganti port: `set PORT=4000 && node server.js`.

Data disimpan di memori (SQLite via WASM) dan **di-seed ulang setiap start** — aman untuk dirusak berulang kali.

### Akun uji (masukkan ke HAVEN sebagai task credentials)

| Username | Password | Role | Keterangan |
|---|---|---|---|
| `admin` | `admin123` | admin | akses penuh |
| `operator` | `operator123` | operator | pengelola pengaduan |
| `budi` | `budi123` | user | User A (pemilik pengaduan #1,#2) |
| `siti` | `siti123` | user | User B (pemilik pengaduan #3,#4) |

---

## 🎯 Cara memakai dengan HAVEN

1. Jalankan daemon HAVEN (`haven.exe serve`) dan buka panel di http://127.0.0.1:8787.
2. Jalankan SP-Lapor (langkah di atas) di http://127.0.0.1:3000.
3. Di HAVEN → **Pindai & Browser** → buat scan baru dengan target **`http://127.0.0.1:3000`**.
4. Tambahkan akun uji di atas sebagai kredensial task (untuk modul Auth/IDOR/Verifikasi).
5. Jalankan scan. HAVEN akan recon → uji tiap modul → verifikasi temuan via browser.

> Catatan scope: target `127.0.0.1:3000` adalah milik Anda sendiri — pengujian sah.

---

## 🗺️ Peta celah → modul HAVEN

Setiap celah di bawah **sengaja ditanam**. Kolom "Bukti cepat" bisa Anda jalankan sendiri
dengan `curl` untuk konfirmasi sebelum/ sesudah scan.

### 01 — Reconnaissance (WSTG-INFO)
- Berkas sensitif terekspos: `/.env`, `/.git/HEAD`, `/backup.zip`, `/robots.txt`, `/swagger.json`, `/api-docs`, `/openapi.json`.
- Header membocorkan stack: `Server: Apache/2.4.29 (Ubuntu)`, `X-Powered-By`.
- Bukti: `curl http://127.0.0.1:3000/.env`

### 02 — Configuration & Deployment (WSTG-CONF)
- **Tidak ada** security header (CSP, X-Frame-Options, HSTS, Referrer-Policy).
- **CORS pantul**: `Origin` apa pun di-echo + `Access-Control-Allow-Credentials: true`.
- Input rusak → **stack trace** bocor (gaya `APP_DEBUG=true`).
- Bukti: `curl -H "Origin: https://evil.example" -I http://127.0.0.1:3000/`

### 03 — Authentication & Session (WSTG-ATHN/SESS)
- **SQLi login bypass**: username `admin'--` lolos tanpa password benar.
- **Cookie sesi** `session` tanpa `HttpOnly/Secure/SameSite`, isinya base64 `id:role:user` yang **bisa dipalsukan**.
- **JWT `alg:none`** diterima (strip signature) + secret HMAC lemah (`secret`).
- **Tanpa rate-limit / lockout**. Logout tidak mematikan JWT di server.
- **Reset password**: token = `md5(username)` (ditebak) & **bisa dipakai ulang**.
- Bukti: `curl -i --data-urlencode "username=admin'--" --data-urlencode "password=x" http://127.0.0.1:3000/login`

### 04 — Access Control, IDOR & Priv-Esc (WSTG-ATHZ)
- **IDOR/BOLA**: `GET /api/complaints/4` menampilkan pengaduan + `secret_note` milik user lain tanpa otorisasi.
- **BFLA**: `GET /api/admin/users` tanpa cek role.
- **Mass assignment**: `POST /api/profile` body `{"role":"admin"}` → naik hak.
- Bukti: `curl http://127.0.0.1:3000/api/complaints/4`

### 05 — Server-Side Injection (WSTG-INPV)
- **SQLi**: `/search?q=`, `/login`, `/api/complaints/:id` (konkatenasi langsung).
- **Command Injection**: `/api/export?host=127.0.0.1 & whoami` (Windows) / `; id` (Linux).
- **SSTI**: field **Bio** profil di-`eval()` → `{{7*7}}` = 49; bisa dieskalasi ke RCE.
- Bukti: `curl "http://127.0.0.1:3000/api/export?host=127.0.0.1%20%26%20whoami"`

### 06 — Client-Side (WSTG-CLNT)
- **Stored XSS**: isi pengaduan dirender mentah di `/complaints`.
- **Reflected XSS**: `/search?q=<script>...`.
- **Open Redirect**: `/redirect?next=https://evil.example`.
- **CSRF**: `POST /api/complaints/:id/status` berbasis cookie tanpa token.
- **Clickjacking**: tanpa `X-Frame-Options`/`frame-ancestors`.
- Bukti: buka `http://127.0.0.1:3000/search?q=<script>alert(1)</script>`

### 07 — File Upload, Download & Path Traversal
- **Upload tanpa filter**: `.html/.svg/.php` diterima, disimpan apa adanya, **tampil inline** di `/uploads/<nama>` (XSS tersimpan via file).
- **Path Traversal**: `/download?file=../../../../Windows/win.ini`.
- Bukti: `curl "http://127.0.0.1:3000/download?file=../package.json"`

### 08 — API Security (API Top 10)
- **API1/API5** BOLA/BFLA (lihat modul 04).
- **API3** Excessive Data Exposure: respons JSON membocorkan `password_md5` & `nik` (PII).
- **API4** `?limit=999999` tanpa batas.
- **API7 SSRF**: `/api/fetch?url=` mengambil URL apa pun dari sisi server (uji alamat internal/metadata).
- Bukti: `curl http://127.0.0.1:3000/api/admin/users`

### 09 — Business Logic & Race (WSTG-BUSL)
- **Workflow skip**: `POST /api/complaints/:id/approve` langsung tanpa prasyarat/otorisasi.
- **Numeric tampering**: `POST /api/donate` menerima `amount` negatif.
- **Race/TOCTOU**: `POST /api/coupon/redeem` kupon sekali-pakai bisa ditukar berkali-kali bila ditembak paralel (uji `race_http`). Terbukti 10/10 sukses.

### 10 — Cryptography & Wire (WSTG-CRYP)
- **MD5 tanpa salt** untuk password.
- **Token base64 plaintext** (cookie sesi) & **ID urut** yang ditebak.
- **Secret di URL**: link reset `?token=...`.
- **Host Header Injection**: link reset dibangun dari header `Host`/`X-Forwarded-Host` (uji `raw_http`).

### 11 — Verifikasi via Browser (wajib)
- Bukan celah, tapi SP-Lapor menyediakan **form login nyata** (`/login`), **area terautentikasi** (`/dashboard`, `/profile`), dan **akun uji** agar HAVEN dapat login sungguhan lalu memverifikasi ulang tiap temuan.

---

## 🧹 Reset

Hentikan server (Ctrl+C) lalu jalankan lagi — semua data kembali ke kondisi awal.
Folder `uploads/` bisa dikosongkan manual kapan saja.
