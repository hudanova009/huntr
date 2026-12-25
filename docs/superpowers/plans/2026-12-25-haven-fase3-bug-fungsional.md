# Fase 3 — Jenis Temuan "Bug Fungsional" (Implementation Plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Temuan dapat bertipe "Kerentanan" (keamanan) atau "Bug Fungsional" (fungsional), ditampilkan terpisah/terfilter di halaman Hasil & Perbaikan, memakai ulang infra patch red/green approve-gated yang sama.

**Architecture:** Tambah kolom `finding_type` pada tabel findings (default 'keamanan'). Metode `create_functional_bug` menyisipkan tipe 'fungsional'. Infra patch (generate/apply/rollback) sudah berbasis finding_id → berlaku untuk kedua tipe tanpa perubahan. UI: filter tipe + badge + pelabelan kontekstual untuk bug fungsional.

**Tech Stack:** Rust (rusqlite), Angular 22 + vitest.

**Spec:** `docs/superpowers/specs/2026-12-25-haven-autotest-remediation-design.md` (Fase 3)

## Global Constraints

- Patch tetap approve-gated (apply = aksi eksplisit) untuk kedua tipe.
- `create_finding` lama tetap menghasilkan tipe 'keamanan' (lewat default kolom) — tanpa perubahan signature.
- Branch `aptiscan`; commit diakhiri `Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>`.

## Review Focus

- Finding lama (sebelum migrasi) tanpa finding_type → terbaca sebagai 'keamanan' (default kolom NOT NULL DEFAULT). → diuji Task 1.
- Filter UI 'fungsional' saat tak ada bug fungsional → tampil state kosong, bukan error. → diuji Task 2.
- Patch bisa dibuat untuk bug fungsional (finding_id apa pun) — tombol sama muncul. → tercakup struktur kartu Task 2.
- Serialisasi finding_type ada di JSON API findings. → diuji implisit Task 1 (struct field) + Task 2 (stub).

---

### Task 1: DB — kolom `finding_type` + `create_functional_bug`

**Files:**
- Modify: `src/db/mod.rs` (skema, struct, map_finding, SELECTs, metode baru)
- Test: `src/db/mod.rs` (modul tes)

**Interfaces:**
- Produces: `FindingRecord.finding_type: String`; `create_functional_bug(exploration_id, node_id, name, summary, poc, measured_impact, remediation, severity) -> Result<FindingRecord>`.

- [ ] **Step 1: Tes gagal**

```rust
#[test]
fn test_finding_type_defaults_and_functional_bug() {
    let db = Database::open_in_memory(SecretBox::from_bytes([5u8; 32])).unwrap();
    let task = db.create_task("App","s","g",&[("domain".into(),"e.com".into())],true,false,false).unwrap();
    let sec = db.create_finding(task.id, None, "SQLi", "SQLi", "High", "high", "executed", "sum", "poc", "impact", "fix").unwrap();
    assert_eq!(sec.finding_type, "keamanan");
    let bug = db.create_functional_bug(task.id, None, "Approve gagal", "Diharapkan tersimpan; nyatanya 500", "1. buka /x", "", "Perbaiki handler", "Medium").unwrap();
    assert_eq!(bug.finding_type, "fungsional");
    assert_eq!(db.list_findings(Some(task.id)).unwrap().len(), 2);
}
```

- [ ] **Step 2: Run → GAGAL** (`cargo test test_finding_type_defaults`), field/method belum ada.

- [ ] **Step 3: Implementasi**
  - Skema findings: tambah `finding_type TEXT NOT NULL DEFAULT 'keamanan'` (setelah `report_md`).
  - `FindingRecord`: tambah `pub finding_type: String`.
  - Tiga SELECT (`get_finding`, 2× `list_findings`): tambahkan `, finding_type` di AKHIR daftar kolom; `map_finding`: `finding_type: r.get(17)?`.
  - `create_functional_bug`: INSERT eksplisit menyertakan `finding_type='fungsional'`, `proof_basis='functional-test'`, `vuln_class=''`.

- [ ] **Step 4: Run → LULUS** + `cargo test` penuh.

- [ ] **Step 5: Commit**

```bash
git add src/db/mod.rs
git commit -m "feat(db): finding_type column + create_functional_bug

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 2: UI — filter tipe + penyajian Bug Fungsional

**Files:**
- Modify: `web/src/app/api/haven-api.ts` (`FindingRecord.finding_type`)
- Modify: `web/src/app/pages/findings/findings.html` + `findings.ts` (filter + badge + label kontekstual)
- Test: `web/src/app/pages/findings/findings.spec.ts`

**Interfaces:**
- Consumes: `FindingRecord.finding_type`.
- Produces (kontrak markup tes): tombol filter berteks `Kerentanan` dan `Bug Fungsional`; signal `typeFilter`; daftar terfilter `filteredFindings()`; kartu bug fungsional memuat teks `Bug Fungsional`.

- [ ] **Step 1: Tes gagal** — tambah ke `findings.spec.ts`. Perbarui stub `FINDING` agar punya `finding_type: 'keamanan'`, dan tambah tes yang menyuntik dua temuan (satu 'keamanan', satu 'fungsional') lalu:

```ts
it('memfilter temuan berdasarkan tipe', async () => {
  const el = await renderTwo(); // helper: listFindings → 2 temuan beda tipe
  expect(el.textContent).toContain('Bug Fungsional');
  const btn = Array.from(el.querySelectorAll('button')).find(b => b.textContent?.includes('Bug Fungsional'));
  expect(btn).toBeTruthy();
});
```

- [ ] **Step 2: Run → GAGAL** (`cd web && npx ng test --watch=false`).

- [ ] **Step 3: Implementasi**
  - `haven-api.ts`: `FindingRecord` tambah `finding_type: string`.
  - `findings.ts`: signal `typeFilter = signal<'all'|'keamanan'|'fungsional'>('all')`; computed/method `filteredFindings()` memfilter `findings()` by tipe; ganti `@for (f of findings())` → `filteredFindings()`.
  - `findings.html`: baris tombol filter (Semua / 🛡️ Kerentanan / 🐞 Bug Fungsional); di kepala kartu tambah pill tipe (`f.finding_type === 'fungsional' ? '🐞 Bug Fungsional' : '🛡️ Kerentanan'`); untuk fungsional, label seksi kontekstual (`Penjelasan`→`Perilaku (diharapkan vs aktual)`, `Bukti (PoC)`→`Langkah reproduksi`).

- [ ] **Step 4: Run → LULUS** (`ng test`) + `npm run build`.

- [ ] **Step 5: Commit**

```bash
git add web/src/app/api/haven-api.ts web/src/app/pages/findings/findings.html web/src/app/pages/findings/findings.ts web/src/app/pages/findings/findings.spec.ts
git commit -m "feat(ui): finding type filter + functional-bug presentation

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

## Penutup
`cargo test` + `ng test` hijau. Bug fungsional nyata mulai muncul setelah Fase 4 (penyusun peta-uji) dibangun; Fase 3 menyiapkan model + tampilannya. Review subagent seluruh branch di akhir semua fase.
