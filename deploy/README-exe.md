# HUNTR.exe — panduan untuk teman programmer

**English summary below.**

`HUNTR.exe` adalah satu berkas yang bisa langsung dijalankan. Tidak perlu Rust,
tidak perlu Node.js, tidak perlu folder proyek. Klik dua kali, HUNTR membuka
peramban ke panelnya sendiri dan menaruh ikon di tray. Data tersimpan di
`%LOCALAPPDATA%\HUNTR` (bukan di sebelah `.exe`).

## Memverifikasi berkas

Pemilik mengirim `HUNTR.exe` beserta **SHA-256**-nya. Cocokkan sebelum
menjalankan:

```powershell
certutil -hashfile HUNTR.exe SHA256
```

Kalau nilainya tidak sama persis, **jangan dijalankan** — mintalah berkas ulang.

## "Windows protected your PC" (SmartScreen)

Karena `HUNTR.exe` belum ditandatangani secara digital dan masih baru, Microsoft
SmartScreen mungkin menampilkan layar biru **"Windows protected your PC"**.
Ini normal untuk alat buatan sendiri. Setelah SHA-256 cocok:

1. Klik **More info** (Info selengkapnya).
2. Klik **Run anyway** (Tetap jalankan).

## Smart App Control (sebagian PC Windows 11)

Beberapa PC Windows 11 baru menyalakan **Smart App Control**, yang memblokir
semua exe tak bertanda tangan tanpa tombol "Run anyway". Pilihannya:

- Jalankan di PC lain yang Smart App Control-nya mati, **atau**
- Matikan Smart App Control (Settings → Privacy & security → Windows Security →
  App & browser control → Smart App Control). Perhatikan: mematikannya bersifat
  permanen sampai Windows dipasang ulang.

## Antivirus curiga

HUNTR adalah alat keamanan ofensif yang menjalankan Node.js dan mengendalikan
peramban, jadi antivirus kadang menandainya. Kalau berkasnya dikarantina:
pulihkan dari karantina dan tambahkan pengecualian untuk `HUNTR.exe` dan folder
`%LOCALAPPDATA%\HUNTR`. Lakukan ini hanya kalau SHA-256 sudah cocok.

## Kunci AI tidak ikut dibundel

`HUNTR.exe` **tidak** membawa kunci API AI, basis data, atau kunci enkripsi apa
pun. Saat pertama dibuka, tambahkan layanan AI Anda sendiri (Groq/Gemini/
OpenRouter) lewat panel — **Anda sendiri** yang memasukkan kuncinya. HUNTR tidak
pernah membaca `ANTHROPIC_API_KEY`/`OPENAI_API_KEY` dari lingkungan PC tanpa
diminta.

## Memindahkan data dari instalasi proyek (sekali saja, opsional)

Kalau sebelumnya Anda menjalankan HUNTR dari folder proyek dan ingin membawa
scan serta temuannya:

1. **Hentikan** HUNTR sepenuhnya (tutup dari tray; pastikan tidak ada yang jalan).
2. Salin folder `data\` dan `keys\` dari proyek ke `%LOCALAPPDATA%\HUNTR\`
   (sehingga menjadi `%LOCALAPPDATA%\HUNTR\data` dan `...\keys`).
   Jangan menimpa `data\` yang sudah ada di sana — pindahkan yang lama dulu.
3. Buka lagi `HUNTR.exe`.

> Catatan teknis: langkah ini otomatisnya ada di `pack::import_owner_data`, dipakai
> hanya atas permintaan eksplisit — HUNTR tidak pernah menyalin data sendiri.

## Kalau HUNTR tidak mau mulai

HUNTR menampilkan dialog yang menyebut penyebabnya. Catatan lengkap ada di
`%LOCALAPPDATA%\HUNTR\huntr.log`. Penyebab yang umum: folder data tidak bisa
ditulis (profil terkunci/roaming), atau kunci enkripsi (`keys\`) hilang padahal
basis data berisi rahasia (salin `keys\` juga, jangan hanya `data\`).

---

## English

`HUNTR.exe` is a single double-clickable file — no Rust, no Node.js, no project
folder. It opens your browser to its own panel and shows a tray icon. Data lives
in `%LOCALAPPDATA%\HUNTR`, never beside the exe.

- **Verify first.** The owner sends the file's SHA-256; check it with
  `certutil -hashfile HUNTR.exe SHA256` and do not run a mismatch.
- **SmartScreen** ("Windows protected your PC"): click *More info* → *Run anyway*
  once the hash matches — expected for an unsigned in-house tool.
- **Smart App Control** (some Windows 11 PCs) blocks unsigned exes outright; run
  on a PC without it, or turn it off (permanent until Windows is reinstalled).
- **Antivirus** may flag a security tool that drives Node and a browser; restore
  from quarantine and add an exclusion only after the hash matches.
- **No AI keys bundled.** Add your own AI service in the panel; you type the key.
- **Importing project data** (optional, once): stop HUNTR, copy the project's
  `data\` and `keys\` into `%LOCALAPPDATA%\HUNTR\` (don't overwrite an existing
  `data\`), then reopen. Automated by `pack::import_owner_data`, on request only.
- **Won't start?** A dialog names the cause; full details are in
  `%LOCALAPPDATA%\HUNTR\huntr.log`.
