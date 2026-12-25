# 09 — Logika Bisnis & Race Condition (OWASP WSTG-BUSL)
Tujuan: Cari celah pada alur bertahap, perpindahan status, dan permintaan bersamaan.
Daftar periksa:
1. Melompati alur: panggil endpoint langkah terakhir (misalnya setujui/verifikasi/kirim) langsung tanpa menyelesaikan langkah sebelumnya.
2. Manipulasi angka/batas: uji jumlah negatif, harga nol, bilangan sangat besar, atau perpindahan status yang tidak sah (misalnya mengubah status aduan sendiri menjadi `approved`/`closed`).
3. Race condition TOCTOU: pakai `race_http` (5–15 permintaan yang byte terakhirnya serempak) pada kupon sekali pakai, batas suara/suka, pemindahan saldo, atau pencegah kiriman ganda.
4. Pastikan dampaknya terukur (misalnya "5 dari 10 permintaan bersamaan berhasil untuk aksi sekali pakai").
