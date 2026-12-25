use crate::tr;
use anyhow::{anyhow, Result};
use std::env;
use std::path::{Path, PathBuf};

use super::is_packaged;

/// The data home. Packaged: `%LOCALAPPDATA%\HUNTR` (error if the variable is
/// unset/empty — never beside the `.exe`). Default build: the current directory.
pub fn base_dir() -> Result<PathBuf> {
    if !is_packaged() {
        return Ok(PathBuf::from("."));
    }
    let local = env::var("LOCALAPPDATA").unwrap_or_default();
    let local = local.trim();
    if local.is_empty() {
        return Err(anyhow!(tr!(
            "%LOCALAPPDATA% tidak ditemukan, jadi HUNTR tidak tahu di mana menyimpan datanya.",
            "%LOCALAPPDATA% is not set, so HUNTR cannot tell where to keep its data."
        )));
    }
    Ok(PathBuf::from(local).join("HUNTR"))
}

/// Default `data_dir`. Packaged: `<base>\data`. Default build: `./data`.
pub fn default_data_dir() -> String {
    packaged_subdir("data").unwrap_or_else(|| "./data".to_string())
}

/// Default `key_dir`. Packaged: `<base>\keys`. Default build: `./keys`.
pub fn default_key_dir() -> String {
    packaged_subdir("keys").unwrap_or_else(|| "./keys".to_string())
}

/// `<base>\<name>` as a string when packaged and the base resolves, else `None`.
fn packaged_subdir(name: &str) -> Option<String> {
    if !is_packaged() {
        return None;
    }
    base_dir()
        .ok()
        .map(|b| b.join(name).to_string_lossy().into_owned())
}

/// Where `AppConfig::load` looks for a config file when none is passed and no
/// `HUNTR_CONFIG`/`ARTEX_CONFIG` env is set.
pub fn config_file_default() -> PathBuf {
    if is_packaged() {
        // base_dir only fails when %LOCALAPPDATA% is unset, which the packaged
        // shell reports and exits on before this runs; the `.` fallback keeps a
        // missing config from being read, which is the right default anyway.
        return base_dir()
            .map(|b| b.join("huntr.json"))
            .unwrap_or_else(|_| PathBuf::from("huntr.json"));
    }
    // Default build: prefer ./huntr.json; fall back to a pre-rename ./haven.json
    // so an existing install keeps its configuration after the HUNTR rename.
    let legacy = PathBuf::from("haven.json");
    if !Path::new("huntr.json").exists() && legacy.exists() {
        legacy
    } else {
        PathBuf::from("huntr.json")
    }
}

/// Packaged: `<base>\huntr.log`. Default build: `None` (logs go to the console).
pub fn log_path() -> Option<PathBuf> {
    if !is_packaged() {
        return None;
    }
    base_dir().ok().map(|b| b.join("huntr.log"))
}

/// `CARGO_PKG_VERSION`, plus the build commit from `HUNTR_BUILD_REV` when set.
pub fn version_string() -> String {
    let base = env!("CARGO_PKG_VERSION");
    match option_env!("HUNTR_BUILD_REV") {
        Some(rev) if !rev.trim().is_empty() => format!("{} ({})", base, rev.trim()),
        _ => base.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // base_dir / default_* read the process-global LOCALAPPDATA; serialize the
    // tests that mutate it.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[cfg(feature = "packaged")]
    #[test]
    fn packaged_data_home_is_localappdata_huntr() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("LOCALAPPDATA", r"C:\Users\x\AppData\Local");
        let base = base_dir().unwrap();
        assert_eq!(base, PathBuf::from(r"C:\Users\x\AppData\Local").join("HUNTR"));
        assert_eq!(default_data_dir(), base.join("data").to_string_lossy().into_owned());
        assert_eq!(default_key_dir(), base.join("keys").to_string_lossy().into_owned());
    }

    #[cfg(feature = "packaged")]
    #[test]
    fn packaged_missing_localappdata_is_error_not_panic() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("LOCALAPPDATA");
        assert!(base_dir().is_err(), "base_dir must be an error, not a panic, when LOCALAPPDATA is unset");
    }

    #[cfg(not(feature = "packaged"))]
    #[test]
    fn default_build_keeps_dot_data_and_dot_keys() {
        assert_eq!(default_data_dir(), "./data");
        assert_eq!(default_key_dir(), "./keys");
        assert_eq!(base_dir().unwrap(), PathBuf::from("."));
    }
}
