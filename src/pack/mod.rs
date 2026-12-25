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

/// Whether this binary was built as the shipped single-exe (`--features packaged`).
pub fn is_packaged() -> bool {
    cfg!(feature = "packaged")
}
