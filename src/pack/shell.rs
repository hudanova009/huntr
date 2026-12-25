//! The packaged GUI shell: no console, a tray icon, the default browser opened at
//! HUNTR, and native dialogs for the few decisions and errors a person sees
//! (spec §4). Only the two pure helpers below are unit-tested; the visible GUI is
//! human-verified (spec §11). Compiled only under the `packaged` feature.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;
use tokio::sync::Notify;
use tracing_subscriber::EnvFilter;

use crate::config::AppConfig;
use crate::server::{self, AppState};
use crate::{pack, tr};

/// Windows resource name holding the tray/app icon. `buat-exe.bat`'s build step
/// (Task 7) embeds `huntr.ico` under this name; if it is missing the tray fails
/// to build and the startup error dialog explains why.
const TRAY_ICON_RESOURCE: &str = "app-icon";

/// Ask before quitting only while a scan is still running (spec §4 "konfirmasi
/// keluar saat ada pemindaian berjalan").
pub fn exit_prompt_needed(running_scans: usize) -> bool {
    running_scans >= 1
}

/// The message shown in a native dialog when HUNTR cannot start — there is no
/// console in the packaged build, so this names the cause and points at the log
/// (spec §7). Never mentions Node or `npm install`.
pub fn startup_error_text(err: &anyhow::Error) -> String {
    tr!(
        "HUNTR tidak bisa dimulai:\n\n{}\n\nRinciannya tercatat di berkas huntr.log, di folder data HUNTR.",
        "HUNTR could not start:\n\n{}\n\nThe details are recorded in huntr.log, in HUNTR's data folder.",
        err
    )
}

/// The packaged entry point, invoked by `main` when the exe is launched with no
/// subcommand. Logs to a file (there is no console), brings HUNTR up — stepping
/// around or taking over an instance already on the port — opens the browser,
/// and shows the tray until the person quits. Any failure before the page opens
/// is shown in a native dialog, never a bare panic.
pub async fn run() -> Result<()> {
    init_file_logging();
    match startup().await {
        Ok(Outcome::OpenedExisting) => Ok(()),
        Ok(Outcome::Serving(ctx)) => run_with_tray(ctx).await,
        Err(err) => {
            tracing::error!("HUNTR startup failed: {err:#}");
            rfd::MessageDialog::new()
                .set_title("HUNTR")
                .set_level(rfd::MessageLevel::Error)
                .set_description(startup_error_text(&err))
                .show();
            Err(err)
        }
    }
}

/// The server is up (`Serving`), or a same-version HUNTR already had the port and
/// we only reopened its page (`OpenedExisting`).
enum Outcome {
    OpenedExisting,
    Serving(Ctx),
}

struct Ctx {
    state: AppState,
    url: String,
    data_dir: PathBuf,
}

/// There is no console in the packaged build, so the log file is the only record.
/// A fresh handle is cloned per write; size management is the builder's call (§12).
fn init_file_logging() {
    let Some(path) = pack::dirs::log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter(EnvFilter::new("info"))
        .with_writer(move || file.try_clone().expect("clone log file handle"))
        .try_init();
}

/// Who, if anyone, is already on the port.
enum Holder {
    SameVersion,
    OtherVersion,
    Foreign,
}

async fn probe(addr: &str) -> Holder {
    let Ok(client) = reqwest::Client::builder().timeout(Duration::from_millis(1500)).build() else {
        return Holder::Foreign;
    };
    let body: Option<Value> = match client.get(format!("http://{addr}/health")).send().await {
        Ok(resp) => resp.json().await.ok(),
        Err(_) => None,
    };
    match body {
        Some(v) if v.get("name").and_then(Value::as_str) == Some("HUNTR") => {
            // Compare the full build string (version + commit), so a rebuilt exe
            // with the same Cargo version is still recognised as a different build.
            if v.get("version").and_then(Value::as_str) == Some(pack::version_string().as_str()) {
                Holder::SameVersion
            } else {
                Holder::OtherVersion
            }
        }
        _ => Holder::Foreign,
    }
}

fn confirm_takeover() -> bool {
    rfd::MessageDialog::new()
        .set_title("HUNTR")
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .set_description(tr!(
            "Versi HUNTR lain sedang berjalan. Hentikan dan jalankan versi ini?",
            "A different version of HUNTR is already running. Stop it and start this one?"
        ))
        .show()
        == rfd::MessageDialogResult::Ok
}

/// Force any configured address onto the loopback host, keeping its port, so the
/// packaged exe is reachable only from this PC whatever the config says (spec §6).
fn force_loopback(addr: &str) -> String {
    match addr.rsplit(':').next().and_then(|p| p.parse::<u16>().ok()) {
        Some(port) => format!("127.0.0.1:{port}"),
        None => "127.0.0.1:8787".to_string(),
    }
}

/// Resolve the port (spec §4, §6), bring the runtime up, and start the server.
async fn startup() -> Result<Outcome> {
    // Fail before touching disk when the data home can't be resolved
    // (%LOCALAPPDATA% unset / locked-down profile): never create a key or database
    // beside the exe (spec §5). The dialog in run() names the cause and the log.
    pack::dirs::base_dir()?;
    let cfg = AppConfig::load(None)?;
    // Open the kill-on-close group before any child spawns (§6).
    pack::spawn::kill_group();

    // Loopback only, regardless of huntr.json / HUNTR_ADDR (§6): the API is
    // unauthenticated, so it must never be bound to a routable address.
    let addr = force_loopback(&cfg.listen_addr);
    // Decide the listener. `None` means "foreign holder — fall back to a free port".
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => Some(l),
        Err(_) => match probe(&addr).await {
            Holder::SameVersion => {
                // Clicking again just reopens the running HUNTR (§4) — no takeover.
                let _ = open::that(format!("http://{addr}"));
                return Ok(Outcome::OpenedExisting);
            }
            Holder::OtherVersion => {
                if !confirm_takeover() {
                    let _ = open::that(format!("http://{addr}"));
                    return Ok(Outcome::OpenedExisting);
                }
                pack::request_takeover(&addr).await?;
                Some(tokio::net::TcpListener::bind(&addr).await?)
            }
            Holder::Foreign => None,
        },
    };

    let (listener, real_addr) = match listener {
        Some(l) => {
            let a = l.local_addr()?.to_string();
            (l, a)
        }
        None => pack::port::bind_or_fallback(&addr).await?,
    };

    let mut cfg = cfg;
    cfg.listen_addr = real_addr.clone();
    // bootstrap_runtime extracts the bundled Node+agent and opens the data home.
    let state = crate::bootstrap_runtime(&cfg)?;
    state.engine.resume_running_tasks();
    state.engine.resume_interrupted_verifications();

    let url = format!("http://{real_addr}");
    let data_dir = pack::dirs::base_dir().unwrap_or_else(|_| PathBuf::from("."));

    // No recording proxy in the packaged build (§6). Serve the embedded UI.
    let serve_state = state.clone();
    tokio::spawn(async move {
        if let Err(err) = server::serve(listener, serve_state, None).await {
            tracing::error!("HUNTR server exited: {err:#}");
        }
    });

    tracing::info!("HUNTR ready at {url}");
    Ok(Outcome::Serving(Ctx { state, url, data_dir }))
}

async fn run_with_tray(ctx: Ctx) -> Result<()> {
    let _ = notify_rust::Notification::new()
        .summary("HUNTR")
        .body(&tr!("HUNTR berjalan di {}", "HUNTR is running at {}", ctx.url))
        .show();
    let _ = open::that(&ctx.url);

    // Notify (Send + Sync) carries the quit signal from the tray thread's menu
    // callback back to this task.
    let quit = Arc::new(Notify::new());

    let mut tray = tray_item::TrayItem::new(
        &pack::version_string(),
        tray_item::IconSource::Resource(TRAY_ICON_RESOURCE),
    )
    .map_err(|e| anyhow::anyhow!("{}: {e}", tr!("gagal membuat ikon tray", "could not create the tray icon")))?;

    {
        let url = ctx.url.clone();
        let _ = tray.add_menu_item(&tr!("Buka HUNTR", "Open HUNTR"), move || {
            let _ = open::that(&url);
        });
    }
    {
        let dir = ctx.data_dir.clone();
        let _ = tray.add_menu_item(&tr!("Buka folder data", "Open data folder"), move || {
            let _ = open::that(&dir);
        });
    }
    {
        let state = ctx.state.clone();
        let quit = quit.clone();
        let _ = tray.add_menu_item(&tr!("Keluar", "Quit"), move || {
            let running = state.engine.active_scans().map(|s| s.len()).unwrap_or(0);
            if exit_prompt_needed(running) {
                let go = rfd::MessageDialog::new()
                    .set_title("HUNTR")
                    .set_level(rfd::MessageLevel::Warning)
                    .set_buttons(rfd::MessageButtons::OkCancel)
                    .set_description(tr!(
                        "Masih ada {} pemindaian berjalan. Tetap keluar?",
                        "{} scan(s) are still running. Quit anyway?",
                        running
                    ))
                    .show();
                if go != rfd::MessageDialogResult::Ok {
                    return;
                }
            }
            quit.notify_one();
        });
    }

    quit.notified().await;
    tracing::info!("HUNTR quitting from the tray");
    // Stop accepting and let the server drain; the process then exits as run() and
    // main return, and the Job Object (Task 4) reaps the browser children (§6).
    ctx.state.shutdown.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_prompt_only_when_a_scan_runs() {
        assert!(!exit_prompt_needed(0), "no scan running: quit without asking");
        assert!(exit_prompt_needed(1), "one scan running: ask first");
        assert!(exit_prompt_needed(5), "several scans running: ask first");
    }

    #[test]
    fn startup_error_text_names_cause_and_log() {
        let err = anyhow::anyhow!("%LOCALAPPDATA% tidak ditemukan");
        let text = startup_error_text(&err);
        assert!(text.contains("%LOCALAPPDATA% tidak ditemukan"), "must name the cause: {text}");
        assert!(text.contains("huntr.log"), "must point at the log file: {text}");
    }

    #[test]
    fn force_loopback_rewrites_any_host_to_127_0_0_1() {
        assert_eq!(force_loopback("0.0.0.0:8787"), "127.0.0.1:8787", "a routable bind is forced to loopback");
        assert_eq!(force_loopback("127.0.0.1:9000"), "127.0.0.1:9000", "the port is kept");
        assert_eq!(force_loopback("192.168.1.5:8787"), "127.0.0.1:8787");
        assert_eq!(force_loopback("garbage"), "127.0.0.1:8787", "unparseable falls back to the default");
    }
}
