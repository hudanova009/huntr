pub(crate) mod migrate;
mod fixes;
mod websites;

pub use fixes::FixJob;

pub use websites::WebsiteRecord;

use crate::crypto::SecretBox;
use crate::i18n::{self, Lang};
use crate::tr;
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Whether `path` is an existing database that already stores sealed secrets
/// (`enc:v1:` values) — AI keys, test-account credentials, or SSH secrets. Used
/// to refuse minting a fresh key that would orphan them (spec §7). Opens
/// read-only and never needs the key, since it only looks for the prefix.
pub(crate) fn database_has_secrets(path: &Path) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    let conn = match Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    const SEALED: &[(&str, &str)] = &[
        ("llm_profiles", "api_key"),
        ("website_credentials", "password"),
        ("website_credentials", "auth_header"),
        ("website_credentials", "cookies"),
        ("website_ssh_targets", "secret"),
        ("task_credentials", "password"),
        ("task_ssh_targets", "secret"),
    ];
    for (table, col) in SEALED {
        if migrate::table_exists(&conn, table)? {
            let sql = format!("SELECT 1 FROM {table} WHERE {col} LIKE 'enc:v1:%' LIMIT 1");
            let found: Option<i64> = conn.query_row(&sql, [], |r| r.get(0)).optional()?;
            if found.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

const SCHEMA_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS companies (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    nkey       TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS company_scope (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id           INTEGER NOT NULL REFERENCES companies(id) ON DELETE CASCADE,
    kind                 TEXT NOT NULL CHECK (kind IN ('domain','ip','cidr','icp','keyword')),
    value                TEXT NOT NULL,
    raw                  TEXT NOT NULL,
    approved_by_operator INTEGER NOT NULL DEFAULT 1,
    created_at           TEXT NOT NULL,
    UNIQUE(company_id, kind, value)
);

CREATE TABLE IF NOT EXISTS assets (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    type           TEXT NOT NULL CHECK (type IN ('root_domain','ip','subdomain','app','service','endpoint')),
    company_id     INTEGER REFERENCES companies(id) ON DELETE SET NULL,
    dedup_key      TEXT NOT NULL UNIQUE,
    domain         TEXT,
    root_domain    TEXT,
    ip             TEXT,
    port           INTEGER,
    url            TEXT,
    method         TEXT,
    service_name   TEXT,
    status_code    INTEGER,
    page_title     TEXT,
    technologies   TEXT NOT NULL DEFAULT '[]',
    extra          TEXT NOT NULL DEFAULT '{}',
    created_at     TEXT NOT NULL,
    last_seen      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_assets_type ON assets(type);
CREATE INDEX IF NOT EXISTS idx_assets_company ON assets(company_id);

CREATE TABLE IF NOT EXISTS websites (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    name             TEXT NOT NULL,
    url              TEXT NOT NULL DEFAULT '',
    url_key          TEXT NOT NULL UNIQUE,
    extra_scope      TEXT NOT NULL DEFAULT '[]',
    screenshot       BLOB,
    screenshot_at    TEXT,
    screenshot_error TEXT NOT NULL DEFAULT '',
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS explorations (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    goal        TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','running','paused','achieved','failed','cancelled')),
    company_id  INTEGER REFERENCES companies(id) ON DELETE SET NULL,
    target_gate INTEGER NOT NULL DEFAULT 1,
    turbo_mode  INTEGER NOT NULL DEFAULT 0,
    llm_rotate  INTEGER NOT NULL DEFAULT 0,
    round_no    INTEGER NOT NULL DEFAULT 0,
    verification_status  TEXT NOT NULL DEFAULT 'pending',
    verification_summary TEXT NOT NULL DEFAULT '',
    verified_at TEXT,
    website_id  INTEGER REFERENCES websites(id) ON DELETE CASCADE,
    scan_type   TEXT NOT NULL DEFAULT 'custom',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS task_scope (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    kind           TEXT NOT NULL CHECK (kind IN ('domain','ip','cidr','url')),
    value          TEXT NOT NULL,
    approved       INTEGER NOT NULL DEFAULT 1,
    created_at     TEXT NOT NULL,
    UNIQUE(exploration_id, kind, value)
);

CREATE TABLE IF NOT EXISTS exploration_nodes (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    kind           TEXT NOT NULL CHECK (kind IN ('begin','goal','intent','fact','finding','hint','digest')),
    payload        TEXT NOT NULL DEFAULT '{}',
    priority       INTEGER NOT NULL DEFAULT 0,
    state          TEXT NOT NULL DEFAULT 'open',
    origin         TEXT,
    owner          TEXT,
    blocked_reason TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    completed_at   TEXT
);
CREATE INDEX IF NOT EXISTS idx_expnodes_exp_kind ON exploration_nodes(exploration_id, kind);
CREATE INDEX IF NOT EXISTS idx_expnodes_frontier ON exploration_nodes(exploration_id, state, priority DESC);

CREATE TABLE IF NOT EXISTS exploration_edges (
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    src_id         INTEGER NOT NULL REFERENCES exploration_nodes(id) ON DELETE CASCADE,
    dst_id         INTEGER NOT NULL REFERENCES exploration_nodes(id) ON DELETE CASCADE,
    rel            TEXT NOT NULL CHECK (rel IN ('spawns','derived_from','yields','proves','covers')),
    created_at     TEXT NOT NULL,
    PRIMARY KEY (exploration_id, src_id, rel, dst_id),
    CHECK (src_id <> dst_id)
);

CREATE TABLE IF NOT EXISTS exploration_anchors (
    node_id   INTEGER NOT NULL REFERENCES exploration_nodes(id) ON DELETE CASCADE,
    asset_id  INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    PRIMARY KEY (node_id, asset_id)
);

CREATE TABLE IF NOT EXISTS task_constraints (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    kind           TEXT NOT NULL CHECK (kind IN ('allow','deny')),
    text           TEXT NOT NULL,
    origin         TEXT,
    created_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS activity (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id     INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    node_id            INTEGER REFERENCES exploration_nodes(id) ON DELETE SET NULL,
    worker             TEXT,
    kind               TEXT NOT NULL,
    tool               TEXT,
    tool_use_id        TEXT,
    is_error           INTEGER NOT NULL DEFAULT 0,
    summary            TEXT,
    detail             TEXT,
    input_tokens       INTEGER NOT NULL DEFAULT 0,
    output_tokens      INTEGER NOT NULL DEFAULT 0,
    created_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_activity_exp ON activity(exploration_id, id);

CREATE TABLE IF NOT EXISTS findings (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id      INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    node_id             INTEGER REFERENCES exploration_nodes(id) ON DELETE SET NULL,
    name                TEXT NOT NULL,
    vuln_class          TEXT NOT NULL DEFAULT '',
    severity            TEXT NOT NULL DEFAULT 'Medium',
    confidence          TEXT NOT NULL DEFAULT 'high',
    proof_basis         TEXT NOT NULL DEFAULT 'executed-live',
    status              TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','confirmed','fixed','false_positive','duplicate','ignored')),
    verification_status TEXT NOT NULL DEFAULT 'unverified' CHECK (verification_status IN ('unverified','verified','disputed')),
    summary             TEXT NOT NULL DEFAULT '',
    poc                 TEXT NOT NULL DEFAULT '',
    measured_impact     TEXT NOT NULL DEFAULT '',
    remediation         TEXT NOT NULL DEFAULT '',
    report_md           TEXT NOT NULL DEFAULT '',
    finding_type        TEXT NOT NULL DEFAULT 'keamanan',
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS traffic_exchanges (
    id           TEXT PRIMARY KEY,
    task_id      INTEGER,
    method       TEXT NOT NULL,
    url          TEXT NOT NULL,
    host         TEXT NOT NULL,
    status_code  INTEGER NOT NULL DEFAULT 0,
    content_type TEXT NOT NULL DEFAULT '',
    req_head     TEXT NOT NULL DEFAULT '',
    resp_head    TEXT NOT NULL DEFAULT '',
    req_hash     TEXT NOT NULL DEFAULT '',
    resp_hash    TEXT NOT NULL DEFAULT '',
    req_len      INTEGER NOT NULL DEFAULT 0,
    resp_len     INTEGER NOT NULL DEFAULT 0,
    duration_ms  INTEGER NOT NULL DEFAULT 0,
    captured_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_traffic_task ON traffic_exchanges(task_id, captured_at DESC);
CREATE INDEX IF NOT EXISTS idx_traffic_host ON traffic_exchanges(host);

CREATE TABLE IF NOT EXISTS evidence_snapshots (
    id                TEXT PRIMARY KEY,
    source_traffic_id TEXT NOT NULL,
    task_id           INTEGER NOT NULL,
    method            TEXT NOT NULL,
    url               TEXT NOT NULL,
    status_code       INTEGER NOT NULL,
    req_head          TEXT NOT NULL,
    resp_head         TEXT NOT NULL,
    req_hash          TEXT NOT NULL,
    resp_hash         TEXT NOT NULL,
    req_len           INTEGER NOT NULL,
    resp_len          INTEGER NOT NULL,
    captured_at       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS finding_evidence (
    finding_id  INTEGER NOT NULL REFERENCES findings(id) ON DELETE CASCADE,
    snapshot_id TEXT NOT NULL REFERENCES evidence_snapshots(id) ON DELETE CASCADE,
    quote       TEXT NOT NULL DEFAULT '',
    verified    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (finding_id, snapshot_id)
);

CREATE TABLE IF NOT EXISTS finding_verifications (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    finding_id     INTEGER NOT NULL REFERENCES findings(id) ON DELETE CASCADE,
    task_id        INTEGER NOT NULL,
    role_label     TEXT NOT NULL DEFAULT '',
    outcome        TEXT NOT NULL CHECK (outcome IN ('verified','not_reproduced','skipped','blocked')),
    notes          TEXT NOT NULL DEFAULT '',
    evidence_url   TEXT NOT NULL DEFAULT '',
    traffic_id     TEXT,
    screenshot_b64 TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fverif_task ON finding_verifications(task_id);
CREATE INDEX IF NOT EXISTS idx_fverif_finding ON finding_verifications(finding_id);

CREATE TABLE IF NOT EXISTS llm_profiles (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    name             TEXT NOT NULL UNIQUE,
    format           TEXT NOT NULL CHECK (format IN ('openai','anthropic','openai-responses','ollama')),
    base_url         TEXT NOT NULL DEFAULT '',
    proxy            TEXT NOT NULL DEFAULT '',
    model            TEXT NOT NULL,
    api_key          TEXT NOT NULL DEFAULT '',
    api_key_hint     TEXT NOT NULL DEFAULT '',
    priority         INTEGER NOT NULL DEFAULT 0,
    is_default       INTEGER NOT NULL DEFAULT 0,
    pool_exclude     INTEGER NOT NULL DEFAULT 0,
    context_window_k INTEGER NOT NULL DEFAULT 200,
    max_tokens       INTEGER NOT NULL DEFAULT 4096,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS llm_usage (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id  INTEGER,
    profile_name    TEXT NOT NULL,
    model           TEXT NOT NULL,
    role            TEXT NOT NULL,
    input_tokens    INTEGER NOT NULL DEFAULT 0,
    output_tokens   INTEGER NOT NULL DEFAULT 0,
    cost_micros     INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS intercept_rules (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    tool_name   TEXT NOT NULL DEFAULT '*',
    match_type  TEXT NOT NULL CHECK (match_type IN ('string','regex','argv')),
    pattern     TEXT NOT NULL,
    action      TEXT NOT NULL CHECK (action IN ('allow','deny','ask')),
    priority    INTEGER NOT NULL DEFAULT 100,
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS intercept_pending (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    exploration_id INTEGER,
    agent_name     TEXT NOT NULL,
    tool_name      TEXT NOT NULL,
    input_json     TEXT NOT NULL,
    reason         TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','denied','expired')),
    decided_by     TEXT,
    decision_note  TEXT,
    created_at     TEXT NOT NULL,
    decided_at     TEXT
);

CREATE TABLE IF NOT EXISTS settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skills (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    slug       TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL,
    category   TEXT NOT NULL DEFAULT 'General',
    content    TEXT NOT NULL,
    enabled    INTEGER NOT NULL DEFAULT 1,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS website_credentials (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    website_id     INTEGER NOT NULL REFERENCES websites(id) ON DELETE CASCADE,
    role_label     TEXT NOT NULL,
    username       TEXT NOT NULL DEFAULT '',
    password       TEXT NOT NULL DEFAULT '',
    login_url      TEXT NOT NULL DEFAULT '',
    auth_header    TEXT NOT NULL DEFAULT '',
    cookies        TEXT NOT NULL DEFAULT '',
    notes          TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_website_creds ON website_credentials(website_id);

CREATE TABLE IF NOT EXISTS website_ssh_targets (
    website_id      INTEGER PRIMARY KEY REFERENCES websites(id) ON DELETE CASCADE,
    host            TEXT NOT NULL,
    port            INTEGER NOT NULL DEFAULT 22,
    username        TEXT NOT NULL,
    auth_type       TEXT NOT NULL DEFAULT 'password' CHECK (auth_type IN ('password','private_key')),
    secret          TEXT NOT NULL DEFAULT '',
    app_root_path   TEXT NOT NULL,
    auto_git_branch INTEGER NOT NULL DEFAULT 1,
    updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS website_local_code (
    website_id      INTEGER PRIMARY KEY REFERENCES websites(id) ON DELETE CASCADE,
    app_root_path   TEXT NOT NULL,
    auto_git_branch INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL
);
"#;

/// Kept separate because the v1 migration rebuilds this table with the same definition.
const FINDING_PATCHES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS finding_patches (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    finding_id     INTEGER NOT NULL REFERENCES findings(id) ON DELETE CASCADE,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    file_path      TEXT NOT NULL,
    root_cause     TEXT NOT NULL DEFAULT '',
    original_code  TEXT NOT NULL,
    patched_code   TEXT NOT NULL,
    unified_diff   TEXT NOT NULL,
    search_block   TEXT NOT NULL DEFAULT '',
    replace_block  TEXT NOT NULL DEFAULT '',
    status         TEXT NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed','applied','rejected','rolled_back','verified_fixed')),
    backup_path    TEXT NOT NULL DEFAULT '',
    retest_result  TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_finding_patches_finding ON finding_patches(finding_id);
"#;

/// One built-in playbook in one language.
#[derive(Debug, PartialEq)]
pub(crate) struct Playbook {
    name: String,
    category: String,
    content: String,
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

fn playbook_category(slug: &str, lang: Lang) -> &'static str {
    let (id, en) = if slug.contains("auth") {
        ("Login & Sesi", "Auth & Session")
    } else if slug.contains("access") || slug.contains("idor") {
        ("Hak Akses", "Access Control")
    } else if slug.contains("injection") || slug.contains("xss") {
        ("Injeksi & XSS", "Injection & XSS")
    } else if slug.contains("api") {
        ("Keamanan API", "API Security")
    } else if slug.contains("upload") {
        ("Berkas & Jalur", "File & Path")
    } else if slug.contains("logic") || slug.contains("race") {
        ("Logika Bisnis", "Business Logic")
    } else if slug.contains("recon") || slug.contains("config") {
        ("Pemetaan & Konfigurasi", "Recon & Config")
    } else {
        ("OWASP / BSSN", "OWASP / BSSN")
    };
    if lang == Lang::Id { id } else { en }
}

/// Parse one playbook's markdown into a `Playbook`. Pure: the same bytes give the
/// same result whether they come from disk or from the embedded bundle. The name
/// is the first line with its leading `#` stripped; the category is by slug.
pub(crate) fn parse_playbook(slug: &str, raw: &str, lang: Lang) -> Playbook {
    let content = normalized(raw);
    let name = content.lines().next().unwrap_or(slug).trim_start_matches('#').trim().to_string();
    let category = playbook_category(slug, lang).to_string();
    Playbook { name, category, content }
}

/// Playbooks of one language by file name; an absent folder has none.
fn read_playbooks(dir: &Path, lang: Lang) -> Result<BTreeMap<String, Playbook>> {
    let mut out = BTreeMap::new();
    if !dir.exists() {
        return Ok(out);
    }
    for path in std::fs::read_dir(dir)?.flatten().map(|e| e.path()) {
        let Some(slug) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let raw = std::fs::read_to_string(&path)?;
        out.insert(slug.to_string(), parse_playbook(slug, &raw, lang));
    }
    Ok(out)
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    secrets: SecretBox,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewFindingVerification {
    pub finding_id: i64,
    pub task_id: i64,
    pub role_label: String,
    pub outcome: String,
    pub notes: String,
    pub evidence_url: String,
    pub traffic_id: Option<String>,
    pub screenshot_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingVerification {
    pub id: i64,
    pub finding_id: i64,
    pub task_id: i64,
    pub role_label: String,
    pub outcome: String,
    pub notes: String,
    pub evidence_url: String,
    pub traffic_id: Option<String>,
    pub screenshot_b64: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub goal: String,
    pub status: String,
    pub company_id: Option<i64>,
    pub website_id: i64,
    pub scan_type: String,
    pub target_gate: bool,
    pub turbo_mode: bool,
    pub llm_rotate: bool,
    pub round_no: i64,
    #[serde(default)]
    pub verification_status: String,
    #[serde(default)]
    pub verification_summary: String,
    #[serde(default)]
    pub verified_at: Option<String>,
    /// Why the search ended: goals_met, nothing_left, budget, owner, or empty.
    #[serde(default)]
    pub end_reason: String,
    /// The owner, or a newer scan, stopped the queue of fixes.
    #[serde(default)]
    pub fixes_paused: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeRule {
    pub id: i64,
    pub exploration_id: i64,
    pub kind: String,
    pub value: String,
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetRecord {
    pub id: i64,
    pub asset_type: String,
    pub company_id: Option<i64>,
    pub dedup_key: String,
    pub domain: Option<String>,
    pub root_domain: Option<String>,
    pub ip: Option<String>,
    pub port: Option<i32>,
    pub url: Option<String>,
    pub method: Option<String>,
    pub service_name: Option<String>,
    pub status_code: Option<i32>,
    pub page_title: Option<String>,
    pub technologies: Vec<String>,
    pub extra: Value,
    pub last_seen: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewAsset {
    pub asset_type: String,
    pub company_id: Option<i64>,
    pub domain: Option<String>,
    pub root_domain: Option<String>,
    pub ip: Option<String>,
    pub port: Option<i32>,
    pub url: Option<String>,
    pub method: Option<String>,
    pub service_name: Option<String>,
    pub status_code: Option<i32>,
    pub page_title: Option<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub extra: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorationNode {
    pub id: i64,
    pub exploration_id: i64,
    pub kind: String,
    pub payload: Value,
    pub priority: i32,
    pub state: String,
    pub origin: Option<String>,
    pub owner: Option<String>,
    pub blocked_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorationEdge {
    pub src_id: i64,
    pub dst_id: i64,
    pub rel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintRecord {
    pub id: i64,
    pub kind: String,
    pub text: String,
    pub origin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityRecord {
    pub id: i64,
    pub exploration_id: i64,
    pub node_id: Option<i64>,
    pub worker: Option<String>,
    pub kind: String,
    pub tool: Option<String>,
    pub is_error: bool,
    pub summary: Option<String>,
    pub detail: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingRecord {
    pub id: i64,
    pub exploration_id: i64,
    pub node_id: Option<i64>,
    pub name: String,
    pub vuln_class: String,
    pub severity: String,
    pub confidence: String,
    pub proof_basis: String,
    pub status: String,
    pub verification_status: String,
    pub summary: String,
    pub poc: String,
    pub measured_impact: String,
    pub remediation: String,
    pub report_md: String,
    #[serde(default)]
    pub finding_type: String,
    /// The scan whose decision about it was taken over; none once decided here.
    #[serde(default)]
    pub carried_from: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmProfile {
    pub id: i64,
    pub name: String,
    pub format: String,
    pub base_url: String,
    pub proxy: String,
    pub model: String,
    #[serde(skip_serializing)]
    pub api_key: String,
    pub api_key_hint: String,
    pub priority: i32,
    pub is_default: bool,
    pub pool_exclude: bool,
    pub context_window_k: i32,
    pub max_tokens: i32,
}

impl LlmProfile {
    /// The saved key, for use at `base_url`. It never goes to another server than
    /// the one it was saved for. Ollama asks for no key, so there it is just left out.
    pub fn key_for(&self, format: &str, base_url: &str) -> Result<String> {
        let server = |u: &str| url::Url::parse(u.trim()).ok().filter(|u| u.has_host()).map(|u| u.origin());
        let same = match (server(&self.base_url), server(base_url)) {
            (Some(saved), Some(wanted)) => saved == wanted,
            // No address means the default server of that format.
            _ => self.base_url.trim() == base_url.trim() && self.format == format,
        };
        if same {
            Ok(self.api_key.clone())
        } else if self.api_key.trim().is_empty() || format == "ollama" {
            Ok(String::new())
        } else {
            Err(anyhow!(tr!(
                "Isi ulang kunci API karena alamat layanannya berubah.",
                "Enter the API key again because the service address changed."
            )))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterceptRuleRecord {
    pub id: i64,
    pub name: String,
    pub tool_name: String,
    pub match_type: String,
    pub pattern: String,
    pub action: String,
    pub priority: i32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterceptPendingRecord {
    pub id: i64,
    pub exploration_id: Option<i64>,
    pub agent_name: String,
    pub tool_name: String,
    pub input_json: String,
    pub reason: String,
    pub status: String,
    pub decided_by: Option<String>,
    pub decision_note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficExchangeRecord {
    pub id: String,
    pub task_id: Option<i64>,
    pub method: String,
    pub url: String,
    pub host: String,
    pub status_code: i32,
    pub content_type: String,
    pub req_head: String,
    pub resp_head: String,
    pub req_hash: String,
    pub resp_hash: String,
    pub req_len: i64,
    pub resp_len: i64,
    pub duration_ms: i64,
    pub captured_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageSummary {
    pub total_assets: usize,
    pub tested_assets: usize,
    pub untested_asset_ids: Vec<i64>,
    pub counts_by_type: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub category: String,
    pub content: String,
    pub enabled: bool,
    pub is_builtin: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskCredentialRecord {
    pub id: i64,
    pub website_id: i64,
    pub role_label: String,
    pub username: String,
    #[serde(skip_serializing)]
    pub password: String,
    pub has_password: bool,
    pub login_url: String,
    #[serde(skip_serializing)]
    pub auth_header: String,
    pub has_auth_header: bool,
    #[serde(skip_serializing)]
    pub cookies: String,
    pub has_cookies: bool,
    pub notes: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshTargetRecord {
    pub website_id: i64,
    pub host: String,
    pub port: i32,
    pub username: String,
    pub auth_type: String,
    #[serde(skip_serializing)]
    pub secret: String,
    pub has_secret: bool,
    pub app_root_path: String,
    pub auto_git_branch: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalCodeTarget {
    pub website_id: i64,
    pub app_root_path: String,
    pub auto_git_branch: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingPatchRecord {
    pub id: i64,
    pub finding_id: i64,
    pub exploration_id: i64,
    pub file_path: String,
    pub root_cause: String,
    pub original_code: String,
    pub patched_code: String,
    pub unified_diff: String,
    pub search_block: String,
    pub replace_block: String,
    pub status: String,
    pub backup_path: String,
    pub retest_result: String,
    pub created_at: String,
    pub updated_at: String,
    /// The other findings this fix counts for.
    #[serde(default)]
    pub shared_with: Vec<i64>,
    /// The code changed under a waiting proposal; a new one is prepared.
    #[serde(default)]
    pub stale: bool,
    /// Empty, running, closed, open or unsure; `retest_result` explains it.
    #[serde(default)]
    pub retest_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskProgress {
    pub percent: u8,
    pub phase: String,
    pub met_goals: usize,
    pub total_goals: usize,
    pub done_intents: usize,
    pub total_intents: usize,
    pub running_intents: usize,
    pub facts_count: usize,
    pub findings_count: usize,
    pub assets_count: usize,
}

impl Database {
    pub fn open(path: &Path, secrets: SecretBox) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        migrate::backup_before_migration(path)?;
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open sqlite db at {}", path.display()))?;
        Self::init(conn, secrets)
    }

    pub fn open_in_memory(secrets: SecretBox) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, secrets)
    }

    fn init(mut conn: Connection, secrets: SecretBox) -> Result<Self> {
        conn.execute_batch(SCHEMA_SQL)?;
        conn.execute_batch(FINDING_PATCHES_SQL)?;
        conn.execute_batch(fixes::FIX_JOBS_SQL)?;
        Self::run_migrations(&conn);
        migrate::migrate(&mut conn)?;
        conn.execute_batch(fixes::PATCH_FINDINGS_SQL)?;
        // Self-heal any URL scope entries accidentally stored as cidr
        let _ = conn.execute(
            "UPDATE task_scope SET kind='url' WHERE kind='cidr' AND (value LIKE 'http://%' OR value LIKE 'https://%')",
            [],
        );
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            secrets,
        })
    }

    /// Lightweight additive migrations for databases created before a column existed.
    /// Each `ADD COLUMN` is ignored when the column is already present (older DB upgrade path).
    fn run_migrations(conn: &Connection) {
        for stmt in [
            "ALTER TABLE explorations ADD COLUMN verification_status TEXT NOT NULL DEFAULT 'pending'",
            "ALTER TABLE explorations ADD COLUMN verification_summary TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE explorations ADD COLUMN verified_at TEXT",
            "ALTER TABLE findings ADD COLUMN finding_type TEXT NOT NULL DEFAULT 'keamanan'",
        ] {
            let _ = conn.execute(stmt, []);
        }
    }

    pub fn secrets(&self) -> &SecretBox {
        &self.secrets
    }

    // -------------------------------------------------------------------------
    // Settings
    // -------------------------------------------------------------------------
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let val = conn
            .query_row("SELECT value FROM settings WHERE key=?1", params![key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        Ok(val)
    }

    // -------------------------------------------------------------------------
    // Tasks / Explorations
    // -------------------------------------------------------------------------
    /// Language chosen in the settings; Indonesian until then.
    pub fn language(&self) -> Lang {
        let saved = self.get_setting("language").ok().flatten();
        saved.as_deref().and_then(Lang::parse).unwrap_or(Lang::Id)
    }

    pub fn set_language(&self, lang: Lang) -> Result<()> {
        self.set_setting("language", lang.code())?;
        i18n::set_current(lang);
        Ok(())
    }

    pub fn create_task(
        &self,
        title: &str,
        description: &str,
        goal: &str,
        scope_targets: &[(String, String)],
        target_gate: bool,
        turbo_mode: bool,
        llm_rotate: bool,
    ) -> Result<TaskRecord> {
        self.create_scan_from_scope(
            &websites::NewScan {
                title,
                description,
                goal,
                scan_type: "custom",
                target_gate,
                turbo_mode,
                llm_rotate,
            },
            scope_targets,
        )
    }

    pub fn get_task(&self, id: i64) -> Result<Option<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(&format!("SELECT {TASK_COLS} FROM explorations WHERE id=?1"), params![id], map_task)
            .optional()?)
    }

    pub fn list_tasks(&self) -> Result<Vec<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {TASK_COLS} FROM explorations ORDER BY id DESC"))?;
        let rows = stmt
            .query_map([], map_task)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// A scan that runs again has no end reason anymore.
    pub fn update_task_status(&self, id: i64, status: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE explorations SET status=?1, end_reason=CASE WHEN ?1='achieved' THEN end_reason ELSE '' END, updated_at=?2 WHERE id=?3",
            params![status, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    /// End the search of a running or paused scan. False when it was neither.
    pub fn finish_task(&self, id: i64, reason: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE explorations SET status='achieved', end_reason=?1, updated_at=?2 WHERE id=?3 AND status IN ('running','paused')",
            params![reason, Utc::now().to_rfc3339(), id],
        )? > 0)
    }

    /// False when the scan was not running.
    pub fn pause_running_task(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE explorations SET status='paused', updated_at=?1 WHERE id=?2 AND status='running'",
            params![Utc::now().to_rfc3339(), id],
        )? > 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_task(
        &self,
        id: i64,
        title: &str,
        description: &str,
        goal: &str,
        scope_targets: Option<&[(String, String)]>,
        target_gate: bool,
        turbo_mode: bool,
        llm_rotate: bool,
    ) -> Result<TaskRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE explorations SET title=?1, description=?2, goal=?3, target_gate=?4, turbo_mode=?5, llm_rotate=?6, updated_at=?7 WHERE id=?8",
            params![
                title,
                description,
                goal,
                target_gate as i32,
                turbo_mode as i32,
                llm_rotate as i32,
                now,
                id
            ],
        )?;
        if changed == 0 {
            return Err(anyhow!(tr!("Scan #{} tidak ditemukan.", "Scan #{} not found.", id)));
        }
        if let Some(scopes) = scope_targets {
            conn.execute("DELETE FROM task_scope WHERE exploration_id=?1", params![id])?;
            for (kind, value) in scopes {
                let v = value.trim();
                if v.is_empty() {
                    continue;
                }
                let k = if v.starts_with("http://") || v.starts_with("https://") {
                    "url".to_string()
                } else {
                    kind.trim().to_ascii_lowercase()
                };
                let _ = conn.execute(
                    "INSERT OR IGNORE INTO task_scope(exploration_id, kind, value, approved, created_at)
                     VALUES (?1, ?2, ?3, 1, ?4)",
                    params![id, k, v, now],
                );
            }
        }
        drop(conn);
        self.get_task(id)?
            .ok_or_else(|| anyhow!("task #{} missing after update", id))
    }

    pub fn delete_task(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM explorations WHERE id=?1", params![id])?;
        Ok(deleted > 0)
    }

    pub fn update_task_flags(
        &self,
        id: i64,
        target_gate: Option<bool>,
        turbo_mode: Option<bool>,
        llm_rotate: Option<bool>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        if let Some(v) = target_gate {
            conn.execute(
                "UPDATE explorations SET target_gate=?1, updated_at=?2 WHERE id=?3",
                params![v as i32, now, id],
            )?;
        }
        if let Some(v) = turbo_mode {
            conn.execute(
                "UPDATE explorations SET turbo_mode=?1, updated_at=?2 WHERE id=?3",
                params![v as i32, now, id],
            )?;
        }
        if let Some(v) = llm_rotate {
            conn.execute(
                "UPDATE explorations SET llm_rotate=?1, updated_at=?2 WHERE id=?3",
                params![v as i32, now, id],
            )?;
        }
        Ok(())
    }

    pub fn bump_round(&self, id: i64) -> Result<i64> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE explorations SET round_no = round_no + 1, updated_at=?1 WHERE id=?2",
            params![now, id],
        )?;
        let round: i64 = conn.query_row(
            "SELECT round_no FROM explorations WHERE id=?1",
            params![id],
            |r| r.get(0),
        )?;
        Ok(round)
    }

    pub fn list_task_scope(&self, exploration_id: i64) -> Result<Vec<ScopeRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, exploration_id, kind, value, approved FROM task_scope WHERE exploration_id=?1 ORDER BY id",
        )?;
        let rows = stmt
            .query_map(params![exploration_id], |r| {
                Ok(ScopeRule {
                    id: r.get(0)?,
                    exploration_id: r.get(1)?,
                    kind: r.get(2)?,
                    value: r.get(3)?,
                    approved: r.get::<_, i32>(4)? != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_task_scope(&self, exploration_id: i64, kind: &str, value: &str, approved: bool) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO task_scope(exploration_id, kind, value, approved, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![exploration_id, kind.trim().to_ascii_lowercase(), value.trim(), approved as i32, now],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Exploration Graph: Nodes, Edges, Anchors, Constraints
    // -------------------------------------------------------------------------
    pub fn add_node(
        &self,
        exploration_id: i64,
        kind: &str,
        payload: Value,
        priority: i32,
        state: &str,
        origin: Option<&str>,
    ) -> Result<ExplorationNode> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO exploration_nodes(exploration_id, kind, payload, priority, state, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                exploration_id,
                kind,
                payload.to_string(),
                priority,
                state,
                origin,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_node(id)?.ok_or_else(|| anyhow!("node missing after insert"))
    }

    pub fn get_node(&self, id: i64) -> Result<Option<ExplorationNode>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, exploration_id, kind, payload, priority, state, origin, owner, blocked_reason, created_at, updated_at
             FROM exploration_nodes WHERE id=?1",
            params![id],
            |r| {
                let raw: String = r.get(3)?;
                Ok(ExplorationNode {
                    id: r.get(0)?,
                    exploration_id: r.get(1)?,
                    kind: r.get(2)?,
                    payload: serde_json::from_str(&raw).unwrap_or(json!({})),
                    priority: r.get(4)?,
                    state: r.get(5)?,
                    origin: r.get(6)?,
                    owner: r.get(7)?,
                    blocked_reason: r.get(8)?,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_nodes(&self, exploration_id: i64, kind: Option<&str>) -> Result<Vec<ExplorationNode>> {
        let conn = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(k) = kind {
            let mut stmt = conn.prepare(
                "SELECT id, exploration_id, kind, payload, priority, state, origin, owner, blocked_reason, created_at, updated_at
                 FROM exploration_nodes WHERE exploration_id=?1 AND kind=?2 ORDER BY priority DESC, id ASC",
            )?;
            let iter = stmt.query_map(params![exploration_id, k], map_node)?;
            for row in iter {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, exploration_id, kind, payload, priority, state, origin, owner, blocked_reason, created_at, updated_at
                 FROM exploration_nodes WHERE exploration_id=?1 ORDER BY id ASC",
            )?;
            let iter = stmt.query_map(params![exploration_id], map_node)?;
            for row in iter {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Dugaan statis dari foxguard: node fakta bersumber `static_analysis`
    /// dengan payload `kind == "lead"`. Fakta peta (bukan lead) tak termasuk.
    pub fn list_static_leads(&self, exploration_id: i64) -> Result<Vec<ExplorationNode>> {
        let facts = self.list_nodes(exploration_id, Some("fact"))?;
        Ok(facts
            .into_iter()
            .filter(|n| {
                n.payload.get("source").and_then(|v| v.as_str()) == Some("static_analysis")
                    && n.payload.get("kind").and_then(|v| v.as_str()) == Some("lead")
            })
            .collect())
    }

    pub fn claim_next_intent(&self, exploration_id: i64, worker_name: &str) -> Result<Option<ExplorationNode>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let next_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM exploration_nodes
                 WHERE exploration_id=?1 AND kind='intent' AND state='open'
                 ORDER BY priority DESC, id ASC LIMIT 1",
                params![exploration_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = next_id else {
            return Ok(None);
        };
        let changed = conn.execute(
            "UPDATE exploration_nodes SET state='running', owner=?1, updated_at=?2
             WHERE id=?3 AND state='open'",
            params![worker_name, now, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_node(id)
    }

    pub fn update_node_state(&self, node_id: i64, state: &str, blocked_reason: Option<&str>) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let completed = matches!(state, "done" | "met" | "abandoned" | "stopped" | "exhausted");
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE exploration_nodes SET state=?1, blocked_reason=COALESCE(?2, blocked_reason),
             updated_at=?3, completed_at=CASE WHEN ?4=1 THEN ?3 ELSE completed_at END
             WHERE id=?5",
            params![state, blocked_reason, now, completed as i32, node_id],
        )?;
        Ok(())
    }

    /// Ganti payload JSON sebuah node (dipakai untuk mempromosikan dugaan statis).
    pub fn update_node_payload(&self, node_id: i64, payload: &Value) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE exploration_nodes SET payload=?1, updated_at=?2 WHERE id=?3",
            params![payload.to_string(), now, node_id],
        )?;
        Ok(())
    }

    pub fn add_edge(&self, exploration_id: i64, src_id: i64, dst_id: i64, rel: &str) -> Result<()> {
        if src_id == dst_id {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO exploration_edges(exploration_id, src_id, dst_id, rel, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![exploration_id, src_id, dst_id, rel, now],
        )?;
        Ok(())
    }

    pub fn list_edges(&self, exploration_id: i64) -> Result<Vec<ExplorationEdge>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT src_id, dst_id, rel FROM exploration_edges WHERE exploration_id=?1",
        )?;
        let rows = stmt
            .query_map(params![exploration_id], |r| {
                Ok(ExplorationEdge {
                    src_id: r.get(0)?,
                    dst_id: r.get(1)?,
                    rel: r.get(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn link_anchor(&self, node_id: i64, asset_id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO exploration_anchors(node_id, asset_id) VALUES (?1, ?2)",
            params![node_id, asset_id],
        )?;
        Ok(())
    }

    pub fn add_constraint(&self, exploration_id: i64, kind: &str, text: &str, origin: Option<&str>) -> Result<i64> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_constraints(exploration_id, kind, text, origin, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![exploration_id, kind, text, origin, now],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_constraints(&self, exploration_id: i64) -> Result<Vec<ConstraintRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, kind, text, origin FROM task_constraints WHERE exploration_id=?1 ORDER BY id",
        )?;
        let rows = stmt
            .query_map(params![exploration_id], |r| {
                Ok(ConstraintRecord {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    text: r.get(2)?,
                    origin: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // -------------------------------------------------------------------------
    // Asset Graph (with program-computed deduplication keys)
    // -------------------------------------------------------------------------
    pub fn upsert_asset(&self, asset: &NewAsset, anchor_node: Option<i64>) -> Result<AssetRecord> {
        let dedup_key = compute_asset_dedup_key(asset);
        let now = Utc::now().to_rfc3339();
        let tech_json = serde_json::to_string(&asset.technologies)?;
        let extra_json = serde_json::to_string(&asset.extra)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO assets(type, company_id, dedup_key, domain, root_domain, ip, port, url, method, service_name, status_code, page_title, technologies, extra, created_at, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)
             ON CONFLICT(dedup_key) DO UPDATE SET
               status_code = COALESCE(excluded.status_code, assets.status_code),
               page_title = COALESCE(excluded.page_title, assets.page_title),
               technologies = CASE WHEN excluded.technologies <> '[]' THEN excluded.technologies ELSE assets.technologies END,
               extra = CASE WHEN excluded.extra <> '{}' AND excluded.extra <> 'null' THEN excluded.extra ELSE assets.extra END,
               last_seen = excluded.last_seen",
            params![
                asset.asset_type,
                asset.company_id,
                dedup_key,
                asset.domain,
                asset.root_domain,
                asset.ip,
                asset.port,
                asset.url,
                asset.method,
                asset.service_name,
                asset.status_code,
                asset.page_title,
                tech_json,
                extra_json,
                now
            ],
        )?;
        let id: i64 = conn.query_row(
            "SELECT id FROM assets WHERE dedup_key=?1",
            params![dedup_key],
            |r| r.get(0),
        )?;
        if let Some(nid) = anchor_node {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO exploration_anchors(node_id, asset_id) VALUES (?1, ?2)",
                params![nid, id],
            );
        }
        drop(conn);
        self.get_asset(id)?.ok_or_else(|| anyhow!("asset missing after upsert"))
    }

    pub fn get_asset(&self, id: i64) -> Result<Option<AssetRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, type, company_id, dedup_key, domain, root_domain, ip, port, url, method, service_name, status_code, page_title, technologies, extra, last_seen
             FROM assets WHERE id=?1",
            params![id],
            map_asset,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_assets(&self, asset_type: Option<&str>, limit: usize) -> Result<Vec<AssetRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(t) = asset_type {
            let mut stmt = conn.prepare(
                "SELECT id, type, company_id, dedup_key, domain, root_domain, ip, port, url, method, service_name, status_code, page_title, technologies, extra, last_seen
                 FROM assets WHERE type=?1 ORDER BY last_seen DESC LIMIT ?2",
            )?;
            for r in stmt.query_map(params![t, limit as i64], map_asset)? {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, type, company_id, dedup_key, domain, root_domain, ip, port, url, method, service_name, status_code, page_title, technologies, extra, last_seen
                 FROM assets ORDER BY last_seen DESC LIMIT ?1",
            )?;
            for r in stmt.query_map(params![limit as i64], map_asset)? {
                out.push(r?);
            }
        }
        Ok(out)
    }

    /// Assets found by any scan of the website this scan belongs to.
    pub fn list_website_assets(&self, task_id: i64, asset_type: Option<&str>, limit: usize) -> Result<Vec<AssetRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, type, company_id, dedup_key, domain, root_domain, ip, port, url, method, service_name, status_code, page_title, technologies, extra, last_seen
             FROM assets
             WHERE (?2 IS NULL OR type=?2) AND id IN (
               SELECT ea.asset_id FROM exploration_anchors ea
               JOIN exploration_nodes n ON n.id = ea.node_id
               JOIN explorations e ON e.id = n.exploration_id
               WHERE e.website_id = (SELECT website_id FROM explorations WHERE id=?1))
             ORDER BY last_seen DESC LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![task_id, asset_type, limit as i64], map_asset)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Assets known for the website, and which of them this scan has touched.
    pub fn coverage_summary(&self, exploration_id: i64) -> Result<CoverageSummary> {
        let assets = self.list_website_assets(exploration_id, None, 2000)?;
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT ea.asset_id FROM exploration_anchors ea
             JOIN exploration_nodes n ON n.id = ea.node_id
             WHERE n.exploration_id=?1 AND n.kind IN ('intent','fact','finding')",
        )?;
        let tested: std::collections::HashSet<i64> = stmt
            .query_map(params![exploration_id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut counts_by_type = BTreeMap::new();
        let mut untested = Vec::new();
        let mut tested_count = 0usize;
        for a in &assets {
            *counts_by_type.entry(a.asset_type.clone()).or_insert(0) += 1;
            if tested.contains(&a.id) {
                tested_count += 1;
            } else {
                untested.push(a.id);
            }
        }
        Ok(CoverageSummary {
            total_assets: assets.len(),
            tested_assets: tested_count,
            untested_asset_ids: untested,
            counts_by_type,
        })
    }

    // -------------------------------------------------------------------------
    // Activity Stream
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn record_activity(
        &self,
        exploration_id: i64,
        node_id: Option<i64>,
        worker: Option<&str>,
        kind: &str,
        tool: Option<&str>,
        is_error: bool,
        summary: Option<&str>,
        detail: Option<&str>,
        input_tokens: i64,
        output_tokens: i64,
    ) -> Result<ActivityRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO activity(exploration_id, node_id, worker, kind, tool, is_error, summary, detail, input_tokens, output_tokens, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                exploration_id,
                node_id,
                worker,
                kind,
                tool,
                is_error as i32,
                summary,
                detail,
                input_tokens,
                output_tokens,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(ActivityRecord {
            id,
            exploration_id,
            node_id,
            worker: worker.map(str::to_string),
            kind: kind.to_string(),
            tool: tool.map(str::to_string),
            is_error,
            summary: summary.map(str::to_string),
            detail: detail.map(str::to_string),
            input_tokens,
            output_tokens,
            created_at: now,
        })
    }

    pub fn list_activity(&self, exploration_id: i64, limit: usize) -> Result<Vec<ActivityRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, exploration_id, node_id, worker, kind, tool, is_error, summary, detail, input_tokens, output_tokens, created_at
             FROM activity WHERE exploration_id=?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let mut rows = stmt
            .query_map(params![exploration_id, limit as i64], |r| {
                Ok(ActivityRecord {
                    id: r.get(0)?,
                    exploration_id: r.get(1)?,
                    node_id: r.get(2)?,
                    worker: r.get(3)?,
                    kind: r.get(4)?,
                    tool: r.get(5)?,
                    is_error: r.get::<_, i32>(6)? != 0,
                    summary: r.get(7)?,
                    detail: r.get(8)?,
                    input_tokens: r.get(9)?,
                    output_tokens: r.get(10)?,
                    created_at: r.get(11)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.reverse();
        Ok(rows)
    }

    pub fn count_activity(&self, exploration_id: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM activity WHERE exploration_id=?1",
            params![exploration_id],
            |r| r.get(0),
        )?;
        Ok(total)
    }

    // -------------------------------------------------------------------------
    // Findings & Evidence
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn create_finding(
        &self,
        exploration_id: i64,
        node_id: Option<i64>,
        name: &str,
        vuln_class: &str,
        severity: &str,
        confidence: &str,
        proof_basis: &str,
        summary: &str,
        poc: &str,
        measured_impact: &str,
        remediation: &str,
    ) -> Result<FindingRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO findings(exploration_id, node_id, name, vuln_class, severity, confidence, proof_basis, summary, poc, measured_impact, remediation, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                exploration_id,
                node_id,
                name,
                vuln_class,
                severity,
                confidence,
                proof_basis,
                summary,
                poc,
                measured_impact,
                remediation,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_finding(id)?.ok_or_else(|| anyhow!("finding missing after insert"))
    }

    /// Catat temuan bertipe "fungsional" (Bug Fungsional). Memakai ulang tabel findings:
    /// summary = perilaku (diharapkan vs aktual), poc = langkah reproduksi, severity = prioritas.
    #[allow(clippy::too_many_arguments)]
    pub fn create_functional_bug(
        &self,
        exploration_id: i64,
        node_id: Option<i64>,
        name: &str,
        summary: &str,
        poc: &str,
        measured_impact: &str,
        remediation: &str,
        severity: &str,
    ) -> Result<FindingRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO findings(exploration_id, node_id, name, vuln_class, severity, confidence, proof_basis, summary, poc, measured_impact, remediation, finding_type, created_at, updated_at)
             VALUES (?1, ?2, ?3, '', ?4, 'high', 'functional-test', ?5, ?6, ?7, ?8, 'fungsional', ?9, ?9)",
            params![
                exploration_id,
                node_id,
                name,
                severity,
                summary,
                poc,
                measured_impact,
                remediation,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_finding(id)?.ok_or_else(|| anyhow!("finding missing after insert"))
    }

    pub fn get_finding(&self, id: i64) -> Result<Option<FindingRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("SELECT {FINDING_COLS} FROM findings WHERE id=?1"),
            params![id],
            map_finding,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_findings(&self, exploration_id: Option<i64>) -> Result<Vec<FindingRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(eid) = exploration_id {
            let mut stmt = conn.prepare(&format!("SELECT {FINDING_COLS} FROM findings WHERE exploration_id=?1 ORDER BY id DESC"))?;
            for r in stmt.query_map(params![eid], map_finding)? {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(&format!("SELECT {FINDING_COLS} FROM findings ORDER BY id DESC"))?;
            for r in stmt.query_map([], map_finding)? {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn update_finding_status(&self, id: i64, status: &str, verification_status: Option<&str>) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        if let Some(v) = verification_status {
            conn.execute(
                "UPDATE findings SET status=?1, verification_status=?2, updated_at=?3, carried_from=NULL WHERE id=?4",
                params![status, v, now, id],
            )?;
        } else {
            conn.execute(
                "UPDATE findings SET status=?1, updated_at=?2, carried_from=NULL WHERE id=?3",
                params![status, now, id],
            )?;
        }
        Ok(())
    }

    /// Take over what was decided about the same finding in an earlier scan.
    pub fn carry_finding_status(&self, id: i64, status: &str, from_scan: i64) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE findings SET status=?1, updated_at=?2, carried_from=?3 WHERE id=?4",
            params![status, Utc::now().to_rfc3339(), from_scan, id],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Browser verification records (mandatory post-scan verification stage)
    // -------------------------------------------------------------------------
    pub fn set_task_verification(
        &self,
        task_id: i64,
        status: &str,
        summary: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let verified_at = if status == "done" { Some(now.clone()) } else { None };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE explorations SET verification_status=?1,
                 verification_summary=COALESCE(?2, verification_summary),
                 verified_at=COALESCE(?3, verified_at),
                 updated_at=?4
             WHERE id=?5",
            params![status, summary, verified_at, now, task_id],
        )?;
        Ok(())
    }

    /// Record one per-finding verification outcome, then recompute the finding's
    /// aggregate `verification_status`: any `verified` wins; otherwise if every
    /// recorded outcome is `not_reproduced`, mark `disputed`; else leave as-is.
    pub fn record_finding_verification(&self, v: &NewFindingVerification) -> Result<i64> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO finding_verifications(finding_id, task_id, role_label, outcome, notes, evidence_url, traffic_id, screenshot_b64, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                v.finding_id,
                v.task_id,
                v.role_label,
                v.outcome,
                v.notes,
                v.evidence_url,
                v.traffic_id,
                v.screenshot_b64,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();

        let verified_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM finding_verifications WHERE finding_id=?1 AND outcome='verified'",
            params![v.finding_id],
            |r| r.get(0),
        )?;
        let reproducible_total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM finding_verifications WHERE finding_id=?1 AND outcome IN ('verified','not_reproduced')",
            params![v.finding_id],
            |r| r.get(0),
        )?;
        let agg = if verified_count > 0 {
            Some("verified")
        } else if reproducible_total > 0 {
            Some("disputed")
        } else {
            None
        };
        if let Some(status) = agg {
            conn.execute(
                "UPDATE findings SET verification_status=?1, updated_at=?2 WHERE id=?3",
                params![status, now, v.finding_id],
            )?;
        }
        Ok(id)
    }

    pub fn list_finding_verifications(&self, task_id: i64) -> Result<Vec<FindingVerification>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, finding_id, task_id, role_label, outcome, notes, evidence_url, traffic_id, screenshot_b64, created_at
             FROM finding_verifications WHERE task_id=?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![task_id], |r| {
                Ok(FindingVerification {
                    id: r.get(0)?,
                    finding_id: r.get(1)?,
                    task_id: r.get(2)?,
                    role_label: r.get(3)?,
                    outcome: r.get(4)?,
                    notes: r.get(5)?,
                    evidence_url: r.get(6)?,
                    traffic_id: r.get(7)?,
                    screenshot_b64: r.get(8)?,
                    created_at: r.get(9)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn bind_finding_evidence(
        &self,
        finding_id: i64,
        snapshot_id: &str,
        exchange: &TrafficExchangeRecord,
        quote: &str,
        verified: bool,
    ) -> Result<()> {
        let enc_req = self.secrets.seal("evidence_snapshots.req_head", &exchange.req_head)?;
        let enc_resp = self.secrets.seal("evidence_snapshots.resp_head", &exchange.resp_head)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO evidence_snapshots(id, source_traffic_id, task_id, method, url, status_code, req_head, resp_head, req_hash, resp_hash, req_len, resp_len, captured_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                snapshot_id,
                exchange.id,
                exchange.task_id.unwrap_or(0),
                exchange.method,
                exchange.url,
                exchange.status_code,
                enc_req,
                enc_resp,
                exchange.req_hash,
                exchange.resp_hash,
                exchange.req_len,
                exchange.resp_len,
                exchange.captured_at
            ],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO finding_evidence(finding_id, snapshot_id, quote, verified)
             VALUES (?1, ?2, ?3, ?4)",
            params![finding_id, snapshot_id, quote, verified as i32],
        )?;
        if verified {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "UPDATE findings SET verification_status='verified', updated_at=?1 WHERE id=?2",
                params![now, finding_id],
            )?;
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Traffic Store
    // -------------------------------------------------------------------------
    pub fn save_traffic_exchange(&self, ex: &TrafficExchangeRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO traffic_exchanges(id, task_id, method, url, host, status_code, content_type, req_head, resp_head, req_hash, resp_hash, req_len, resp_len, duration_ms, captured_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                ex.id,
                ex.task_id,
                ex.method,
                ex.url,
                ex.host,
                ex.status_code,
                ex.content_type,
                ex.req_head,
                ex.resp_head,
                ex.req_hash,
                ex.resp_hash,
                ex.req_len,
                ex.resp_len,
                ex.duration_ms,
                ex.captured_at
            ],
        )?;
        Ok(())
    }

    pub fn get_traffic_exchange(&self, id: &str) -> Result<Option<TrafficExchangeRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, task_id, method, url, host, status_code, content_type, req_head, resp_head, req_hash, resp_hash, req_len, resp_len, duration_ms, captured_at
             FROM traffic_exchanges WHERE id=?1",
            params![id],
            map_traffic,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn search_traffic(
        &self,
        task_id: Option<i64>,
        host_filter: Option<&str>,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<TrafficExchangeRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, task_id, method, url, host, status_code, content_type, req_head, resp_head, req_hash, resp_hash, req_len, resp_len, duration_ms, captured_at
             FROM traffic_exchanges
             WHERE (?1 IS NULL OR task_id=?1)
               AND (?2 IS NULL OR instr(lower(host), lower(?2)) > 0)
               AND (?3 IS NULL OR instr(lower(method || ' ' || url || ' ' || req_head || ' ' || resp_head), lower(?3)) > 0)
             ORDER BY captured_at DESC LIMIT ?4",
        )?;
        let rows = stmt
            .query_map(params![task_id, host_filter, query, limit as i64], map_traffic)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    // -------------------------------------------------------------------------
    // LLM Profiles & Usage
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_llm_profile(
        &self,
        name: &str,
        format: &str,
        base_url: &str,
        proxy: &str,
        model: &str,
        api_key: &str,
        priority: i32,
        is_default: bool,
        context_window_k: i32,
        max_tokens: i32,
    ) -> Result<LlmProfile> {
        let now = Utc::now().to_rfc3339();
        let api_key = self.llm_key_to_store(|p| p.name == name, api_key, format, base_url)?;
        let sealed_key = self.secrets.seal("llm_profiles.api_key", &api_key)?;
        let sealed_proxy = self.secrets.seal("llm_profiles.proxy", proxy)?;
        let hint = mask_api_key(&api_key);
        let conn = self.conn.lock().unwrap();
        if is_default {
            conn.execute("UPDATE llm_profiles SET is_default=0", [])?;
        }
        conn.execute(
            "INSERT INTO llm_profiles(name, format, base_url, proxy, model, api_key, api_key_hint, priority, is_default, context_window_k, max_tokens, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)
             ON CONFLICT(name) DO UPDATE SET
               format=excluded.format,
               base_url=excluded.base_url,
               proxy=excluded.proxy,
               model=excluded.model,
               api_key=excluded.api_key,
               api_key_hint=excluded.api_key_hint,
               priority=excluded.priority,
               is_default=excluded.is_default,
               context_window_k=excluded.context_window_k,
               max_tokens=excluded.max_tokens,
               updated_at=excluded.updated_at",
            params![
                name,
                format,
                base_url,
                sealed_proxy,
                model,
                sealed_key,
                hint,
                priority,
                is_default as i32,
                context_window_k,
                max_tokens,
                now
            ],
        )?;
        drop(conn);
        self.list_llm_profiles()?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| anyhow!("profile missing after upsert"))
    }

    /// The key typed in, or the saved one when the field was left empty.
    fn llm_key_to_store(&self, is_it: impl Fn(&LlmProfile) -> bool, typed: &str, format: &str, base_url: &str) -> Result<String> {
        if !typed.trim().is_empty() {
            return Ok(typed.to_string());
        }
        match self.list_llm_profiles()?.iter().find(|p| is_it(p)) {
            Some(saved) => saved.key_for(format, base_url),
            None => Ok(String::new()),
        }
    }

    pub fn list_llm_profiles(&self) -> Result<Vec<LlmProfile>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, format, base_url, proxy, model, api_key, api_key_hint, priority, is_default, pool_exclude, context_window_k, max_tokens
             FROM llm_profiles ORDER BY is_default DESC, priority DESC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, i32>(8)?,
                    r.get::<_, i32>(9)? != 0,
                    r.get::<_, i32>(10)? != 0,
                    r.get::<_, i32>(11)?,
                    r.get::<_, i32>(12)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, name, format, base_url, enc_proxy, model, enc_key, hint, priority, is_default, pool_exclude, cwk, mt) in rows {
            out.push(LlmProfile {
                id,
                name,
                format,
                base_url,
                proxy: self.secrets.open("llm_profiles.proxy", &enc_proxy)?,
                model,
                api_key: self.secrets.open("llm_profiles.api_key", &enc_key)?,
                api_key_hint: hint,
                priority,
                is_default,
                pool_exclude,
                context_window_k: cwk,
                max_tokens: mt,
            });
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_llm_profile(
        &self,
        id: i64,
        name: &str,
        format: &str,
        base_url: &str,
        proxy: &str,
        model: &str,
        api_key: &str,
        priority: i32,
        is_default: bool,
        context_window_k: i32,
        max_tokens: i32,
    ) -> Result<LlmProfile> {
        let now = Utc::now().to_rfc3339();
        let api_key = self.llm_key_to_store(|p| p.id == id, api_key, format, base_url)?;
        let sealed_key = self.secrets.seal("llm_profiles.api_key", &api_key)?;
        let sealed_proxy = self.secrets.seal("llm_profiles.proxy", proxy)?;
        let hint = mask_api_key(&api_key);
        let conn = self.conn.lock().unwrap();
        if is_default {
            conn.execute("UPDATE llm_profiles SET is_default=0 WHERE id<>?1", params![id])?;
        }
        let changed = conn.execute(
            "UPDATE llm_profiles SET
               name=?1,
               format=?2,
               base_url=?3,
               proxy=CASE WHEN ?4 <> '' THEN ?4 ELSE proxy END,
               model=?5,
               api_key=?6,
               api_key_hint=?7,
               priority=?8,
               is_default=?9,
               context_window_k=?10,
               max_tokens=?11,
               updated_at=?12
             WHERE id=?13",
            params![
                name,
                format,
                base_url,
                sealed_proxy,
                model,
                sealed_key,
                hint,
                priority,
                is_default as i32,
                context_window_k,
                max_tokens,
                now,
                id
            ],
        )?;
        if changed == 0 {
            return Err(anyhow!(tr!("Layanan AI #{} tidak ditemukan.", "AI service #{} not found.", id)));
        }
        drop(conn);
        self.list_llm_profiles()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow!("profile #{} missing after update", id))
    }

    pub fn delete_llm_profile(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM llm_profiles WHERE id=?1", params![id])?;
        Ok(deleted > 0)
    }

    pub fn record_llm_usage(
        &self,
        exploration_id: Option<i64>,
        profile_name: &str,
        model: &str,
        role: &str,
        input_tokens: i64,
        output_tokens: i64,
        cost_micros: i64,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO llm_usage(exploration_id, profile_name, model, role, input_tokens, output_tokens, cost_micros, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![exploration_id, profile_name, model, role, input_tokens, output_tokens, cost_micros, now],
        )?;
        Ok(())
    }

    pub fn task_usage_totals(&self, exploration_id: i64) -> Result<(i64, i64, i64)> {
        let conn = self.conn.lock().unwrap();
        let (tokens, turns, cost): (i64, i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(input_tokens + output_tokens), 0), COUNT(*), COALESCE(SUM(cost_micros), 0)
             FROM llm_usage WHERE exploration_id=?1",
            params![exploration_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok((tokens, turns, cost))
    }

    /// What the search itself used. Verifying and preparing fixes have limits of their own.
    pub fn search_usage_totals(&self, exploration_id: i64) -> Result<(i64, i64, i64)> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row(
            "SELECT COALESCE(SUM(input_tokens + output_tokens), 0), COUNT(*), COALESCE(SUM(cost_micros), 0)
             FROM llm_usage WHERE exploration_id=?1 AND role NOT IN ('remediation','verifier','functional','retest')",
            params![exploration_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    // -------------------------------------------------------------------------
    // Intercept Rules & Pending Approvals
    // -------------------------------------------------------------------------
    pub fn create_intercept_rule(
        &self,
        name: &str,
        tool_name: &str,
        match_type: &str,
        pattern: &str,
        action: &str,
        priority: i32,
    ) -> Result<InterceptRuleRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO intercept_rules(name, tool_name, match_type, pattern, action, priority, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
            params![name, tool_name, match_type, pattern, action, priority, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(InterceptRuleRecord {
            id,
            name: name.to_string(),
            tool_name: tool_name.to_string(),
            match_type: match_type.to_string(),
            pattern: pattern.to_string(),
            action: action.to_string(),
            priority,
            enabled: true,
        })
    }

    pub fn list_intercept_rules(&self) -> Result<Vec<InterceptRuleRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, tool_name, match_type, pattern, action, priority, enabled
             FROM intercept_rules ORDER BY priority DESC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(InterceptRuleRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    tool_name: r.get(2)?,
                    match_type: r.get(3)?,
                    pattern: r.get(4)?,
                    action: r.get(5)?,
                    priority: r.get(6)?,
                    enabled: r.get::<_, i32>(7)? != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn create_pending_approval(
        &self,
        exploration_id: Option<i64>,
        agent_name: &str,
        tool_name: &str,
        input_json: &str,
        reason: &str,
    ) -> Result<InterceptPendingRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO intercept_pending(exploration_id, agent_name, tool_name, input_json, reason, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
            params![exploration_id, agent_name, tool_name, input_json, reason, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(InterceptPendingRecord {
            id,
            exploration_id,
            agent_name: agent_name.to_string(),
            tool_name: tool_name.to_string(),
            input_json: input_json.to_string(),
            reason: reason.to_string(),
            status: "pending".to_string(),
            decided_by: None,
            decision_note: None,
            created_at: now,
        })
    }

    pub fn decide_pending_approval(
        &self,
        id: i64,
        approved: bool,
        decided_by: &str,
        note: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let status = if approved { "approved" } else { "denied" };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE intercept_pending SET status=?1, decided_by=?2, decision_note=?3, decided_at=?4 WHERE id=?5",
            params![status, decided_by, note, now, id],
        )?;
        Ok(())
    }

    /// Deny every request that is still open.
    pub fn close_pending_approvals(&self, note: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE intercept_pending SET status='denied', decided_by='system', decision_note=?1, decided_at=?2 WHERE status='pending'",
            params![note, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_pending_approvals(&self, task_id: Option<i64>, only_pending: bool) -> Result<Vec<InterceptPendingRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, exploration_id, agent_name, tool_name, input_json, reason, status, decided_by, decision_note, created_at
             FROM intercept_pending
             WHERE (?1 IS NULL OR exploration_id=?1) AND (status='pending' OR NOT ?2)
             ORDER BY id DESC LIMIT CASE WHEN ?2 THEN -1 ELSE 100 END",
        )?;
        let rows = stmt
            .query_map(params![task_id, only_pending], |r| {
                Ok(InterceptPendingRecord {
                    id: r.get(0)?,
                    exploration_id: r.get(1)?,
                    agent_name: r.get(2)?,
                    tool_name: r.get(3)?,
                    input_json: r.get(4)?,
                    reason: r.get(5)?,
                    status: r.get(6)?,
                    decided_by: r.get(7)?,
                    decision_note: r.get(8)?,
                    created_at: r.get(9)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // -------------------------------------------------------------------------
    // Graph Overview (compact projection fed to the Planner each round)
    // -------------------------------------------------------------------------
    /// Fixes of this scan that are in the project's code now.
    pub fn count_applied_patches(&self, task_id: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM finding_patches WHERE exploration_id=?1 AND status IN ('applied','verified_fixed')",
            params![task_id],
            |r| r.get(0),
        )?)
    }

    pub fn build_graph_overview(&self, exploration_id: i64) -> Result<Value> {
        let nodes = self.list_nodes(exploration_id, None)?;
        let edges = self.list_edges(exploration_id)?;
        let findings = self.list_findings(Some(exploration_id))?;
        let scope = self.list_task_scope(exploration_id)?;
        let coverage = self.coverage_summary(exploration_id)?;

        let mut parents: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut yields: HashMap<i64, Vec<i64>> = HashMap::new();
        for e in &edges {
            if e.rel == "derived_from" || e.rel == "spawns" {
                parents.entry(e.dst_id).or_default().push(e.src_id);
            }
            if e.rel == "yields" || e.rel == "proves" {
                yields.entry(e.src_id).or_default().push(e.dst_id);
            }
        }

        let goals: Vec<Value> = nodes
            .iter()
            .filter(|n| n.kind == "goal")
            .map(|n| json!({"id": n.id, "state": n.state, "text": n.payload.get("text").or(n.payload.get("summary"))}))
            .collect();
        let intents: Vec<Value> = nodes
            .iter()
            .filter(|n| n.kind == "intent")
            .map(|n| {
                json!({
                    "id": n.id,
                    "state": n.state,
                    "priority": n.priority,
                    "summary": n.payload.get("summary"),
                    "asset_ids": n.payload.get("asset_ids"),
                    "parents": parents.get(&n.id).cloned().unwrap_or_default(),
                    "yields": yields.get(&n.id).cloned().unwrap_or_default(),
                })
            })
            .collect();
        let facts: Vec<Value> = nodes
            .iter()
            .filter(|n| n.kind == "fact")
            .map(|n| json!({"id": n.id, "state": n.state, "source": n.payload.get("source"), "summary": n.payload.get("summary")}))
            .collect();
        let hints: Vec<Value> = nodes
            .iter()
            .filter(|n| n.kind == "hint" && n.state == "active")
            .map(|n| json!({"id": n.id, "origin": n.origin, "text": n.payload.get("text")}))
            .collect();

        Ok(json!({
            "goals": goals,
            "intents": intents,
            "facts": facts,
            "hints": hints,
            "findings_count": findings.len(),
            "scope": scope,
            "coverage": coverage
        }))
    }

    // -------------------------------------------------------------------------
    // Real Scan Progress Computation (0% - 100%)
    // -------------------------------------------------------------------------
    pub fn compute_task_progress(&self, exploration_id: i64) -> Result<TaskProgress> {
        let task = self.get_task(exploration_id)?;
        let nodes = self.list_nodes(exploration_id, None)?;
        let findings = self.list_findings(Some(exploration_id))?;
        let traffic = self.search_traffic(Some(exploration_id), None, None, 1)?;
        let coverage = self.coverage_summary(exploration_id)?;

        let total_goals = nodes.iter().filter(|n| n.kind == "goal").count();
        let met_goals = nodes
            .iter()
            .filter(|n| n.kind == "goal" && (n.state == "met" || n.state == "abandoned"))
            .count();
        let total_intents = nodes.iter().filter(|n| n.kind == "intent").count();
        let done_intents = nodes
            .iter()
            .filter(|n| n.kind == "intent" && n.state == "done")
            .count();
        let running_intents = nodes
            .iter()
            .filter(|n| n.kind == "intent" && n.state == "running")
            .count();
        let facts_count = nodes.iter().filter(|n| n.kind == "fact").count();
        let findings_count = findings.len();
        let assets_count = coverage.tested_assets;

        let status = task.as_ref().map_or("", |t| t.status.as_str());
        let verification = task.as_ref().map_or("", |t| t.verification_status.as_str());
        // A finished scan still has to prove its findings in a browser.
        let is_verifying = verification == "running" || (status == "achieved" && verification == "pending");
        let (percent, phase) = if is_verifying {
            (99u8, tr!("Memverifikasi temuan lewat browser", "Verifying findings in a browser"))
        } else if status == "achieved" {
            (100u8, tr!("Selesai", "Finished"))
        } else {
            let mut p: f64 = 0.0;
            // Stage 1: Goal decomposition (15%)
            if total_goals > 0 {
                p += 15.0;
            }
            // Stage 2: Surface discovery (15%)
            if assets_count > 0 || !traffic.is_empty() {
                p += 15.0;
            }
            // Stage 3: Intent execution (40%)
            if total_intents > 0 {
                let ratio = (done_intents as f64 + running_intents as f64 * 0.35) / (total_intents as f64).max(3.0);
                p += ratio.min(1.0) * 40.0;
            }
            // Stage 4: Goal verification (30%)
            if total_goals > 0 {
                p += (met_goals as f64 / total_goals as f64) * 30.0;
            }
            let pct = (p.round() as u8).min(98);
            let label = if status == "open" && total_goals == 0 {
                tr!("Siap dijalankan", "Ready to run")
            } else if total_goals == 0 {
                tr!("Menyusun tujuan", "Setting goals")
            } else if assets_count == 0 && traffic.is_empty() {
                tr!("Memetakan halaman", "Mapping pages")
            } else if running_intents > 0 {
                tr!("Menguji ({}/{} tugas)", "Testing ({}/{} tasks)", done_intents, total_intents)
            } else if met_goals > 0 {
                tr!("Membuktikan temuan ({}/{} tujuan)", "Proving findings ({}/{} goals)", met_goals, total_goals)
            } else {
                tr!("Merencanakan ronde berikutnya ({}/{} tugas)", "Planning the next round ({}/{} tasks)", done_intents, total_intents)
            };
            (pct, label)
        };

        Ok(TaskProgress {
            percent,
            phase,
            met_goals,
            total_goals,
            done_intents,
            total_intents,
            running_intents,
            facts_count,
            findings_count,
            assets_count,
        })
    }

    // -------------------------------------------------------------------------
    // Skills / Playbooks Manager
    // -------------------------------------------------------------------------
    /// Install the built-in playbooks and show them in `lang`. A playbook the
    /// operator changed no longer matches any built-in text and is left alone.
    pub fn sync_builtin_skills(&self, dir: &Path, lang: Lang) -> Result<usize> {
        let id = read_playbooks(&dir.join(Lang::Id.code()), Lang::Id)?;
        let en = read_playbooks(&dir.join(Lang::En.code()), Lang::En)?;
        self.sync_playbooks(&id, &en, lang)
    }

    /// Install the built-in playbooks from the source this build uses: bytes
    /// embedded in the exe when packaged (spec §5), the on-disk `skills/` folder
    /// otherwise. Call sites stay free of `#[cfg]`.
    pub fn sync_builtin_skills_auto(&self, lang: Lang) -> Result<usize> {
        #[cfg(feature = "packaged")]
        {
            let id = crate::pack::embedded_playbooks(Lang::Id);
            let en = crate::pack::embedded_playbooks(Lang::En);
            self.sync_playbooks(&id, &en, lang)
        }
        #[cfg(not(feature = "packaged"))]
        {
            self.sync_builtin_skills(Path::new(crate::SKILLS_DIR), lang)
        }
    }

    /// Install the given playbooks and show them in `lang`, from any source. A
    /// playbook the operator changed no longer matches any built-in text and is
    /// left alone.
    fn sync_playbooks(
        &self,
        id: &BTreeMap<String, Playbook>,
        en: &BTreeMap<String, Playbook>,
        lang: Lang,
    ) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let mut changed = 0usize;
        for (slug, text) in if lang == Lang::Id { id } else { en } {
            let stored = tx
                .query_row("SELECT name, category, content FROM skills WHERE slug=?1 AND is_builtin=1", params![slug], |r| {
                    Ok(Playbook { name: r.get(0)?, category: r.get(1)?, content: normalized(&r.get::<_, String>(2)?) })
                })
                .optional()?;
            let untouched = |p: &Playbook| id.get(slug) == Some(p) || en.get(slug) == Some(p);
            changed += match stored {
                None => tx.execute(
                    "INSERT OR IGNORE INTO skills(slug, name, category, content, enabled, is_builtin, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 1, 1, ?5, ?5)",
                    params![slug, text.name, text.category, text.content, now],
                )?,
                Some(p) if p != *text && untouched(&p) => tx.execute(
                    "UPDATE skills SET name=?2, category=?3, content=?4, updated_at=?5 WHERE slug=?1",
                    params![slug, text.name, text.category, text.content, now],
                )?,
                Some(_) => 0,
            };
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn list_skills(&self) -> Result<Vec<SkillRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, slug, name, category, content, enabled, is_builtin, updated_at
             FROM skills ORDER BY slug ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SkillRecord {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    name: r.get(2)?,
                    category: r.get(3)?,
                    content: r.get(4)?,
                    enabled: r.get::<_, i32>(5)? != 0,
                    is_builtin: r.get::<_, i32>(6)? != 0,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn upsert_skill(
        &self,
        slug: &str,
        name: &str,
        category: &str,
        content: &str,
        enabled: bool,
    ) -> Result<SkillRecord> {
        let now = Utc::now().to_rfc3339();
        let clean_slug: String = slug
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO skills(slug, name, category, content, enabled, is_builtin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)
             ON CONFLICT(slug) DO UPDATE SET
               name=excluded.name,
               category=excluded.category,
               content=excluded.content,
               enabled=excluded.enabled,
               updated_at=excluded.updated_at",
            params![clean_slug, name.trim(), category.trim(), content, enabled as i32, now],
        )?;
        drop(conn);
        self.list_skills()?
            .into_iter()
            .find(|s| s.slug == clean_slug)
            .ok_or_else(|| anyhow!("skill missing after upsert"))
    }

    pub fn update_skill_by_id(
        &self,
        id: i64,
        name: &str,
        category: &str,
        content: &str,
        enabled: bool,
    ) -> Result<SkillRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE skills SET name=?1, category=?2, content=?3, enabled=?4, updated_at=?5 WHERE id=?6",
            params![name.trim(), category.trim(), content, enabled as i32, now, id],
        )?;
        if changed == 0 {
            return Err(anyhow!(tr!("Panduan #{} tidak ditemukan.", "Playbook #{} not found.", id)));
        }
        drop(conn);
        self.list_skills()?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("skill #{} missing after update", id))
    }

    pub fn delete_skill(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM skills WHERE id=?1", params![id])?;
        Ok(deleted > 0)
    }

    pub fn active_skills_prompt_summary(&self) -> String {
        let Ok(skills) = self.list_skills() else {
            return String::new();
        };
        let active: Vec<SkillRecord> = skills.into_iter().filter(|s| s.enabled).collect();
        if active.is_empty() {
            return String::new();
        }
        let mut out = String::from("\n\n[Active Security Playbooks / Skills (follow systematically)]:\n");
        for s in active {
            out.push_str(&format!("- [{}] {}: {}\n", s.category, s.name, s.slug));
        }
        out.push_str("Use `read_skill(slug)` when you need the full detailed checklist for a playbook.");
        out
    }

    // -------------------------------------------------------------------------
    // Finding Patches (GitLab-style Code Remediation & Auto-Retest)
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn create_finding_patch(
        &self,
        finding_id: i64,
        exploration_id: i64,
        file_path: &str,
        root_cause: &str,
        original_code: &str,
        patched_code: &str,
        unified_diff: &str,
        search_block: &str,
        replace_block: &str,
    ) -> Result<FindingPatchRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO finding_patches(finding_id, exploration_id, file_path, root_cause, original_code, patched_code, unified_diff, search_block, replace_block, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?9, ?10, 'proposed', ?8, ?8)",
            params![
                finding_id,
                exploration_id,
                file_path,
                root_cause,
                original_code,
                patched_code,
                unified_diff,
                now,
                search_block,
                replace_block
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_finding_patch(id)?
            .ok_or_else(|| anyhow!("finding patch missing after insert"))
    }

    pub fn get_finding_patch(&self, id: i64) -> Result<Option<FindingPatchRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("SELECT {PATCH_COLS} FROM finding_patches WHERE id=?1"),
            params![id],
            map_patch,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Every fix that counts for a finding, newest first.
    pub fn list_finding_patches(&self, finding_id: i64) -> Result<Vec<FindingPatchRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PATCH_COLS} FROM finding_patches
             WHERE finding_id=?1 OR id IN (SELECT patch_id FROM patch_findings WHERE finding_id=?1) ORDER BY id DESC"
        ))?;
        let mut patches = stmt
            .query_map(params![finding_id], map_patch)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for p in patches.iter_mut().filter(|p| p.finding_id != finding_id) {
            p.shared_with.push(p.finding_id);
            p.shared_with.retain(|id| *id != finding_id);
            p.shared_with.sort_unstable();
        }
        Ok(patches)
    }

    /// A retest from before the change says nothing about it, so it is forgotten.
    pub fn update_patch_status(
        &self,
        id: i64,
        status: &str,
        backup_path: Option<&str>,
        retest_result: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE finding_patches SET
               status=?1,
               backup_path=COALESCE(?2, backup_path),
               retest_result=COALESCE(?3, ''),
               retest_state='',
               updated_at=?4
             WHERE id=?5",
            params![status, backup_path, retest_result, now, id],
        )?;
        Ok(())
    }

    pub fn list_finding_evidence_traffic_ids(&self, finding_id: i64) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT es.source_traffic_id FROM finding_evidence fe
             JOIN evidence_snapshots es ON es.id = fe.snapshot_id
             WHERE fe.finding_id=?1",
        )?;
        let rows = stmt
            .query_map(params![finding_id], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

const TASK_COLS: &str = "id, title, description, goal, status, company_id, target_gate, turbo_mode, llm_rotate, round_no, verification_status, verification_summary, verified_at, created_at, updated_at, website_id, scan_type, end_reason, fixes_paused";

fn map_task(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    Ok(TaskRecord {
        id: r.get(0)?,
        title: r.get(1)?,
        description: r.get(2)?,
        goal: r.get(3)?,
        status: r.get(4)?,
        company_id: r.get(5)?,
        target_gate: r.get::<_, i32>(6)? != 0,
        turbo_mode: r.get::<_, i32>(7)? != 0,
        llm_rotate: r.get::<_, i32>(8)? != 0,
        round_no: r.get(9)?,
        verification_status: r.get(10)?,
        verification_summary: r.get(11)?,
        verified_at: r.get(12)?,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
        website_id: r.get(15)?,
        scan_type: r.get(16)?,
        end_reason: r.get(17)?,
        fixes_paused: r.get(18)?,
    })
}

const PATCH_COLS: &str = "id, finding_id, exploration_id, file_path, root_cause, original_code, patched_code, unified_diff, status, backup_path, retest_result, created_at, updated_at, search_block, replace_block,
    (SELECT json_group_array(l.finding_id) FROM patch_findings l WHERE l.patch_id=finding_patches.id), stale, retest_state";

fn map_patch(r: &rusqlite::Row<'_>) -> rusqlite::Result<FindingPatchRecord> {
    Ok(FindingPatchRecord {
        id: r.get(0)?,
        finding_id: r.get(1)?,
        exploration_id: r.get(2)?,
        file_path: r.get(3)?,
        root_cause: r.get(4)?,
        original_code: r.get(5)?,
        patched_code: r.get(6)?,
        unified_diff: r.get(7)?,
        status: r.get(8)?,
        backup_path: r.get(9)?,
        retest_result: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        search_block: r.get(13)?,
        replace_block: r.get(14)?,
        shared_with: serde_json::from_str(&r.get::<_, String>(15)?).unwrap_or_default(),
        stale: r.get(16)?,
        retest_state: r.get(17)?,
    })
}

fn map_node(r: &rusqlite::Row<'_>) -> rusqlite::Result<ExplorationNode> {
    let raw: String = r.get(3)?;
    Ok(ExplorationNode {
        id: r.get(0)?,
        exploration_id: r.get(1)?,
        kind: r.get(2)?,
        payload: serde_json::from_str(&raw).unwrap_or(json!({})),
        priority: r.get(4)?,
        state: r.get(5)?,
        origin: r.get(6)?,
        owner: r.get(7)?,
        blocked_reason: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

fn map_asset(r: &rusqlite::Row<'_>) -> rusqlite::Result<AssetRecord> {
    let tech_raw: String = r.get(13)?;
    let extra_raw: String = r.get(14)?;
    Ok(AssetRecord {
        id: r.get(0)?,
        asset_type: r.get(1)?,
        company_id: r.get(2)?,
        dedup_key: r.get(3)?,
        domain: r.get(4)?,
        root_domain: r.get(5)?,
        ip: r.get(6)?,
        port: r.get(7)?,
        url: r.get(8)?,
        method: r.get(9)?,
        service_name: r.get(10)?,
        status_code: r.get(11)?,
        page_title: r.get(12)?,
        technologies: serde_json::from_str(&tech_raw).unwrap_or_default(),
        extra: serde_json::from_str(&extra_raw).unwrap_or(json!({})),
        last_seen: r.get(15)?,
    })
}

const FINDING_COLS: &str = "id, exploration_id, node_id, name, vuln_class, severity, confidence, proof_basis, status, verification_status,
    summary, poc, measured_impact, remediation, report_md, created_at, updated_at, finding_type, carried_from";

fn map_finding(r: &rusqlite::Row<'_>) -> rusqlite::Result<FindingRecord> {
    Ok(FindingRecord {
        id: r.get(0)?,
        exploration_id: r.get(1)?,
        node_id: r.get(2)?,
        name: r.get(3)?,
        vuln_class: r.get(4)?,
        severity: r.get(5)?,
        confidence: r.get(6)?,
        proof_basis: r.get(7)?,
        status: r.get(8)?,
        verification_status: r.get(9)?,
        summary: r.get(10)?,
        poc: r.get(11)?,
        measured_impact: r.get(12)?,
        remediation: r.get(13)?,
        report_md: r.get(14)?,
        finding_type: r.get(17)?,
        carried_from: r.get(18)?,
        created_at: r.get(15)?,
        updated_at: r.get(16)?,
    })
}

fn map_traffic(r: &rusqlite::Row<'_>) -> rusqlite::Result<TrafficExchangeRecord> {
    Ok(TrafficExchangeRecord {
        id: r.get(0)?,
        task_id: r.get(1)?,
        method: r.get(2)?,
        url: r.get(3)?,
        host: r.get(4)?,
        status_code: r.get(5)?,
        content_type: r.get(6)?,
        req_head: r.get(7)?,
        resp_head: r.get(8)?,
        req_hash: r.get(9)?,
        resp_hash: r.get(10)?,
        req_len: r.get(11)?,
        resp_len: r.get(12)?,
        duration_ms: r.get(13)?,
        captured_at: r.get(14)?,
    })
}

fn compute_asset_dedup_key(a: &NewAsset) -> String {
    match a.asset_type.as_str() {
        "root_domain" => format!("root:{}", a.domain.as_deref().unwrap_or("").to_ascii_lowercase()),
        "subdomain" => format!("sub:{}", a.domain.as_deref().unwrap_or("").to_ascii_lowercase()),
        "ip" => format!("ip:{}", a.ip.as_deref().unwrap_or("").to_ascii_lowercase()),
        "service" => {
            if let Some(u) = &a.url {
                format!("svc:http:{}", u.trim_end_matches('/'))
            } else {
                format!(
                    "svc:other:{}:{}:{}:{}",
                    a.domain.as_deref().unwrap_or(""),
                    a.ip.as_deref().unwrap_or(""),
                    a.port.unwrap_or(0),
                    a.service_name.as_deref().unwrap_or("")
                )
            }
        }
        "endpoint" => format!(
            "ep:{}:{}",
            a.method.as_deref().unwrap_or("GET").to_ascii_uppercase(),
            a.url.as_deref().unwrap_or("")
        ),
        _ => format!(
            "app:{}:{}",
            a.domain.as_deref().unwrap_or(""),
            a.url.as_deref().unwrap_or("")
        ),
    }
}

fn mask_api_key(key: &str) -> String {
    if key.len() <= 8 {
        if key.is_empty() {
            String::new()
        } else {
            "****".to_string()
        }
    } else {
        format!("{}…{}", &key[..4], &key[key.len() - 4..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_finding_type_defaults_and_functional_bug() {
        let db = Database::open_in_memory(SecretBox::from_bytes([5u8; 32])).unwrap();
        let task = db
            .create_task(
                "App",
                "s",
                "g",
                &[("domain".into(), "e.com".into())],
                true,
                false,
                false,
            )
            .unwrap();
        let sec = db
            .create_finding(
                task.id, None, "SQLi", "SQLi", "High", "high", "executed", "sum", "poc", "impact",
                "fix",
            )
            .unwrap();
        assert_eq!(sec.finding_type, "keamanan");
        let bug = db
            .create_functional_bug(
                task.id,
                None,
                "Approve gagal",
                "Diharapkan tersimpan; nyatanya 500",
                "1. buka /x",
                "",
                "Perbaiki handler",
                "Medium",
            )
            .unwrap();
        assert_eq!(bug.finding_type, "fungsional");
        assert_eq!(db.list_findings(Some(task.id)).unwrap().len(), 2);
    }

    #[test]
    fn test_migration_adds_finding_type_to_legacy_findings() {
        // Simulate a database created BEFORE the finding_type column existed.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE findings (id INTEGER PRIMARY KEY, report_md TEXT NOT NULL DEFAULT '', created_at TEXT, updated_at TEXT);",
        )
        .unwrap();
        Database::run_migrations(&conn);
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(findings)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(cols.iter().any(|c| c == "finding_type"), "migration must add finding_type, got {:?}", cols);
    }

    #[test]
    fn test_dual_graph_and_coverage() {
        let db = Database::open_in_memory(SecretBox::from_bytes([1u8; 32])).unwrap();
        let task = db
            .create_task(
                "Target Audit",
                "Test scope",
                "Find auth bypass",
                &[("domain".into(), "example.com".into())],
                true,
                false,
                false,
            )
            .unwrap();
        let intent = db
            .add_node(task.id, "intent", json!({"summary": "Probe login"}), 10, "open", Some("planner"))
            .unwrap();
        let asset = db
            .upsert_asset(
                &NewAsset {
                    asset_type: "endpoint".into(),
                    company_id: None,
                    domain: Some("example.com".into()),
                    root_domain: Some("example.com".into()),
                    ip: None,
                    port: Some(443),
                    url: Some("https://example.com/login".into()),
                    method: Some("POST".into()),
                    service_name: Some("http".into()),
                    status_code: Some(200),
                    page_title: Some("Login".into()),
                    technologies: vec!["nginx".into()],
                    extra: json!({}),
                },
                Some(intent.id),
            )
            .unwrap();
        let cov = db.coverage_summary(task.id).unwrap();
        assert_eq!(cov.total_assets, 1);
        assert_eq!(cov.tested_assets, 1);
        assert_eq!(asset.asset_type, "endpoint");
    }

    #[test]
    fn test_verification_persist_and_finding_status() {
        let db = Database::open_in_memory(SecretBox::from_bytes([2u8; 32])).unwrap();
        let task = db
            .create_task(
                "v",
                "",
                "goal",
                &[("domain".into(), "example.com".into())],
                true,
                false,
                false,
            )
            .unwrap();
        // Fresh task defaults to pending verification.
        assert_eq!(db.get_task(task.id).unwrap().unwrap().verification_status, "pending");

        let f = db
            .create_finding(task.id, None, "XSS", "xss", "High", "high", "executed-live", "s", "poc", "", "")
            .unwrap();
        db.record_finding_verification(&NewFindingVerification {
            finding_id: f.id,
            task_id: task.id,
            role_label: "Admin".into(),
            outcome: "verified".into(),
            notes: "re-login ok".into(),
            evidence_url: "http://x/".into(),
            traffic_id: None,
            screenshot_b64: String::new(),
        })
        .unwrap();

        let list = db.list_finding_verifications(task.id).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].outcome, "verified");
        // Aggregate: a verified record flips the finding's verification_status.
        assert_eq!(db.list_findings(Some(task.id)).unwrap()[0].verification_status, "verified");

        db.set_task_verification(task.id, "done", Some("1 verified")).unwrap();
        let t = db.get_task(task.id).unwrap().unwrap();
        assert_eq!(t.verification_status, "done");
        assert!(t.verified_at.is_some());
    }

    #[test]
    fn test_progress_verifying_phase() {
        let db = Database::open_in_memory(SecretBox::from_bytes([5u8; 32])).unwrap();
        let task = db
            .create_task("vp", "", "g", &[("domain".into(), "example.com".into())], true, false, false)
            .unwrap();
        db.set_task_verification(task.id, "running", None).unwrap();
        let p = db.compute_task_progress(task.id).unwrap();
        assert_eq!(p.phase, "Memverifikasi temuan lewat browser");
        assert!(p.percent < 100);
    }

    fn mem_db() -> Database {
        Database::open_in_memory(SecretBox::from_bytes([6u8; 32])).unwrap()
    }

    fn scan_on(db: &Database, website: i64) -> i64 {
        db.create_website_scan(website, "S", "", "g", "custom", true, false, false).unwrap().id
    }

    fn found_asset(db: &Database, scan: i64, url: &str) {
        let intent = db.add_node(scan, "intent", json!({"summary": url}), 1, "open", None).unwrap();
        let asset = NewAsset { asset_type: "endpoint".into(), url: Some(url.into()), ..Default::default() };
        db.upsert_asset(&asset, Some(intent.id)).unwrap();
    }

    #[test]
    fn old_scan_traffic_survives_newer_scans() {
        let db = mem_db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let (old, new) = (scan_on(&db, site), scan_on(&db, site));
        let save = |scan: i64, n: usize, url: &str| {
            db.save_traffic_exchange(&TrafficExchangeRecord {
                id: format!("{scan}-{n}"),
                task_id: Some(scan),
                method: "GET".into(),
                url: url.into(),
                host: "a.id".into(),
                captured_at: format!("2026-01-01T00:00:00.{n:04}Z"),
                ..Default::default()
            })
            .unwrap()
        };
        save(old, 0, "http://a.id/diskon_50%");
        (1..=600).for_each(|n| save(new, n, "http://a.id/x"));

        assert_eq!(db.search_traffic(Some(old), None, None, 100).unwrap().len(), 1);
        assert_eq!(db.search_traffic(None, Some("A.ID"), Some("DISKON_50%"), 100).unwrap().len(), 1);
        assert_eq!(db.search_traffic(None, None, Some("diskonx50"), 100).unwrap().len(), 0);
        assert_eq!(db.search_traffic(Some(new), None, None, 100).unwrap()[0].id, format!("{new}-600"));
    }

    #[test]
    fn assets_are_counted_per_scan() {
        let db = mem_db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let (a, b) = (scan_on(&db, site), scan_on(&db, site));
        found_asset(&db, a, "http://a.id/satu");
        found_asset(&db, b, "http://a.id/dua");
        assert_eq!(db.compute_task_progress(a).unwrap().assets_count, 1);
        let coverage = db.coverage_summary(a).unwrap();
        assert_eq!((coverage.tested_assets, coverage.total_assets), (1, 2));
    }

    #[test]
    fn ai_sees_only_assets_of_its_website() {
        let db = mem_db();
        let a = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let b = db.create_website("B", "http://b.id", &[]).unwrap().id;
        let (a1, a2, other) = (scan_on(&db, a), scan_on(&db, a), scan_on(&db, b));
        found_asset(&db, a1, "http://a.id/satu");
        found_asset(&db, a2, "http://a.id/dua");
        found_asset(&db, other, "http://b.id/lain");
        let found = db.list_website_assets(a2, None, 50).unwrap();
        let mut urls: Vec<_> = found.into_iter().map(|x| x.url.unwrap()).collect();
        urls.sort();
        assert_eq!(urls, ["http://a.id/dua", "http://a.id/satu"]);
        assert!(db.list_website_assets(a2, Some("domain"), 50).unwrap().is_empty());
        assert_eq!(db.coverage_summary(a2).unwrap().total_assets, 2);
    }

    #[test]
    fn finished_scan_is_not_done_until_verified() {
        let db = mem_db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let scan = scan_on(&db, site);
        db.update_task_status(scan, "achieved").unwrap();
        let p = db.compute_task_progress(scan).unwrap();
        assert_eq!((p.percent, p.phase.as_str()), (99, "Memverifikasi temuan lewat browser"));
        db.set_task_verification(scan, "done", None).unwrap();
        let p = db.compute_task_progress(scan).unwrap();
        assert_eq!((p.percent, p.phase.as_str()), (100, "Selesai"));
    }

    #[test]
    fn playbooks_follow_the_language_but_keep_user_edits() {
        let db = mem_db();
        let dir = Path::new("skills");
        let content = |slug: &str| db.list_skills().unwrap().into_iter().find(|s| s.slug == slug).unwrap();
        assert_eq!(db.sync_builtin_skills(dir, Lang::Id).unwrap(), 11);
        assert!(content("01-recon-info-gathering").content.contains("Tujuan:"));
        assert!(content("11-verifikasi-browser").content.contains("Panggil"));

        let own = content("03-auth-session");
        db.update_skill_by_id(own.id, "Milik saya", &own.category, "Langkah saya", true).unwrap();
        let off = content("04-access-control-idor");
        db.update_skill_by_id(off.id, &off.name, &off.category, &off.content, false).unwrap();

        db.sync_builtin_skills(dir, Lang::En).unwrap();
        assert!(content("01-recon-info-gathering").content.contains("Objective:"));
        assert!(content("11-verifikasi-browser").content.contains("Call `list_task_credentials`"));
        assert_eq!(content("03-auth-session").content, "Langkah saya");
        assert!(content("04-access-control-idor").content.contains("Objective:"));
        assert!(!content("04-access-control-idor").enabled);

        db.sync_builtin_skills(dir, Lang::Id).unwrap();
        let back = content("01-recon-info-gathering");
        assert!(back.content.contains("Tujuan:") && back.name.starts_with("01 — Pemetaan"), "{}", back.name);
        assert_eq!(db.list_skills().unwrap().len(), 11);
    }

    #[test]
    fn playbooks_from_an_older_haven_are_recognized() {
        // Older versions stored ten playbooks in English and the last one in Indonesian.
        let db = mem_db();
        let slug = "01-recon-info-gathering";
        let old = std::fs::read_to_string(format!("skills/en/{slug}.md")).unwrap().replace("\r\n", "\n");
        let name = old.lines().next().unwrap().trim_start_matches("# ").to_string();
        db.upsert_skill(slug, &name, "Recon & Config", &old.replace('\n', "\r\n"), true).unwrap();
        db.conn.lock().unwrap().execute("UPDATE skills SET is_builtin=1", []).unwrap();
        db.sync_builtin_skills(Path::new("skills"), Lang::Id).unwrap();
        let skill = db.list_skills().unwrap().into_iter().find(|s| s.slug == slug).unwrap();
        assert!(skill.content.contains("Tujuan:"));
    }

    #[test]
    fn progress_text_follows_the_language() {
        let db = mem_db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let scan = scan_on(&db, site);
        assert_eq!(db.compute_task_progress(scan).unwrap().phase, "Siap dijalankan");
        db.set_language(Lang::En).unwrap();
        assert_eq!(db.compute_task_progress(scan).unwrap().phase, "Ready to run");
        assert_eq!(db.language(), Lang::En);
    }
}
