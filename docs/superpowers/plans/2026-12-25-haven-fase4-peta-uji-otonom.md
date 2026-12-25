# Fase 4 — Penyusun + Pelari Peta-Uji Otonom (Implementation Plan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** HAVEN, setelah recon + verifikasi, masuk setiap identitas login (per-role) dan **menyusun sendiri** peta uji — alur fungsional (perilaku diharapkan vs aktual) + kasus keamanan di bawah autentikasi — lalu **menjalankannya sendiri** via browser, memunculkan temuan **Kerentanan** (`report_finding`) dan **Bug Fungsional** (`report_functional_bug`, tipe fungsional dari Fase 3).

**Architecture:** Memakai ulang mesin agen yang sudah ada (`run_agent_turns`, tool browser, kredensial, pool LLM, pola `run_verification_stage`). Yang baru: (1) tool agen `report_functional_bug` → `db.create_functional_bug`; (2) builder `functional_tools()` (set browser + kedua tool pelaporan); (3) prompt `FUNCTIONAL_MAP_PROMPT` (persona penyusun+pelari, di-`localized`); (4) tahap `run_functional_test_stage` di engine, di-gate flag config `functional_testing` (default mati), dijalankan setelah verifikasi bila ada kredensial + LLM terkonfigurasi.

**Tech Stack:** Rust (Tokio/Axum/rusqlite), prompt LLM.

**Spec:** `docs/superpowers/specs/2026-12-25-haven-autotest-remediation-design.md` (Fase 4)

## Global Constraints

- Patch/perbaikan tetap **approve-gated** (Fase 2/3) — tahap ini hanya **melaporkan** temuan, tak pernah menambal otomatis.
- Kunci API LLM dimasukkan **oleh pengguna sendiri**; tahap ini tak menuntut kunci untuk dikompilasi/diuji-unit, hanya untuk dijalankan live.
- Flag `functional_testing` default **false** — perilaku scan lama tak berubah tanpa opt-in.
- Branch `aptiscan`; commit diakhiri `Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>`.

## Review Focus

- `report_functional_bug` dengan `name` kosong → ditolak (mirip `report_finding`). → diuji Task 1.
- `functional_tools()` memuat BAIK `report_finding` (Kerentanan) MAUPUN `report_functional_bug` (fungsional) → agen bisa memunculkan dua tipe. → diuji Task 1.
- Tahap fungsional tak jalan saat flag mati, tak ada kredensial, atau LLM tak terkonfigurasi (hindari agen menggantung tanpa login). → `should_run_functional` diuji Task 2.
- Prompt fungsional mewarisi direktif Bahasa Indonesia (`localized`). → diuji Task 2.
- Tahap live bergantung throughput LLM (free-tier 429 menyendat) — **batasan diketahui**, dilaporkan jujur; bukan cacat kode.

---

### Task 1: Tool agen `report_functional_bug` + builder `functional_tools`

**Files:**
- Modify: `src/agent/tools.rs` (dispatch arm, `def_report_functional_bug`, `functional_tools`)
- Test: `src/agent/tools.rs` (modul tes)

**Interfaces:**
- Consumes: `db.create_functional_bug(exploration_id, node_id, name, summary, poc, measured_impact, remediation, severity)` (Fase 3).
- Produces: tool `"report_functional_bug"`; `pub fn functional_tools() -> Vec<ToolDefinition>`.

- [ ] **Step 1: Tes gagal**

```rust
#[tokio::test]
async fn test_report_functional_bug_creates_fungsional_finding() {
    let ctx = mem_tool_ctx();
    let out = execute_tool(
        &ctx,
        "report_functional_bug",
        &json!({
            "name": "Tombol approve gagal menyimpan",
            "summary": "Diharapkan status tersimpan; nyatanya HTTP 500",
            "poc": "1. login admin 2. klik approve",
            "severity": "Medium",
            "remediation": "Perbaiki handler approve"
        }),
    )
    .await
    .unwrap();
    assert!(out.contains("finding_id"));
    let f = &ctx.db.list_findings(Some(ctx.exploration_id)).unwrap()[0];
    assert_eq!(f.finding_type, "fungsional");
}

#[tokio::test]
async fn test_report_functional_bug_requires_name() {
    let ctx = mem_tool_ctx();
    assert!(execute_tool(&ctx, "report_functional_bug", &json!({"summary": "x"})).await.is_err());
}

#[test]
fn test_functional_tools_has_both_report_tools() {
    let names: Vec<_> = functional_tools().iter().map(|t| t.name.clone()).collect();
    assert!(names.iter().any(|n| n == "report_functional_bug"));
    assert!(names.iter().any(|n| n == "report_finding"));
}
```

- [ ] **Step 2: Run → GAGAL** (`cargo test report_functional_bug functional_tools`), tool/builder belum ada.

- [ ] **Step 3: Implementasi**
  - Dispatch arm `"report_functional_bug"` sebelum `other =>`: ambil `name` (wajib, error bila kosong), `summary`/`poc`/`measured_impact`/`remediation` (default ""), `severity` (default "Medium"); tambah node `"finding"` (seperti `report_finding`) lalu `ctx.db.create_functional_bug(...)`; kembalikan `{"finding_id", "node_id"}`.
  - `def_report_functional_bug()`: schema `name` (required), `summary`, `poc`, `measured_impact`, `remediation`, `severity`.
  - `functional_tools()`: `verify_tools()` set browser + `def_report_finding()` + `def_report_functional_bug()` (agar satu agen bisa memunculkan dua tipe).

- [ ] **Step 4: Run → LULUS** + `cargo test` penuh.

- [ ] **Step 5: Commit**

```bash
git add src/agent/tools.rs
git commit -m "feat(agent): report_functional_bug tool + functional_tools builder

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

### Task 2: Prompt + tahap `run_functional_test_stage` + flag config + wiring

**Files:**
- Modify: `src/agent/prompts.rs` (`FUNCTIONAL_MAP_PROMPT` + tes)
- Modify: `src/config.rs` (flag `functional_testing`)
- Modify: `src/agent/engine.rs` (`should_run_functional`, `run_functional_test_stage`, wiring)
- Test: `src/agent/prompts.rs`, `src/agent/engine.rs`

**Interfaces:**
- Consumes: `functional_tools()` (Task 1); `localized()`, `run_agent_turns(...)`, `db.list_task_credentials`, `llm.has_configured_profile()`.
- Produces: `pub const FUNCTIONAL_MAP_PROMPT: &str`; `fn should_run_functional(enabled: bool, has_llm: bool, cred_count: usize) -> bool`; `AppConfig.functional_testing: bool`.

- [ ] **Step 1: Tes gagal**

```rust
// prompts.rs
#[test]
fn functional_prompt_is_localized() {
    assert!(localized(FUNCTIONAL_MAP_PROMPT).contains("Bahasa Indonesia"));
    assert!(FUNCTIONAL_MAP_PROMPT.contains("report_functional_bug"));
}
// engine.rs
#[test]
fn functional_stage_gated_by_flag_llm_and_creds() {
    assert!(should_run_functional(true, true, 1));
    assert!(!should_run_functional(false, true, 1)); // flag mati
    assert!(!should_run_functional(true, false, 1)); // tak ada LLM
    assert!(!should_run_functional(true, true, 0)); // tak ada kredensial
}
```

- [ ] **Step 2: Run → GAGAL** (`cargo test functional_prompt_is_localized functional_stage_gated`).

- [ ] **Step 3: Implementasi**
  - `prompts.rs`: `FUNCTIONAL_MAP_PROMPT` — persona yang, dari target+kredensial+aset, (a) menyimpulkan alur fungsional per-role + perilaku diharapkan, (b) menjalankannya via tool browser di bawah login, (c) memanggil `report_functional_bug` untuk penyimpangan fungsional dan `report_finding` untuk kerentanan; teks manusia Bahasa Indonesia; sebut `report_functional_bug` eksplisit. Tambah `FUNCTIONAL_MAP_PROMPT` ke daftar yang diuji `localized_covers_every_live_prompt` bila ada.
  - `config.rs`: `#[serde(default)] pub functional_testing: bool` di `AppConfig` (default false; tambah override env bila ada pola `cfg.functional_testing = ...`).
  - `engine.rs`: `fn should_run_functional(enabled, has_llm, cred_count) -> bool { enabled && has_llm && cred_count > 0 }`; `async fn run_functional_test_stage(&self, exploration_id)` meniru `run_verification_stage` (budget verifikasi, `run_agent_turns` dengan `localized(FUNCTIONAL_MAP_PROMPT)` + `functional_tools()`, pesan-pengguna berisi daftar kredensial + target/goal); wiring setelah blok verifikasi (≈baris 425): bila `should_run_functional(self.cfg.functional_testing, self.llm.has_configured_profile(), creds.len())` → `self.run_functional_test_stage(exploration_id).await;`.

- [ ] **Step 4: Run → LULUS** + `cargo test` penuh + `cargo build --release`.

- [ ] **Step 5: Commit**

```bash
git add src/agent/prompts.rs src/config.rs src/agent/engine.rs
git commit -m "feat(agent): autonomous functional test-map stage (opt-in, per-role)

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
```

---

## Penutup
`cargo test` + `cargo build --release` hijau. Tahap fungsional live (komposisi+eksekusi end-to-end di bawah login terhadap SP-Lapor) **tidak** dapat didemokan di sesi otonom ini: perlu kunci provider LLM yang pengguna masukkan sendiri + throughput andal (free-tier 429 menyendat). Dilaporkan jujur ke pengguna; aktifkan via `functional_testing=true` setelah kunci LLM siap. Review subagent fresh seluruh branch (Fase 1–4) di akhir.
