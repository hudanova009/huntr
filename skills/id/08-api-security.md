# 08 — Uji Keamanan API (OWASP API Security Top 10)
Tujuan: Periksa API REST dan GraphQL secara sistematis.
Daftar periksa:
1. API1 (BOLA) & API5 (BFLA): jalankan `identity_diff` antarperan pada semua endpoint `/api/*`.
2. API3 (BOPLA / data berlebihan): periksa jawaban JSON untuk hash kata sandi, token internal, NIK/data pribadi, atau field admin tersembunyi yang bocor; uji mass assignment pada endpoint tulis.
3. API4 (pemakaian sumber daya tanpa batas): uji halaman berukuran besar (`?limit=999999`) dan OTP/SMS/login tanpa pembatasan percobaan.
4. API7 (SSRF): uji field yang menerima alamat (webhook, URL avatar, pembuat PDF, impor lewat URL) dengan alamat internal atau alamat panggilan balik dari `oob_allocate`.
5. GraphQL: periksa kueri introspection, penyalahgunaan batching, dan izin per field.
