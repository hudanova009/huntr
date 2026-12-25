//! Local-filesystem code source: the standalone counterpart to the SSH/SFTP
//! backend in [`crate::ssh`]. All operations are confined to a chosen root
//! folder so HAVEN can inspect and patch a programmer's local project directly.

use anyhow::{anyhow, Result};
use std::fs;
use std::path::{Path, PathBuf};

const READ_CAP: u64 = 256 * 1024;
const SKIP_DIRS: [&str; 5] = ["node_modules", ".git", "vendor", "dist", "storage"];

/// Validate that `rel_path` stays inside `app_root` (blocks `..`, absolute
/// paths, drive letters and null bytes) and return the joined absolute path.
pub fn sanitize_local_path(app_root: &Path, rel_path: &str) -> Result<PathBuf> {
    let rp = rel_path.trim();
    if rp.contains('\0') {
        return Err(anyhow!("invalid null byte in path"));
    }
    let norm = rp.replace('\\', "/");
    if norm.starts_with('/') {
        return Err(anyhow!("absolute path '{}' not allowed; use a path relative to the project root", rel_path));
    }
    if norm.as_bytes().get(1) == Some(&b':') {
        return Err(anyhow!("drive-qualified path '{}' not allowed; use a relative path", rel_path));
    }
    if norm.is_empty() {
        return Ok(app_root.to_path_buf());
    }
    for seg in norm.split('/') {
        if seg == ".." || seg == "." || seg.is_empty() {
            return Err(anyhow!(
                "path traversal or invalid segment '{}' blocked by local path jail",
                seg
            ));
        }
    }
    let candidate = app_root.join(&norm);
    if !candidate.starts_with(app_root) {
        return Err(anyhow!("resolved path escapes the project root"));
    }
    Ok(candidate)
}

/// Ensure `app_root` exists and is a directory; returns the canonical-ish path.
pub fn validate_root(app_root: &str) -> Result<PathBuf> {
    let root = app_root.trim();
    if root.is_empty() {
        return Err(anyhow!("path folder lokal tidak boleh kosong"));
    }
    let p = PathBuf::from(root);
    if !p.exists() {
        return Err(anyhow!("folder '{}' tidak ditemukan", root));
    }
    if !p.is_dir() {
        return Err(anyhow!("'{}' bukan folder (direktori)", root));
    }
    Ok(p)
}

/// Read a file inside `root` (256KB cap, lossy UTF-8).
pub fn read_file(root: &Path, rel_path: &str) -> Result<String> {
    let abs = sanitize_local_path(root, rel_path)?;
    let meta = fs::metadata(&abs)
        .map_err(|e| anyhow!("gagal membaca {}: {}", rel_path, e))?;
    if meta.len() > READ_CAP {
        return Err(anyhow!("file {} melebihi batas aman 256KB", rel_path));
    }
    let bytes = fs::read(&abs)?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

fn rel_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn walk_collect(dir: &Path, root: &Path, query: &str, out: &mut Vec<String>) {
    if out.len() >= 35 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        if out.len() >= 35 {
            return;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_ref()) {
                continue;
            }
            walk_collect(&path, root, query, out);
        } else if path.is_file() {
            let meta = match fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.len() > READ_CAP {
                continue;
            }
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let content = String::from_utf8_lossy(&bytes);
            for (i, line) in content.lines().enumerate() {
                if line.contains(query) {
                    out.push(format!("{}:{}:{}", rel_display(root, &path), i + 1, line.trim()));
                    if out.len() >= 35 {
                        return;
                    }
                }
            }
        }
    }
}

/// Search source files under `root` for a literal substring (read-only).
pub fn search_code(root: &Path, query: &str) -> Result<String> {
    let q = query.trim();
    if q.is_empty() || q.len() > 120 {
        return Err(anyhow!("search query must be 1..=120 chars"));
    }
    let mut out = Vec::new();
    walk_collect(root, root, q, &mut out);
    if out.is_empty() {
        Ok("No matches found.".to_string())
    } else {
        Ok(out.join("\n").chars().take(6000).collect())
    }
}

/// Apply a patch, writing a one-time `<rel>.haven.bak` backup of the original.
pub fn apply_patch_with_backup(
    root: &Path,
    rel_path: &str,
    patched: &str,
    _finding_id: i64,
) -> Result<String> {
    let abs = sanitize_local_path(root, rel_path)?;
    let backup_rel = format!("{}.haven.bak", rel_path.trim().replace('\\', "/").trim_start_matches('/'));
    let backup_abs = sanitize_local_path(root, &backup_rel)?;

    if !backup_abs.exists() {
        let original = fs::read(&abs)
            .map_err(|e| anyhow!("gagal membaca file asli {}: {}", rel_path, e))?;
        fs::write(&backup_abs, &original)?;
    }
    fs::write(&abs, patched.as_bytes())?;
    Ok(backup_rel)
}

/// Restore a file from its `.haven.bak` backup.
pub fn rollback_patch(root: &Path, rel_path: &str, backup_rel: &str) -> Result<()> {
    let abs = sanitize_local_path(root, rel_path)?;
    let bak_abs = sanitize_local_path(root, backup_rel)?;
    let original = fs::read(&bak_abs)
        .map_err(|e| anyhow!("backup {} tidak ditemukan: {}", backup_rel, e))?;
    fs::write(&abs, &original)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jail_blocks_traversal_and_absolute() {
        let d = tempfile::tempdir().unwrap();
        assert!(sanitize_local_path(d.path(), "src/app.rs").is_ok());
        assert!(sanitize_local_path(d.path(), "../secret").is_err());
        assert!(sanitize_local_path(d.path(), "/etc/passwd").is_err());
        assert!(sanitize_local_path(d.path(), "a\0b").is_err());
    }

    #[test]
    fn apply_creates_backup_then_rollback_restores() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("f.js"), "ORIG\n").unwrap();
        let bak = apply_patch_with_backup(d.path(), "f.js", "FIXED\n", 7).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.path().join("f.js")).unwrap(),
            "FIXED\n"
        );
        assert!(d.path().join(&bak).exists());
        rollback_patch(d.path(), "f.js", &bak).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.path().join("f.js")).unwrap(),
            "ORIG\n"
        );
    }

    #[test]
    fn search_finds_seeded_text_and_skips_node_modules() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("app.js"), "let x = sqlQuery(input);\n").unwrap();
        std::fs::create_dir_all(d.path().join("node_modules")).unwrap();
        std::fs::write(d.path().join("node_modules/lib.js"), "sqlQuery noise\n").unwrap();
        let out = search_code(d.path(), "sqlQuery").unwrap();
        assert!(out.contains("app.js"));
        assert!(!out.contains("node_modules"));
    }
}
