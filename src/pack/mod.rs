//! Packaging support: one codebase, two runtimes — the default console build and
//! the shipped single-exe (built with `--features packaged`). Directory resolution
//! and the version string live here; the Windows GUI shell and the packaging build
//! come in later modules, behind `#[cfg(feature = "packaged")]`.

pub mod bundle;
pub mod dirs;
pub mod port;
pub mod spawn;

// Re-export the helpers used so far; later tasks (bundle, shell, build) extend
// this list as they consume base_dir / log_path / version_string.
pub use dirs::{config_file_default, default_data_dir, default_key_dir};

#[cfg(feature = "packaged")]
pub mod embed;
#[cfg(feature = "packaged")]
pub use embed::{embedded_playbooks, embedded_ui_router};

#[cfg(feature = "packaged")]
pub mod shell;

/// Whether this binary was built as the shipped single-exe (`--features packaged`).
pub fn is_packaged() -> bool {
    cfg!(feature = "packaged")
}

/// Ask the HUNTR already on `addr` to exit, proving we are also HUNTR with the
/// one-time nonce it wrote to `base\takeover.nonce` at startup. Returns `true`
/// once the port frees. Used by a newer `HUNTR.exe` taking over from an older one.
#[cfg(feature = "packaged")]
pub async fn request_takeover(addr: &str) -> anyhow::Result<bool> {
    let nonce = std::fs::read_to_string(dirs::base_dir()?.join("takeover.nonce")).unwrap_or_default();
    let nonce = nonce.trim();
    if nonce.is_empty() {
        return Ok(false);
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    let asked = client
        .post(format!("http://{}/api/exit", addr))
        .header("x-huntr-takeover", nonce)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    if !asked {
        return Ok(false);
    }
    // Wait for the old instance to release the port (up to ~5s).
    for _ in 0..50 {
        if tokio::net::TcpListener::bind(addr).await.is_ok() {
            return Ok(true);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Ok(false)
}
