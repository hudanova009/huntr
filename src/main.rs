#![allow(dead_code)]
// The shipped single-exe is a windowed app: no console flashes when it is
// double-clicked. `not(test)` keeps the test harness a console app so
// `cargo test --features packaged` still prints results.
#![cfg_attr(all(feature = "packaged", not(test)), windows_subsystem = "windows")]

mod agent;
mod browser;
mod compare;
mod config;
mod crypto;
mod db;
mod egress;
mod foxguard;
mod i18n;
mod llm;
mod localfs;
mod oob;
mod pack;
mod patching;
mod poc;
mod report;
mod security;
mod server;
mod ssh;
mod traffic;
mod website;
mod wire;

use crate::agent::engine::Engine;
use crate::browser::BrowserClient;
use crate::compare::compare_with_previous;
use crate::config::AppConfig;
use crate::crypto::{JwtSigner, SecretBox};
use crate::db::Database;
use crate::egress::{EgressGovernor, NoiseProfile};
use crate::llm::LlmPool;
use crate::oob::OobStore;
use crate::report::{render_csv, render_markdown};
use crate::security::intercept::Interceptor;
use crate::server::AppState;
use crate::traffic::TrafficManager;
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

/// Built-in playbooks, one folder per language.
pub const SKILLS_DIR: &str = "skills";

#[derive(Parser)]
#[command(
    name = "huntr",
    version,
    about = "HUNTR — Autonomous multi-agent penetration testing platform written in Rust (ARTEX alternative)"
)]
struct Cli {
    /// Optional path to JSON config file (default: ./huntr.json)
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    // Optional so the packaged exe can launch its GUI shell when double-clicked
    // (no subcommand). The project build prints help in that case, as a CLI does.
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the HUNTR web API, Angular UI server, recording proxy, and optional OOB listener
    Serve {
        /// Override HTTP listen address (default 127.0.0.1:8787)
        #[arg(long)]
        addr: Option<String>,
        /// Override recording HTTP proxy address (default 127.0.0.1:8788)
        #[arg(long)]
        proxy_addr: Option<String>,
        /// Disable the recording HTTP proxy
        #[arg(long)]
        no_proxy: bool,
        /// Path to compiled Angular UI dist folder (default: web/dist/web/browser)
        #[arg(long)]
        ui_dir: Option<PathBuf>,
    },
    /// Generate a starter huntr.json configuration file
    InitConfig {
        #[arg(long, default_value = "huntr.json")]
        output: PathBuf,
    },
    /// Create a new autonomous pentest task from the CLI
    NewTask {
        #[arg(long)]
        title: String,
        #[arg(long)]
        goal: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Authorized scope: domain or full address (repeatable, e.g. --domain example.com or --domain http://127.0.0.1:3000)
        #[arg(long = "domain")]
        domains: Vec<String>,
        /// Enable Turbo mode (auto-approves in-scope ask rules; deny rules still block)
        #[arg(long)]
        turbo: bool,
    },
    /// Export a task's penetration test report (md, json, or csv)
    Report {
        #[arg(long)]
        task_id: i64,
        #[arg(long, default_value = "md")]
        format: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Configure or add an LLM provider profile (anthropic, openai, openai-responses, ollama)
    AddLlm {
        #[arg(long)]
        name: String,
        #[arg(long)]
        format: String,
        #[arg(long)]
        model: String,
        #[arg(long, default_value = "")]
        base_url: String,
        #[arg(long, default_value = "")]
        api_key: String,
        #[arg(long)]
        default: bool,
    },
}

fn bootstrap_runtime(cfg: &AppConfig) -> Result<AppState> {
    cfg.ensure_dirs()?;
    security::intercept::set_own_ports(cfg.own_ports());
    let key_dir = PathBuf::from(&cfg.key_dir);
    // §7: never mint a fresh secret key when the database already holds sealed
    // secrets — that would silently orphan AI keys, test accounts, and SSH creds.
    if !crypto::secret_key_present(&key_dir) && db::database_has_secrets(&cfg.db_path())? {
        return Err(anyhow::anyhow!(tr!(
            "File kunci rahasia hilang dari {}, padahal database menyimpan rahasia (layanan AI, akun uji, atau SSH). Kembalikan folder kunci lalu jalankan lagi; HUNTR tidak membuat kunci baru supaya rahasia lama tidak hilang.",
            "The secret key file is missing from {}, but the database holds secrets (AI services, test accounts, or SSH). Restore the key folder and run again; HUNTR will not mint a new key, so the stored secrets are not lost.",
            key_dir.display()
        )));
    }
    let secrets = SecretBox::init(&key_dir)?;
    let jwt = JwtSigner::init(&key_dir)?;
    let db = Database::open(&cfg.db_path(), secrets)?;
    let language = db.language();
    i18n::set_current(language);
    let _ = db.sync_builtin_skills_auto(language);

    // Auto-seed env LLM config as a profile if DB has none yet
    if db.list_llm_profiles()?.is_empty() {
        if let Some(ref prov) = cfg.llm.provider {
            let model = cfg.llm.model.clone().unwrap_or_else(|| match prov.as_str() {
                "anthropic" => "claude-sonnet-4-20250514".to_string(),
                "ollama" => "qwen2.5-coder:14b".to_string(),
                _ => "gpt-4o".to_string(),
            });
            let base = cfg.llm.base_url.clone().unwrap_or_default();
            let key = cfg.llm.api_key.clone().unwrap_or_default();
            if prov == "ollama" || !key.is_empty() {
                let _ = db.upsert_llm_profile(
                    "env-default",
                    prov,
                    &base,
                    cfg.llm.proxy.as_deref().unwrap_or(""),
                    &model,
                    &key,
                    100,
                    true,
                    200,
                    4096,
                );
                tracing::info!("Seeded LLM profile 'env-default' ({}/{})", prov, model);
            }
        }
    }

    let llm = LlmPool::new(db.clone())?;
    let interceptor = Interceptor::new(db.clone());
    let traffic = TrafficManager::new(db.clone(), cfg.traffic_blob_dir(), cfg.evidence_blob_dir())?;
    let egress = EgressGovernor::new(NoiseProfile::by_name(
        &cfg.noise_profile,
        cfg.target_user_agent.clone(),
    ));
    let oob = OobStore::new(cfg.oob_public_url.clone());
    // Default build: the browser-agent folder beside the exe, `node` from PATH.
    // Packaged build: extract the bundled Node + agent once and launch that node.
    #[cfg(not(feature = "packaged"))]
    let browser = BrowserClient::new(cfg.browser_port, PathBuf::from("browser-agent"), None)?;
    #[cfg(feature = "packaged")]
    let browser = {
        let bundle = pack::bundle::ensure_extracted()?;
        BrowserClient::new(cfg.browser_port, bundle.agent_dir, Some(bundle.node_exe))?
    };
    let engine = Engine::new(
        cfg.clone(),
        db.clone(),
        llm.clone(),
        interceptor.clone(),
        traffic.clone(),
        egress.clone(),
        oob.clone(),
        browser.clone(),
    );

    // A fresh takeover secret each run. Packaged: also written to base\ so another
    // HUNTR.exe can read it and ask this one to exit; the default build keeps it in
    // memory only (no takeover, and no file littering the working directory).
    let takeover_nonce: std::sync::Arc<str> = {
        use rand::RngCore;
        let mut bytes = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        hex::encode(bytes).into()
    };
    #[cfg(feature = "packaged")]
    if let Ok(base) = pack::dirs::base_dir() {
        let _ = std::fs::create_dir_all(&base);
        let _ = std::fs::write(base.join("takeover.nonce"), takeover_nonce.as_bytes());
    }

    Ok(AppState {
        cfg: cfg.clone(),
        db,
        llm,
        engine,
        interceptor,
        traffic,
        egress,
        oob,
        browser,
        jwt,
        patch_lock: Default::default(),
        screenshot_jobs: Default::default(),
        takeover_nonce,
        shutdown: Default::default(),
    })
}

/// Take the port before opening the database: a second HUNTR must stop here, not
/// migrate data the running one still uses.
async fn start_server(cfg: &AppConfig) -> Result<(tokio::net::TcpListener, AppState)> {
    // Packaged: step around a foreign program on the port, refuse a second HUNTR.
    // Default build: bind the configured address or error, as before. Thread the
    // address actually bound back into cfg so the UI, log and tray report it.
    let (listener, real_addr) = pack::port::bind_or_fallback(&cfg.listen_addr).await?;
    let mut cfg = cfg.clone();
    cfg.listen_addr = real_addr;
    Ok((listener, bootstrap_runtime(&cfg)?))
}

/// Same protection for one-off commands, which do not need the port themselves.
fn open_for_command(cfg: &AppConfig) -> Result<AppState> {
    if db::migrate::needs_migration(&cfg.db_path())? && std::net::TcpListener::bind(&cfg.listen_addr).is_err() {
        return Err(anyhow::anyhow!(tr!(
            "database perlu diperbarui, tetapi HUNTR masih berjalan di {}; hentikan dulu lalu ulangi",
            "the database needs an update, but HUNTR is still running on {}; stop it first and try again",
            cfg.listen_addr
        )));
    }
    bootstrap_runtime(cfg)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // No subcommand: the packaged single-exe runs its GUI shell (and logs to a
    // file, since it has no console); the project build prints help.
    let Some(command) = cli.command else {
        #[cfg(feature = "packaged")]
        {
            return pack::shell::run().await;
        }
        #[cfg(not(feature = "packaged"))]
        {
            use clap::CommandFactory;
            Cli::command().print_help()?;
            println!();
            return Ok(());
        }
    };

    // Console logging for the subcommands; the GUI shell sets up its own.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut cfg = AppConfig::load(cli.config.as_deref())?;

    match command {
        Commands::InitConfig { output } => {
            let sample = serde_json::to_string_pretty(&AppConfig::default())?;
            std::fs::write(&output, sample)?;
            println!("{}", tr!("Konfigurasi awal ditulis ke {}", "Wrote starter configuration to {}", output.display()));
            Ok(())
        }
        Commands::NewTask {
            title,
            goal,
            description,
            domains,
            turbo,
        } => {
            let state = open_for_command(&cfg)?;
            let scope: Vec<(String, String)> = domains
                .into_iter()
                .map(|d| {
                    let kind = if d.contains("://") { "url" } else { "domain" };
                    (kind.to_string(), d)
                })
                .collect();
            let task = state
                .db
                .create_task(&title, &description, &goal, &scope, true, turbo, false)?;
            println!(
                "{}",
                tr!(
                    "Scan #{} dibuat: {} (status={}, target_gate={}, turbo={})",
                    "Created scan #{}: {} (status={}, target_gate={}, turbo={})",
                    task.id,
                    task.title,
                    task.status,
                    task.target_gate,
                    task.turbo_mode
                )
            );
            Ok(())
        }
        Commands::AddLlm {
            name,
            format,
            model,
            base_url,
            api_key,
            default,
        } => {
            let state = open_for_command(&cfg)?;
            let prof = state.db.upsert_llm_profile(
                &name, &format, &base_url, "", &model, &api_key, 100, default, 200, 4096,
            )?;
            println!(
                "{}",
                tr!(
                    "Layanan AI #{} '{}' disimpan (format={}, model={}, kunci={})",
                    "Saved AI service #{} '{}' (format={}, model={}, key={})",
                    prof.id,
                    prof.name,
                    prof.format,
                    prof.model,
                    prof.api_key_hint
                )
            );
            Ok(())
        }
        Commands::Report {
            task_id,
            format,
            output,
        } => {
            let state = open_for_command(&cfg)?;
            let task = state
                .db
                .get_task(task_id)?
                .ok_or_else(|| anyhow::anyhow!(tr!("Scan #{} tidak ditemukan.", "Scan #{} not found.", task_id)))?;
            let findings = state.db.list_findings(Some(task_id))?;
            let coverage = state.db.coverage_summary(task_id)?;
            let compared = compare_with_previous(&state.db, &task)?;
            let content = match format.as_str() {
                "json" => serde_json::to_string_pretty(&serde_json::json!({
                    "task": task,
                    "findings": findings,
                    "coverage": coverage,
                    "comparison": compared
                }))?,
                "csv" => render_csv(&findings, &compared),
                _ => render_markdown(&task, &findings, &coverage, &compared),
            };
            if let Some(path) = output {
                std::fs::write(&path, &content)?;
                println!("{}", tr!("Laporan ditulis ke {}", "Report written to {}", path.display()));
            } else {
                println!("{}", content);
            }
            Ok(())
        }
        Commands::Serve {
            addr,
            proxy_addr,
            no_proxy,
            ui_dir,
        } => {
            if let Some(a) = addr {
                cfg.listen_addr = a;
            }
            if let Some(p) = proxy_addr {
                cfg.proxy_addr = p;
            }
            // Open the kill-on-close process group before any child spawns, so the
            // browser-agent and the browsers it starts die when HUNTR exits (§6).
            pack::spawn::kill_group();
            let (listener, state) = start_server(&cfg).await?;
            state.engine.resume_running_tasks();
            state.engine.resume_interrupted_verifications();

            if !no_proxy {
                let proxy_mgr = state.traffic.clone();
                let p_addr = cfg.proxy_addr.clone();
                tokio::spawn(async move {
                    if let Err(e) = proxy_mgr.serve_proxy(&p_addr).await {
                        tracing::error!("Recording proxy exited: {}", e);
                    }
                });
            }

            if let Some(ref oob_addr) = cfg.oob_addr {
                let oob = state.oob.clone();
                let addr_clone = oob_addr.clone();
                tokio::spawn(async move {
                    if let Err(e) = oob.serve(&addr_clone).await {
                        tracing::error!("OOB listener exited: {}", e);
                    }
                });
            }

            let resolved_ui = ui_dir.or_else(|| {
                let candidate = PathBuf::from("web/dist/web/browser");
                if candidate.exists() {
                    Some(candidate)
                } else {
                    None
                }
            });

            tracing::info!(
                "HUNTR ready — Panel/API: http://{} | Proxy: http://{} | Boundary: {} | Noise: {}",
                cfg.listen_addr,
                cfg.proxy_addr,
                cfg.untrusted_boundary,
                cfg.noise_profile
            );
            server::serve(listener, state, resolved_ui).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrate::{needs_migration, tests::legacy_db};

    #[tokio::test]
    async fn second_instance_never_migrates_a_database_in_use() {
        let dir = tempfile::tempdir().unwrap();
        // The port is held by a stand-in for the first HUNTR: it answers /health
        // as HUNTR, so the packaged build refuses a second instance here instead
        // of falling back around it (which it does for a foreign holder).
        let holder = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = holder.local_addr().unwrap().to_string();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let app = axum::Router::new().route(
                "/health",
                axum::routing::get(|| async { axum::Json(serde_json::json!({ "name": "HUNTR" })) }),
            );
            let _ = axum::serve(holder, app)
                .with_graceful_shutdown(async {
                    let _ = stop_rx.await;
                })
                .await;
        });
        let cfg = AppConfig {
            listen_addr: addr,
            data_dir: dir.path().to_string_lossy().into(),
            key_dir: dir.path().join("keys").to_string_lossy().into(),
            ..Default::default()
        };
        legacy_db(&cfg.db_path());
        // The legacy DB is sealed with a fixed key (SecretBox::from_bytes([3; 32]))
        // that it never writes to key_dir; persist it so the §7 "missing key with
        // stored secrets" guard passes and this test exercises the port/migration
        // behaviour it is about.
        std::fs::create_dir_all(&cfg.key_dir).unwrap();
        std::fs::write(
            PathBuf::from(&cfg.key_dir).join("secret.key"),
            hex::encode([3u8; 32]),
        )
        .unwrap();
        let error = start_server(&cfg).await.err().expect("harus menolak").to_string();
        assert!(error.contains("sudah dipakai"), "{error}");
        let error = open_for_command(&cfg).err().expect("harus menolak").to_string();
        assert!(error.contains("hentikan"), "{error}");
        assert!(needs_migration(&cfg.db_path()).unwrap());

        // Stop the stand-in and let the port free, then migration proceeds.
        let _ = stop_tx.send(());
        let _ = server.await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        open_for_command(&cfg).unwrap();
        assert!(!needs_migration(&cfg.db_path()).unwrap());
    }

    /// §7: if the key file is gone but the database already holds sealed secrets
    /// (user copied `data\` but not `keys\`), HUNTR must refuse to start rather
    /// than mint a fresh key that silently orphans those secrets.
    #[test]
    fn missing_key_with_secrets_refuses_start() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = AppConfig {
            listen_addr: "127.0.0.1:0".into(),
            data_dir: dir.path().to_string_lossy().into(),
            key_dir: dir.path().join("keys").to_string_lossy().into(),
            ..Default::default()
        };
        // First run: a key is created and a sealed secret is stored.
        {
            let secrets = SecretBox::init(&PathBuf::from(&cfg.key_dir)).unwrap();
            let db = Database::open(&cfg.db_path(), secrets).unwrap();
            db.upsert_llm_profile("p", "openai", "", "", "gpt-4o", "sk-secret", 100, true, 200, 4096)
                .unwrap();
        }
        // The key file is lost.
        std::fs::remove_file(PathBuf::from(&cfg.key_dir).join("secret.key")).unwrap();
        // bootstrap must refuse, and must not mint a replacement key.
        let err = bootstrap_runtime(&cfg).err().expect("harus menolak").to_string();
        assert!(
            err.to_lowercase().contains("kunci") || err.to_lowercase().contains("key"),
            "{err}"
        );
        assert!(
            !PathBuf::from(&cfg.key_dir).join("secret.key").exists(),
            "tidak boleh membuat kunci baru"
        );
    }
}
