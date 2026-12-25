# 05 — Injeksi di Server (SQLi, NoSQLi, CMDi, SSTI, XXE — OWASP WSTG-INPV)
Tujuan: Temukan dan buktikan celah injeksi di server pada semua parameter yang dikendalikan pengguna.
Daftar periksa:
1. Daftar parameter query, field JSON, isian form, kolom cari/urut/saring, dan header khusus.
2. SQL Injection: uji pemancing galat sintaks (`'`, `"'`), berbasis boolean (`' OR '1'='1` lawan `' AND '1'='2`), dan berbasis waktu dengan rapi; buktikan data benar-benar terbaca atau login terlewati.
3. NoSQL Injection: uji operator JSON (`{"$ne": null}`, `{"$gt": ""}`) pada endpoint MongoDB/JSON.
4. OS Command Injection: uji pemisah perintah (`;`, `|`, `$(...)`) pada masukan ping/ekspor/PDF/nama berkas; pastikan lewat keluaran atau panggilan balik OOB (`oob_allocate`).
5. SSTI: uji `{{7*7}}`, `${7*7}`, `<%= 7*7 %>` pada field yang dirender template (email, PDF, nama profil).
6. XXE: uji entitas eksternal pada unggahan XML/SVG/DOCX atau endpoint SOAP.
