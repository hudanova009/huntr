//! Local-filesystem code source: the standalone counterpart to the SSH/SFTP
//! backend in [`crate::ssh`]. All operations are confined to a chosen root
//! folder so HUNTR can inspect and patch a programmer's local project directly.

use crate::patching::{apply_block, backup_name, WriteOutcome};
use crate::tr;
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
        return Err(anyhow!(tr!("Jalur file tidak valid.", "Invalid file path.")));
    }
    let norm = rp.replace('\\', "/");
    if norm.starts_with('/') {
        return Err(anyhow!(tr!("Jalur '{}' harus relatif terhadap folder proyek.", "Path '{}' must be relative to the project folder.", rel_path)));
    }
    if norm.as_bytes().get(1) == Some(&b':') {
        return Err(anyhow!(tr!("Jalur '{}' harus relatif terhadap folder proyek.", "Path '{}' must be relative to the project folder.", rel_path)));
    }
    if norm.is_empty() {
        return Ok(app_root.to_path_buf());
    }
    for seg in norm.split('/') {
        if seg == ".." || seg == "." || seg.is_empty() {
            return Err(anyhow!(tr!(
                "Bagian jalur '{}' tidak diizinkan karena bisa keluar dari folder proyek.",
                "Path segment '{}' is not allowed because it could leave the project folder.",
                seg
            )));
        }
    }
    let candidate = app_root.join(&norm);
    if !candidate.starts_with(app_root) {
        return Err(anyhow!(tr!("Jalur ini keluar dari folder proyek.", "This path leaves the project folder.")));
    }
    // Defeat symlink / Windows junction escapes that the lexical checks above miss:
    // canonicalize the nearest existing ancestor of the candidate and confirm it
    // still resolves inside the canonical root. A link inside the root that points
    // outside resolves to an outside path and is rejected here.
    if let Ok(canon_root) = app_root.canonicalize() {
        if let Some(existing) = nearest_existing(&candidate) {
            if let Ok(canon) = existing.canonicalize() {
                if !canon.starts_with(&canon_root) {
                    return Err(anyhow!(tr!(
                        "Jalur ini keluar dari folder proyek lewat tautan (symlink/junction).",
                        "This path leaves the project folder through a link (symlink/junction)."
                    )));
                }
            }
        }
    }
    Ok(candidate)
}

/// Deepest ancestor of `p` (including `p`) that exists on disk, for canonicalization.
fn nearest_existing(p: &Path) -> Option<PathBuf> {
    let mut cur: Option<&Path> = Some(p);
    while let Some(c) = cur {
        if c.exists() {
            return Some(c.to_path_buf());
        }
        cur = c.parent();
    }
    None
}

/// Ensure `app_root` exists and is a directory; returns the canonical-ish path.
pub fn validate_root(app_root: &str) -> Result<PathBuf> {
    let root = app_root.trim();
    if root.is_empty() {
        return Err(anyhow!(tr!("Isi folder proyek.", "Enter the project folder.")));
    }
    let p = PathBuf::from(root);
    if !p.exists() {
        return Err(anyhow!(tr!("Folder '{}' tidak ditemukan.", "Folder '{}' not found.", root)));
    }
    if !p.is_dir() {
        return Err(anyhow!(tr!("'{}' bukan folder.", "'{}' is not a folder.", root)));
    }
    Ok(p)
}

/// Read a file inside `root` (256KB cap, lossy UTF-8).
pub fn read_file(root: &Path, rel_path: &str) -> Result<String> {
    let abs = sanitize_local_path(root, rel_path)?;
    let meta = fs::metadata(&abs)
        .map_err(|e| anyhow!(tr!("Gagal membaca {}: {}", "Could not read {}: {}", rel_path, e)))?;
    if meta.len() > READ_CAP {
        return Err(anyhow!(tr!("File {} lebih besar dari 256 KB.", "File {} is larger than 256 KB.", rel_path)));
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
            if name.ends_with(".huntr.bak") || name.ends_with(".haven.bak") {
                continue;
            }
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
        return Err(anyhow!(tr!("Kata pencarian harus 1 sampai 120 karakter.", "The search text must be 1 to 120 characters.")));
    }
    let mut out = Vec::new();
    walk_collect(root, root, q, &mut out);
    if out.is_empty() {
        Ok("No matches found.".to_string())
    } else {
        Ok(out.join("\n").chars().take(6000).collect())
    }
}

/// Replace the single occurrence of `from` with `to` in a project file. Other
/// changes in the file are kept, and nothing is written when the block no
/// longer matches. The first write saves the original as `<rel>.huntr.bak`.
pub fn write_block(root: &Path, rel_path: &str, from: &str, to: &str, branch: Option<&str>) -> Result<WriteOutcome> {
    let abs = sanitize_local_path(root, rel_path)?;
    let backup_rel = backup_name(rel_path);
    let backup_abs = sanitize_local_path(root, &backup_rel)?;

    let original = fs::read(&abs).map_err(|e| anyhow!(tr!("Gagal membaca {}: {}", "Could not read {}: {}", rel_path, e)))?;
    let current = std::str::from_utf8(&original)
        .map_err(|_| anyhow!(tr!("{} bukan teks UTF-8, jadi tidak bisa diperbaiki otomatis", "{} is not UTF-8 text, so it cannot be fixed automatically", rel_path)))?;
    let updated = match apply_block(current, from, to) {
        Ok(text) => text,
        Err(e) => return Ok(WriteOutcome::Conflict(e.to_string())),
    };

    if let Some(branch) = branch {
        ensure_branch(root, branch);
    }
    if !backup_abs.exists() {
        fs::write(&backup_abs, &original)?;
    }
    fs::write(&abs, updated.as_bytes())?;
    Ok(WriteOutcome::Written { backup_rel })
}

/// Create and enter the safety branch once. If it already exists, stay on
/// whatever branch the operator has chosen. Best-effort: a missing git never
/// blocks a patch.
fn ensure_branch(root: &Path, branch: &str) {
    if !root.join(".git").exists() {
        return;
    }
    let git = |args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        cmd.current_dir(root).args(args);
        crate::pack::spawn::hidden(&mut cmd);
        cmd.output().map(|o| o.status.success()).unwrap_or(false)
    };
    if !git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", branch)]) {
        git(&["checkout", "-b", branch]);
    }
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
    fn jail_blocks_symlink_escape() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("s.txt"), "secret").unwrap();
        let link = root.path().join("link");

        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(outside.path())
                .status()
                .unwrap();
            assert!(status.success(), "could not create junction for test");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        }

        // "link/s.txt" is lexically clean (no ..) but resolves OUTSIDE the root.
        assert!(
            sanitize_local_path(root.path(), "link/s.txt").is_err(),
            "symlink/junction escape must be blocked"
        );
        // A genuine in-root file still resolves fine.
        std::fs::write(root.path().join("ok.txt"), "x").unwrap();
        assert!(sanitize_local_path(root.path(), "ok.txt").is_ok());
    }

    fn write(d: &tempfile::TempDir, from: &str, to: &str) -> WriteOutcome {
        write_block(d.path(), "f.js", from, to, None).unwrap()
    }

    fn text(d: &tempfile::TempDir, name: &str) -> String {
        std::fs::read_to_string(d.path().join(name)).unwrap()
    }

    #[test]
    fn two_fixes_in_one_file_both_survive_and_undo_separately() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("f.js"), "a\nb\nc\n").unwrap();
        assert_eq!(
            write(&d, "a", "A"),
            WriteOutcome::Written { backup_rel: "f.js.huntr.bak".into() }
        );
        write(&d, "c", "C");
        assert_eq!(text(&d, "f.js"), "A\nb\nC\n");
        write(&d, "A", "a");
        assert_eq!(text(&d, "f.js"), "a\nb\nC\n");
        assert_eq!(text(&d, "f.js.huntr.bak"), "a\nb\nc\n");
    }

    #[test]
    fn edited_file_is_left_untouched_on_conflict() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("f.js"), "sudah diedit\n").unwrap();
        assert!(matches!(write(&d, "a = 1", "a = 2"), WriteOutcome::Conflict(_)));
        assert_eq!(text(&d, "f.js"), "sudah diedit\n");
        assert!(!d.path().join("f.js.huntr.bak").exists());
    }

    #[test]
    fn non_utf8_file_is_refused_not_corrupted() {
        let d = tempfile::tempdir().unwrap();
        let bytes = [0x61, 0xE9, 0x0A];
        std::fs::write(d.path().join("f.js"), bytes).unwrap();
        let e = write_block(d.path(), "f.js", "a", "b", None).unwrap_err();
        assert!(e.to_string().contains("UTF-8"));
        assert_eq!(std::fs::read(d.path().join("f.js")).unwrap(), bytes);
    }

    #[test]
    fn writes_stay_inside_the_root() {
        let d = tempfile::tempdir().unwrap();
        assert!(write_block(d.path(), "../f.js", "a", "b", None).is_err());
    }

    #[test]
    fn one_branch_per_scan_and_operator_choice_is_respected() {
        let d = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(d.path())
                .args(args)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "t@t.local"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(d.path().join("f.js"), "a\nb\nc\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "init"]);

        let branch = Some("huntr-fix/scan-9");
        write_block(d.path(), "f.js", "a", "A", branch).unwrap();
        write_block(d.path(), "f.js", "b", "B", branch).unwrap();
        assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"]), "huntr-fix/scan-9");
        assert_eq!(text(&d, "f.js"), "A\nB\nc\n");

        git(&["checkout", "-q", "-b", "punya-operator"]);
        write_block(d.path(), "f.js", "c", "C", branch).unwrap();
        assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"]), "punya-operator");
        assert_eq!(text(&d, "f.js"), "A\nB\nC\n");
    }

    #[test]
    fn search_skips_haven_backups() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("app.js"), "sqlQuery(a)\n").unwrap();
        std::fs::write(d.path().join("app.js.huntr.bak"), "sqlQuery(lama)\n").unwrap();
        let out = search_code(d.path(), "sqlQuery").unwrap();
        assert!(out.contains("app.js:1") && !out.contains("huntr.bak"));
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
