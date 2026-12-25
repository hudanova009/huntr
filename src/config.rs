use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_listen_addr")]
    pub listen_addr: String,
    #[serde(default = "default_proxy_addr")]
    pub proxy_addr: String,
    /// Port of the browser agent; a second HUNTR on this machine needs its own.
    #[serde(default = "default_browser_port")]
    pub browser_port: u16,
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    #[serde(default = "default_key_dir")]
    pub key_dir: String,
    #[serde(default = "default_worker_concurrency")]
    pub worker_concurrency: usize,
    #[serde(default = "default_noise_profile")]
    pub noise_profile: String,
    #[serde(default = "default_true")]
    pub untrusted_boundary: bool,
    /// Opt-in Fase 4: jalankan tahap peta-uji fungsional otonom (per-role, login)
    /// setelah verifikasi. Default mati — perilaku scan lama tak berubah.
    #[serde(default)]
    pub functional_testing: bool,
    #[serde(default)]
    pub oob_addr: Option<String>,
    #[serde(default)]
    pub oob_public_url: Option<String>,
    #[serde(default)]
    pub target_user_agent: Option<String>,
    /// Path biner foxguard (SAST statis opsional). Kosong/None = fitur mati.
    #[serde(default)]
    pub foxguard_path: Option<String>,
    #[serde(default)]
    pub llm: EnvLlmConfig,
    #[serde(default)]
    pub budgets: EnvBudgetConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EnvLlmConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvBudgetConfig {
    pub task_tokens: i64,
    pub task_turns: i64,
    pub task_cost_usd: Option<String>,
    pub intent_tokens: i64,
    pub intent_turns: i64,
    pub intent_cost_usd: Option<String>,
    /// Separate budget for the mandatory browser verification stage, so it still
    /// runs when the main task budget is exhausted.
    pub verification_tokens: i64,
    pub verification_turns: i64,
}

impl Default for EnvBudgetConfig {
    fn default() -> Self {
        Self {
            task_tokens: 0,
            task_turns: 0,
            task_cost_usd: None,
            intent_tokens: 0,
            intent_turns: 0,
            intent_cost_usd: None,
            verification_tokens: 150_000,
            verification_turns: 8,
        }
    }
}

fn default_listen_addr() -> String {
    "127.0.0.1:8787".to_string()
}

fn default_proxy_addr() -> String {
    "127.0.0.1:8788".to_string()
}

fn default_browser_port() -> u16 {
    8789
}

fn default_data_dir() -> String {
    crate::pack::default_data_dir()
}

fn default_key_dir() -> String {
    crate::pack::default_key_dir()
}

fn default_worker_concurrency() -> usize {
    3
}

fn default_noise_profile() -> String {
    "off".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            listen_addr: default_listen_addr(),
            proxy_addr: default_proxy_addr(),
            browser_port: default_browser_port(),
            data_dir: default_data_dir(),
            key_dir: default_key_dir(),
            worker_concurrency: default_worker_concurrency(),
            noise_profile: default_noise_profile(),
            untrusted_boundary: true,
            functional_testing: false,
            oob_addr: None,
            oob_public_url: None,
            target_user_agent: None,
            foxguard_path: None,
            llm: EnvLlmConfig::default(),
            budgets: EnvBudgetConfig::default(),
        }
    }
}

impl AppConfig {
    /// Ports HUNTR itself answers on; scans never go there.
    pub fn own_ports(&self) -> Vec<u16> {
        [&self.listen_addr, &self.proxy_addr]
            .into_iter()
            .filter_map(|addr| addr.rsplit(':').next()?.parse().ok())
            .chain([self.browser_port])
            .collect()
    }

    /// Resolve configuration: file (`HUNTR_CONFIG` or `./huntr.json`) overridden by `HUNTR_*` / `ARTEX_*` env vars.
    pub fn load(config_path: Option<&Path>) -> Result<Self> {
        let mut cfg = if let Some(p) = config_path {
            if p.exists() {
                let raw = fs::read_to_string(p)
                    .with_context(|| format!("failed to read config file {}", p.display()))?;
                serde_json::from_str::<AppConfig>(&raw)
                    .with_context(|| format!("failed to parse config file {}", p.display()))?
            } else {
                AppConfig::default()
            }
        } else {
            let env_path = env::var("HUNTR_CONFIG")
                .or_else(|_| env::var("ARTEX_CONFIG"))
                .ok()
                .map(PathBuf::from)
                .unwrap_or_else(crate::pack::config_file_default);
            if env_path.exists() {
                let raw = fs::read_to_string(&env_path)
                    .with_context(|| format!("failed to read config file {}", env_path.display()))?;
                serde_json::from_str::<AppConfig>(&raw)
                    .with_context(|| format!("failed to parse config file {}", env_path.display()))?
            } else {
                AppConfig::default()
            }
        };

        // Environment overrides (supports both HUNTR_* and ARTEX_* for drop-in compatibility)
        if let Some(v) = env_any(&["HUNTR_ADDR", "ARTEX_ADDR"]) {
            cfg.listen_addr = v;
        }
        if let Some(v) = env_any(&["HUNTR_PROXY_ADDR", "ARTEX_PROXY_ADDR"]) {
            cfg.proxy_addr = v;
        }
        if let Some(v) = env_any(&["HUNTR_DATA_DIR", "ARTEX_DATA_DIR"]) {
            cfg.data_dir = v;
        }
        if let Some(v) = env_any(&["HUNTR_BROWSER_PORT"]).and_then(|v| v.parse().ok()) {
            cfg.browser_port = v;
        }
        if let Some(v) = env_any(&["HUNTR_KEY_DIR", "ARTEX_JWT_KEY_DIR"]) {
            cfg.key_dir = v;
        }
        if let Some(v) = env_any(&["HUNTR_WORKERS", "ARTEX_WORKERS"]) {
            if let Ok(n) = v.parse::<usize>() {
                if n > 0 {
                    cfg.worker_concurrency = n;
                }
            }
        }
        if let Some(v) = env_any(&["HUNTR_NOISE_PROFILE", "ARTEX_NOISE_PROFILE"]) {
            cfg.noise_profile = v;
        }
        if let Some(v) = env_any(&["HUNTR_UNTRUSTED_BOUNDARY", "ARTEX_UNTRUSTED_BOUNDARY"]) {
            cfg.untrusted_boundary = !matches!(
                v.to_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            );
        }
        if let Some(v) = env_any(&["HUNTR_OOB_HTTP_ADDR", "ARTEX_OOB_HTTP_ADDR"]) {
            cfg.oob_addr = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_OOB_PUBLIC_BASE_URL", "ARTEX_OOB_PUBLIC_BASE_URL"]) {
            cfg.oob_public_url = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_TARGET_USER_AGENT", "ARTEX_TARGET_USER_AGENT"]) {
            cfg.target_user_agent = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_FOXGUARD_PATH"]) {
            cfg.foxguard_path = Some(v);
        }

        // LLM overrides
        if let Some(v) = env_any(&["HUNTR_LLM_PROVIDER", "ARTEX_LLM_PROVIDER"]) {
            cfg.llm.provider = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_LLM_MODEL", "ARTEX_LLM_MODEL"]) {
            cfg.llm.model = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_LLM_BASE_URL", "ARTEX_LLM_BASE_URL"]) {
            cfg.llm.base_url = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_LLM_API_KEY", "ARTEX_LLM_API_KEY"]) {
            cfg.llm.api_key = Some(v);
        } else if cfg.llm.api_key.is_none() {
            if let Some((key, provider)) =
                implicit_provider_key(env::var("ANTHROPIC_API_KEY").ok(), env::var("OPENAI_API_KEY").ok())
            {
                cfg.llm.api_key = Some(key);
                if cfg.llm.provider.is_none() {
                    cfg.llm.provider = Some(provider);
                }
            }
        }
        if let Some(v) = env_any(&["HUNTR_LLM_PROXY", "ARTEX_LLM_PROXY"]) {
            cfg.llm.proxy = Some(v);
        }

        // Budgets
        if let Some(v) = env_any(&["HUNTR_TASK_BUDGET_TOKENS", "ARTEX_TASK_BUDGET_TOKENS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.task_tokens = n;
            }
        }
        if let Some(v) = env_any(&["HUNTR_TASK_BUDGET_TURNS", "ARTEX_TASK_BUDGET_TURNS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.task_turns = n;
            }
        }
        if let Some(v) = env_any(&[
            "HUNTR_TASK_BUDGET_COST",
            "ARTEX_TASK_BUDGET_COST",
            "HUNTR_TASK_BUDGET_USD",
            "ARTEX_TASK_BUDGET_USD",
        ]) {
            cfg.budgets.task_cost_usd = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_INTENT_BUDGET_TOKENS", "ARTEX_INTENT_BUDGET_TOKENS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.intent_tokens = n;
            }
        }
        if let Some(v) = env_any(&["HUNTR_INTENT_BUDGET_TURNS", "ARTEX_INTENT_BUDGET_TURNS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.intent_turns = n;
            }
        }
        if let Some(v) = env_any(&[
            "HUNTR_INTENT_BUDGET_COST",
            "ARTEX_INTENT_BUDGET_COST",
            "HUNTR_INTENT_BUDGET_USD",
            "ARTEX_INTENT_BUDGET_USD",
        ]) {
            cfg.budgets.intent_cost_usd = Some(v);
        }
        if let Some(v) = env_any(&["HUNTR_BUDGET_VERIFICATION_TOKENS", "ARTEX_BUDGET_VERIFICATION_TOKENS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.verification_tokens = n;
            }
        }
        if let Some(v) = env_any(&["HUNTR_BUDGET_VERIFICATION_TURNS", "ARTEX_BUDGET_VERIFICATION_TURNS"]) {
            if let Ok(n) = v.parse() {
                cfg.budgets.verification_turns = n;
            }
        }
        if let Some(v) = env_any(&["HUNTR_FUNCTIONAL_TESTING", "ARTEX_FUNCTIONAL_TESTING"]) {
            cfg.functional_testing = matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
        }

        Ok(cfg)
    }

    pub fn db_path(&self) -> PathBuf {
        PathBuf::from(&self.data_dir).join("huntr.db")
    }

    pub fn traffic_blob_dir(&self) -> PathBuf {
        PathBuf::from(&self.data_dir).join("traffic_blobs")
    }

    pub fn evidence_blob_dir(&self) -> PathBuf {
        PathBuf::from(&self.data_dir).join("evidence_blobs")
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.key_dir)?;
        fs::create_dir_all(self.traffic_blob_dir())?;
        fs::create_dir_all(self.evidence_blob_dir())?;
        self.migrate_legacy_db();
        Ok(())
    }

    /// One-time migration for installs created before the HUNTR rename: copy a
    /// pre-rename `haven.db` (and its WAL/SHM sidecars) to the new `huntr.db`
    /// when the new file does not exist yet, so existing websites, scans and
    /// findings load unchanged. The original `haven.db` is left in place as a
    /// safety copy. Best-effort — a failure here never blocks startup.
    fn migrate_legacy_db(&self) {
        let dir = PathBuf::from(&self.data_dir);
        let new_db = dir.join("huntr.db");
        let old_db = dir.join("haven.db");
        if new_db.exists() || !old_db.exists() {
            return;
        }
        for (old, new) in [
            ("haven.db", "huntr.db"),
            ("haven.db-wal", "huntr.db-wal"),
            ("haven.db-shm", "huntr.db-shm"),
        ] {
            let (o, n) = (dir.join(old), dir.join(new));
            if o.exists() {
                let _ = fs::copy(&o, &n);
            }
        }
    }
}

fn env_any(keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Ok(v) = env::var(k) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// An implicit AI provider key read from the PC environment (`ANTHROPIC_API_KEY`,
/// then `OPENAI_API_KEY`), returning `(key, provider)`. This convenience is for
/// the default console build only: the packaged single-exe must never import a
/// provider key unasked (project rule, spec §4 [usulan]), so it returns `None`
/// there. The explicit `HUNTR_LLM_API_KEY` override is unaffected — it is opt-in.
pub(crate) fn implicit_provider_key(
    anthropic: Option<String>,
    openai: Option<String>,
) -> Option<(String, String)> {
    if cfg!(feature = "packaged") {
        return None;
    }
    if let Some(k) = anthropic.filter(|k| !k.trim().is_empty()) {
        return Some((k, "anthropic".to_string()));
    }
    if let Some(k) = openai.filter(|k| !k.trim().is_empty()) {
        return Some((k, "openai".to_string()));
    }
    None
}

fn is_secret_param(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "auth"
            | "token"
            | "apikey"
            | "secret"
            | "passwd"
            | "api_key"
            | "api-key"
            | "password"
            | "id_token"
            | "auth_token"
            | "auth-token"
            | "pgpassword"
            | "sslpassword"
            | "access_token"
            | "access-token"
            | "refresh_token"
            | "client_secret"
            | "client-secret"
    )
}

/// Fail-closed log-safe URL/DSN redactor (ported from ARTEX `config.Redact`).
/// Masks URL userinfo passwords/tokens, secret query parameters, fragments, and libpq keyword passwords.
pub fn redact_dsn(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    if let Ok(mut parsed) = Url::parse(input) {
        if parsed.cannot_be_a_base() {
            return format!("{}:[redacted]", parsed.scheme());
        }
        // Fail closed if '@' leaked into path/query/fragment (split userinfo password)
        if parsed.path().contains('@')
            || parsed.query().map(|q| q.contains('@')).unwrap_or(false)
            || parsed.fragment().map(|f| f.contains('@')).unwrap_or(false)
        {
            return format!("{}://[redacted]", parsed.scheme());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            if parsed.password().is_some() {
                let _ = parsed.set_password(Some("****"));
            } else {
                let _ = parsed.set_username("****");
            }
        }
        let mut query_had_secret = false;
        if parsed.query().is_some() {
            let pairs: Vec<(String, String)> = parsed
                .query_pairs()
                .map(|(k, v)| {
                    if is_secret_param(&k) {
                        query_had_secret = true;
                        (k.into_owned(), "****".to_string())
                    } else {
                        (k.into_owned(), v.into_owned())
                    }
                })
                .collect();
            if query_had_secret {
                let mut serializer = parsed.query_pairs_mut();
                serializer.clear();
                for (k, v) in pairs {
                    serializer.append_pair(&k, &v);
                }
            }
        }
        if let Some(frag) = parsed.fragment().map(|s| s.to_string()) {
            if query_had_secret {
                parsed.set_fragment(Some("****"));
            } else if frag.contains('=') {
                let masked: Vec<String> = frag
                    .split('&')
                    .map(|p| {
                        if let Some((k, _)) = p.split_once('=') {
                            if is_secret_param(k) {
                                return format!("{}=****", k);
                            }
                        }
                        p.to_string()
                    })
                    .collect();
                parsed.set_fragment(Some(&masked.join("&")));
            }
        }
        return parsed.to_string();
    }

    let trimmed = input.trim();
    if trimmed.to_ascii_lowercase().starts_with("postgres://")
        || trimmed.to_ascii_lowercase().starts_with("postgresql://")
    {
        return "postgres://[redacted]".to_string();
    }

    static KW_RE: OnceLock<Regex> = OnceLock::new();
    let re = KW_RE.get_or_init(|| {
        Regex::new(r#"(?i)\b((?:ssl|pg)?password|passwd|auth)\s*=\s*(?:'[^']*'|"[^"]*"|\S+)"#)
            .unwrap()
    });
    re.replace_all(input, "$1=****").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_dsn_masks_secrets() {
        assert_eq!(
            redact_dsn("postgres://artex:supersecret@127.0.0.1:5432/artex?sslmode=disable"),
            "postgres://artex:****@127.0.0.1:5432/artex?sslmode=disable"
        );
        assert_eq!(
            redact_dsn("https://api.example.com/v1?api_key=sk-12345&foo=bar"),
            "https://api.example.com/v1?api_key=****&foo=bar"
        );
        assert_eq!(
            redact_dsn("host=localhost user=artex password='my secret' dbname=artex"),
            "host=localhost user=artex password=**** dbname=artex"
        );
    }

    #[test]
    fn test_verification_budget_defaults_positive() {
        let b = EnvBudgetConfig::default();
        assert!(b.verification_turns > 0, "verification_turns must be positive");
        assert!(b.verification_tokens > 0, "verification_tokens must be positive");
    }

    #[cfg(not(feature = "packaged"))]
    #[test]
    fn default_build_reads_implicit_provider_key_from_env() {
        assert_eq!(
            implicit_provider_key(Some("sk-ant".into()), Some("sk-oai".into())),
            Some(("sk-ant".to_string(), "anthropic".to_string())),
            "Anthropic is preferred"
        );
        assert_eq!(
            implicit_provider_key(None, Some("sk-oai".into())),
            Some(("sk-oai".to_string(), "openai".to_string())),
            "OpenAI is the fallback"
        );
        assert_eq!(implicit_provider_key(Some("  ".into()), None), None, "blank is ignored");
    }

    #[cfg(feature = "packaged")]
    #[test]
    fn packaged_never_imports_a_provider_key_from_env() {
        // The single-exe must not pull the user's ANTHROPIC/OPENAI key into a
        // profile unasked (project rule, spec §4).
        assert_eq!(implicit_provider_key(Some("sk-ant".into()), Some("sk-oai".into())), None);
    }
}
