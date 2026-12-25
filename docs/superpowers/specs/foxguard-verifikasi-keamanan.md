# Verifikasi keamanan foxguard — "percaya + verifikasi"

Catatan hasil uji untuk postur keamanan v1 integrasi foxguard (lihat
`2026-12-25-huntr-foxguard-integrasi-design.md`, bagian "Keputusan keamanan").
Pendekatan: foxguard dijalankan apa adanya (biner prebuilt pihak ketiga,
0sec-labs/foxguard v0.15.0, Apache-2.0), **tanpa sandbox OS**, tetapi dengan
kontrol argumen + verifikasi empiris bahwa ia bersifat read-only dan offline.

Tanggal uji: 2026-12-26. Biner: foxguard v0.15.0 (Windows), dipin SHA-256
`c2266c2bffef463bdd436db825db9efedb8c07b79307089ffdc1b7921cb8b2dc`.

## Kontrol 1 — tak ada argumen jaringan (dikunci oleh tes)

HUNTR hanya pernah memanggil foxguard dengan subperintah + path root:

| subperintah | argumen |
|---|---|
| graph  | `graph --missing-guard <root>` |
| scan   | `--format json <root>` |
| secrets| `secrets --format json <root>` |

Tidak ada URL, host, `--url`, atau endpoint apa pun yang pernah diteruskan.
Dikunci oleh tes unit `foxguard::runner_tests::command_passes_only_subcommand_and_root`
(memastikan tiap subperintah tak memuat `http` maupun `--url`). foxguard
karenanya tak diberi tahu sasaran jaringan mana pun.

## Kontrol 2 — pembacaan terkurung pada root yang diberikan

Keluaran `graph` memuat field `root`, dan nilainya selalu sama persis dengan
path yang HUNTR berikan (mis. `root: "sample"`, `root: "web/src"`). foxguard
melaporkan — dan memindai — hanya pohon direktori root itu. HUNTR menurunkan
root dari sumber kode lokal website (lihat `resolve_code_source`). Path itu
divalidasi path-jail (`localfs::validate_root`) **saat operator menyimpannya**
di Atur website (handler `put_local_code`), bukan diperiksa ulang tiap kali
foxguard dijalankan; `seed_foxguard` memakai path tersimpan apa adanya.

## Kontrol 3 — verifikasi empiris: tidak ada koneksi keluar

foxguard dijalankan pada beban besar sambil koneksi TCP-nya (per-PID) diambil
sampelnya terus-menerus hingga proses selesai:

| beban | durasi | sampel | koneksi keluar (non-loopback) |
|---|---|---|---|
| `graph --missing-guard sample`       | <1 dtk | 1  | 0 |
| `graph --missing-guard web/src`      | <1 dtk | 1  | 0 |
| `graph --missing-guard web/node_modules` | 44 dtk | 86 | **0** |

Metode: `Start-Process` foxguard, lalu loop `Get-NetTCPConnection -OwningProcess
<pid>` (menyaring `127.0.0.1`/`::1`/`0.0.0.0`/`::`) setiap ~100 ms sampai
`HasExited`. Pada jalannya 44 detik (86 sampel) **tak satu pun** koneksi keluar
teramati. Ini bukti empiris bahwa foxguard beroperasi offline.

## Kontrol 4 — biner terpin (integritas)

Biner yang dijalankan diverifikasi SHA-256 terhadap pin (`deploy/foxguard.pin`,
field `sha256=`) bila jalur terpin dipakai (`locate_pinned`). Jalur eksplisit
lewat `HUNTR_FOXGUARD_PATH`/config dipakai hanya bila operator mengaturnya.

## Invarian produk — dugaan ≠ Temuan tanpa bukti luar

Semua keluaran statis masuk sebagai fakta `source:"static_analysis"`; dugaan
(`kind:"lead"`) berstatus `belum_terbukti` dan **tidak pernah** menjadi Temuan
dengan sendirinya. Promosi ke `terbukti` hanya terjadi saat sebuah Temuan hidup
yang direproduksi (`report_finding`) cocok dengan dugaan — dikunci oleh
`foxguard::correlate` dan tes `report_finding` → `confirm_leads`.

## Batasan yang diketahui

- Sampling koneksi berbasis polling; jendela koneksi <100 ms secara teoretis
  bisa luput. Kontrol 1 (tanpa argumen jaringan) adalah kontrol utama; Kontrol
  3 adalah penguat empiris, bukan sandbox.
- Tanpa sandbox OS, biner yang terkompromi (hash berbeda) bisa berperilaku lain;
  Kontrol 4 (pin SHA-256) memitigasi dengan menolak biner yang tak cocok pada
  jalur terpin.
