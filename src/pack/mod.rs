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
// version_string() is consumed by the packaged GUI shell (tray tooltip); the
// default build keeps the re-export as public API but never calls it itself.
#[cfg_attr(not(feature = "packaged"), allow(unused_imports))]
pub use dirs::version_string;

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

#[cfg(all(test, feature = "packaged"))]
mod payload_tests {
    use std::collections::BTreeSet;

    /// Spec §8 step 3 / §11: the tracked payload under `deploy/payload` carries
    /// exactly the integrity anchors the manifest declares — no missing anchor, no
    /// unlisted extra (`.gitkeep` is the folder placeholder and does not count).
    /// `buat-exe.bat`'s build-added node.exe/node_modules are gitignored, so a
    /// clean checkout keeps the two in step; runtime integrity (which does cover
    /// node.exe) is `ensure_extracted`'s job, not this list's.
    #[test]
    fn embedded_payload_matches_the_manifest() {
        let manifest: BTreeSet<String> = super::bundle::manifest_paths().into_iter().collect();
        let payload: BTreeSet<String> = super::bundle::embedded_paths()
            .into_iter()
            .filter(|p| p != ".gitkeep")
            .collect();
        assert_eq!(
            payload, manifest,
            "deploy/payload must carry exactly the files listed in deploy/bundle-manifest.txt"
        );
    }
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

/// One-time, on explicit request only (spec §9): copy a project checkout's
/// `data\` and `keys\` into the packaged data home so the owner's scans, findings
/// and keys move to the single-exe install. HUNTR must be stopped first — this
/// never runs automatically, and it refuses to overwrite an existing `data\`
/// (which would clobber a fresh install's database).
#[cfg(feature = "packaged")]
pub fn import_owner_data(from_project_root: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::{bail, Context};
    let base = dirs::base_dir()?;
    std::fs::create_dir_all(&base).with_context(|| format!("membuat folder {}", base.display()))?;
    for sub in ["data", "keys"] {
        let src = from_project_root.join(sub);
        if !src.is_dir() {
            continue;
        }
        let dest = base.join(sub);
        if dest.exists() {
            bail!(crate::tr!(
                "folder {} sudah ada; hentikan dan pindahkan manual agar data lama tidak tertimpa",
                "{} already exists; stop and move it by hand so existing data is not overwritten",
                dest.display()
            ));
        }
        copy_dir_all(&src, &dest).with_context(|| format!("menyalin {}", src.display()))?;
    }
    Ok(())
}

#[cfg(feature = "packaged")]
fn copy_dir_all(src: &std::path::Path, dest: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}
