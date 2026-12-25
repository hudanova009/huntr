# Fase 1 — Output Bahasa Indonesia + Rombak Kartu Temuan (Implementation Plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Membuat output agen HAVEN berbahasa Indonesia teknis dan merombak kartu temuan agar menjelaskan (penjelasan, dampak, bukti, perbaikan) dengan kontrol status yang didemosikan.

**Architecture:** Dua perubahan independen. (1) Backend Rust: satu direktif bahasa dipasang ke prompt agen lewat helper `localized()` di titik pemanggilan LLM. (2) Frontend Angular: template kartu temuan disusun ulang menjadi penjelasan-dulu, tombol status (Confirm/Fixed/False Positive) dipindah ke area sekunder. Tanpa perubahan skema DB.

**Tech Stack:** Rust (cargo test, bin crate), Angular 22 standalone + `@angular/build:unit-test` (vitest), TestBed.

**Spec:** `docs/superpowers/specs/2026-12-25-haven-autotest-remediation-design.md` (Fase 1)

## Global Constraints

- Tanpa perubahan skema DB pada Fase 1.
- `vuln_class` tetap kanonik (istilah OWASP, Inggris); hanya narasi yang di-Indonesia-kan.
- Direktif bahasa harus mempertahankan verbatim: payload, kode, perintah, header/status HTTP, dan nama baku kerentanan.
- Kontrol status temuan tetap berfungsi (fungsi `setStatus` tidak diputus), hanya dipindah visualnya.
- Branch kerja `aptiscan` (bukan `main`).
- Commit diakhiri: `Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>`.

## Review Focus

- Temuan lama dengan `measured_impact`/`poc`/`remediation` kosong: kartu tak boleh menampilkan seksi berlabel yang kosong atau tampak rusak. → diuji di Task 2 (kasus field kosong).
- Direktif terpasang ke KEEMPAT prompt terpakai (GOALS/PLANNER/WORKER/VERIFY), bukan sebagian; satu titik terlewat = output Inggris bertahan. → helper `localized()` diuji untuk keempat prompt dasar di Task 1; ketepatan wiring di `engine.rs` dijamin lewat review kode + build (bukan unit test).
- Kontrol status yang didemosikan tetap terpanggil (`setStatus(f,'confirmed'|'fixed'|'false_positive')`). → diuji di Task 2.
- Direktif tidak boleh memicu model menerjemahkan payload/kode/identifier (tak bisa diuji unit; ditinjau manual oleh reviewer).
- Teks `summary`/`poc` sangat panjang tidak merusak tata letak kartu (presentasional; ditinjau reviewer).

---

### Task 1: Direktif bahasa Indonesia pada prompt agen

**Files:**
- Modify: `src/agent/prompts.rs` (tambah `LANGUAGE_DIRECTIVE` + `localized()` + modul tes)
- Modify: `src/agent/engine.rs` (bungkus 4 titik pemanggilan prompt)
- Test: `src/agent/prompts.rs` (modul `#[cfg(test)]`)

**Interfaces:**
- Produces: `pub const LANGUAGE_DIRECTIVE: &str` dan `pub fn localized(base: &str) -> String` di `crate::agent::prompts`.
- Consumes: konstanta prompt yang sudah ada (`GOALS_PROMPT`, `PLANNER_PROMPT`, `WORKER_PROMPT`, `VERIFY_PROMPT`) dan `LlmPool::complete(.., system_prompt: &str, ..)`.

- [ ] **Step 1: Tulis tes yang gagal** di modul `#[cfg(test)]` pada `src/agent/prompts.rs`:

```rust
#[test]
fn localized_appends_indonesian_directive() {
    let p = localized(WORKER_PROMPT);
    assert!(p.starts_with(WORKER_PROMPT), "teks dasar harus dipertahankan");
    assert!(p.contains("Bahasa Indonesia"), "harus memuat direktif bahasa");
    assert!(p.len() > WORKER_PROMPT.len());
}

#[test]
fn localized_covers_every_live_prompt() {
    for base in [GOALS_PROMPT, PLANNER_PROMPT, WORKER_PROMPT, VERIFY_PROMPT] {
        let p = localized(base);
        assert!(p.starts_with(base));
        assert!(p.contains("Bahasa Indonesia"));
    }
}

#[test]
fn language_directive_preserves_verbatim_clause() {
    assert!(LANGUAGE_DIRECTIVE.contains("verbatim"));
    assert!(LANGUAGE_DIRECTIVE.contains("Bahasa Indonesia"));
}
```

- [ ] **Step 2: Jalankan tes, pastikan GAGAL**

Run: `cargo test --manifest-path Cargo.toml localized_appends_indonesian_directive`
Expected: GAGAL kompilasi — `cannot find function localized` / `cannot find value LANGUAGE_DIRECTIVE`.

- [ ] **Step 3: Implementasi `LANGUAGE_DIRECTIVE` + `localized()` di `src/agent/prompts.rs`**

Tambah satu konstanta direktif (satu salinan, DRY) dan helper:

```rust
pub const LANGUAGE_DIRECTIVE: &str = "\n\n## Bahasa keluaran\nTulis SEMUA teks yang dibaca manusia — nama & ringkasan temuan, PoC naratif, dampak terukur, rekomendasi perbaikan, serta deskripsi fact/intent — dalam Bahasa Indonesia teknis untuk programmer. Pertahankan verbatim: payload, kode, perintah, header/status HTTP, dan nama baku kerentanan (mis. SQL Injection, XSS, IDOR). Jangan terjemahkan identifier atau cuplikan bukti.";

pub fn localized(base: &str) -> String {
    format!("{base}{LANGUAGE_DIRECTIVE}")
}
```

- [ ] **Step 4: Jalankan tes, pastikan LULUS**

Run: `cargo test --manifest-path Cargo.toml prompts::`
Expected: kedua tes PASS.

- [ ] **Step 5: Pasang helper di 4 titik pemanggilan `src/agent/engine.rs`**

Tambahkan `localized` ke import `use crate::agent::prompts::{...}`, lalu ganti argumen `system_prompt` di tiap pemanggilan `complete(...)`:
- baris ~223: `GOALS_PROMPT` → `&localized(GOALS_PROMPT)`
- baris ~377: `PLANNER_PROMPT` → `&localized(PLANNER_PROMPT)`
- baris ~497: `WORKER_PROMPT` → `&localized(WORKER_PROMPT)`
- baris ~820: `VERIFY_PROMPT` → `&localized(VERIFY_PROMPT)`

Catatan: `&String` ter-coerce ke `&str` pada posisi argumen. `PENTEST_SOLO_PROMPT` saat ini tak terpakai — biarkan; bila dipakai kelak, bungkus dengan `localized()` juga.

- [ ] **Step 6: Verifikasi build + seluruh suite**

Run: `cargo build --release` lalu `cargo test`
Expected: build sukses; seluruh tes PASS (tak ada regresi).

- [ ] **Step 7: Commit**

```bash
git add src/agent/prompts.rs src/agent/engine.rs
git commit -m "feat(agent): emit findings/narrative in Bahasa Indonesia via prompt directive

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 2: Rombak kartu temuan jadi "jelaskan-dulu", demosikan kontrol status

**Files:**
- Modify: `web/src/app/pages/findings/findings.html` (struktur kartu temuan, blok `@for (f of findings())`)
- Test: `web/src/app/pages/findings/findings.spec.ts` (baru)

**Interfaces:**
- Consumes: `FindingRecord` (`name`, `vuln_class`, `severity`, `status`, `verification_status`, `summary`, `measured_impact`, `poc`, `remediation`) dan metode komponen `setStatus`, `generatePatch`, signal `findings`.
- Produces: tak ada API baru. Kontrak markup untuk tes: tiap kartu punya kontainer kontrol status berkelas `.finding-status`; aksi utama "Buat Patch" berada di kontainer `.finding-actions-primary`; seksi penjelasan memakai label teks `Penjelasan`, `Dampak`, `Bukti (PoC)`, `Perbaikan disarankan`.

- [ ] **Step 1: Tulis tes komponen yang gagal** di `web/src/app/pages/findings/findings.spec.ts`:

Sediakan stub `HavenApi` yang mengembalikan satu temuan via `of(...)` untuk `listFindings`, dan `of({...})`/`of({patches:[]})`/dsb. untuk `listFindingPatches`, `searchTraffic`, `listPendingApprovals`, `listInterceptRules`. Provide `{ provide: HavenApi, useValue: stub }`, `provideRouter([])`, `provideHttpClient()`.

```ts
it('menampilkan seksi penjelasan temuan dengan label jelas', async () => {
  const fixture = TestBed.createComponent(Findings);
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  const text = el.textContent ?? '';
  expect(text).toContain('Dampak');
  expect(text).toContain('Perbaikan disarankan');
  expect(text).toContain('dampak-contoh');        // nilai measured_impact dari stub
  expect(text).toContain('perbaikan-contoh');      // nilai remediation dari stub
});

it('menempatkan kontrol status di area sekunder, bukan baris aksi utama', async () => {
  const fixture = TestBed.createComponent(Findings);
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  const statusBox = el.querySelector('.finding-status');
  const primary = el.querySelector('.finding-actions-primary');
  expect(statusBox).toBeTruthy();
  expect(statusBox!.textContent).toContain('Confirm');
  expect(primary?.textContent ?? '').not.toContain('Confirm');
});
```

- [ ] **Step 2: Jalankan tes, pastikan GAGAL**

Run: `cd web && npx ng test --watch=false` (atau `npm test -- --watch=false`)
Expected: GAGAL — `.finding-status`/`.finding-actions-primary` belum ada, label `Perbaikan disarankan` belum ada (template kini memakai "Saran Perbaikan" dan Confirm ada di baris aksi utama).

- [ ] **Step 3: Susun ulang blok kartu temuan di `findings.html`**

Dalam `@for (f of findings(); track f.id)`:
- Header: badge severity + `#id name` + pill `vuln_class` + pill verifikasi/status (tetap).
- Baris aksi utama dibungkus `<div class="row finding-actions-primary">` berisi HANYA tombol `generatePatch` ("🔧 Analisis Kode & Buat Patch (SSH)").
- Seksi penjelasan berlabel (pakai elemen `<label>`/`<strong>` + `<pre>` yang sudah ada):
  - `🔎 Penjelasan` → `{{ f.summary }}`
  - `💥 Dampak` → `{{ f.measured_impact }}` (bungkus `@if (f.measured_impact)`)
  - `🧪 Bukti (PoC)` → `<pre>{{ f.poc }}</pre>` (bungkus `@if (f.poc)`)
  - `🛠️ Perbaikan disarankan` → `{{ f.remediation }}` (bungkus `@if (f.remediation)`)
- Kontrol status dipindah ke bawah dalam `<div class="finding-status">` dengan label kecil "Tandai status:" berisi tombol `setStatus(f,'confirmed')` ("Confirm"), `'fixed'` ("Fixed"), `'false_positive'` ("False Positive"); beri gaya sekunder/tenang (mis. class `secondary sm`).
- Blok patch red/green (`@for (p of patchesFor(f.id))`) tetap apa adanya di bawahnya.

"Di mana" celah tetap tersirat lewat `name` + pill `vuln_class` + `Penjelasan` (tanpa field baru di Fase 1).

- [ ] **Step 4: Jalankan tes, pastikan LULUS**

Run: `cd web && npx ng test --watch=false`
Expected: kedua tes baru PASS; `app.spec.ts` tetap PASS.

- [ ] **Step 5: Verifikasi tampilan di browser (preview)**

Muat halaman Findings di preview, pastikan: penjelasan tampil menonjol & berlabel, tombol status tenang di area sekunder, serta kasus field kosong tidak menampilkan seksi kosong. Ambil screenshot sebagai bukti.

- [ ] **Step 6: Commit**

```bash
git add web/src/app/pages/findings/findings.html web/src/app/pages/findings/findings.spec.ts
git commit -m "feat(ui): finding card explains first; demote status controls

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

## Penutup

Setelah kedua task selesai: jalankan `cargo test` dan `cd web && npx ng test --watch=false` sekali lagi (Expected: dua-duanya hijau), lalu lakukan review seluruh branch (reviewer segar bila ada). Tidak ada perubahan skema, migrasi, atau dependency baru di Fase 1.

## Yang diserahkan ke pembangun
- Kata persis label kontrol status ("Tandai status:") dan gaya tombolnya.
- Apakah menampilkan `confidence`/`proof_basis` sebagai pill tambahan di header (opsional, tak wajib).
- Emoji/ikon final tiap seksi (boleh disesuaikan selama teks label cocok dengan tes).
