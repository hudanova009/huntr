# 07 — Unggah, Unduh & Path Traversal (OWASP WSTG-BUSL / INPV)
Tujuan: Uji pembatasan unggahan, pengunduhan berkas, dan penelusuran direktori.
Daftar periksa:
1. Unggahan tanpa batas: coba unggah `.php`, `.phtml`, `.svg` (berisi skrip XSS), `.html`, ekstensi ganda (`shell.php.jpg`), null byte, dan `Content-Type: image/jpeg` palsu.
2. Periksa apakah berkas unggahan tersimpan di dalam webroot dan bisa dijalankan atau tampil langsung (`Content-Disposition` tidak ada).
3. Path Traversal / LFI: uji `../../etc/passwd`, `..\windows\win.ini`, dan `%2e%2e%2f` pada pengunduhan berkas, pratinjau lampiran, atau parameter template (`file=`, `path=`, `doc=`).
4. IDOR lampiran: periksa apakah lampiran pribadi bisa diunduh langsung lewat alamatnya tanpa izin.
