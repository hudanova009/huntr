//! Build script. Two jobs:
//!
//! 1. Always: expose `HUNTR_BUILD_REV` (git short commit + a `+` when the tree is
//!    dirty) so `pack::version_string()` can report the exact build (spec §8).
//! 2. Packaged only (`CARGO_FEATURE_PACKAGED` set): bake the HUNTR icon and
//!    version info into the exe. A build script cannot read the crate's Cargo
//!    features as `cfg`, so the gate is the env var Cargo sets for us.
//!
//! The resource step is best-effort: a dev PC may lack `rc.exe`, and the default
//! `cargo build` must never fail because of packaging. The real single-exe is
//! built by `buat-exe.bat` on a machine that has the MSVC resource compiler.

fn main() {
    emit_build_rev();

    #[cfg(windows)]
    maybe_embed_resource();
}

fn emit_build_rev() {
    let rev = run_git(&["rev-parse", "--short", "HEAD"]);
    let dirty = run_git(&["status", "--porcelain"]).map(|s| !s.trim().is_empty()).unwrap_or(false);
    let marker = match rev {
        Some(r) if !r.is_empty() => {
            if dirty {
                format!("{r}+")
            } else {
                r
            }
        }
        _ => "unknown".to_string(),
    };
    println!("cargo:rustc-env=HUNTR_BUILD_REV={marker}");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/index");
}

fn run_git(args: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

#[cfg(windows)]
fn maybe_embed_resource() {
    if std::env::var_os("CARGO_FEATURE_PACKAGED").is_none() {
        return; // default build: no icon, no version resource, no extra cost
    }
    let icon = "deploy/huntr.ico";
    if !std::path::Path::new(icon).exists() {
        println!("cargo:warning=deploy/huntr.ico is missing; the packaged exe will have no icon");
        return;
    }
    println!("cargo:rerun-if-changed=deploy/huntr.ico");

    let mut res = winresource::WindowsResource::new();
    // The exe's own icon (Explorer, taskbar, Alt-Tab) and the named resource the
    // tray loads by name (pack::shell TRAY_ICON_RESOURCE = "app-icon").
    res.set_icon(icon);
    res.set_icon_with_id(icon, "app-icon");
    res.set("ProductName", "HUNTR");
    res.set("FileDescription", "HUNTR — autonomous multi-agent penetration testing platform");
    res.set("CompanyName", "HUNTR");
    res.set("LegalCopyright", "AGPL-3.0-or-later");
    if let Err(e) = res.compile() {
        // No rc.exe on this machine; buat-exe.bat runs where one exists.
        println!("cargo:warning=HUNTR resource not embedded (no resource compiler?): {e}");
    }
}
