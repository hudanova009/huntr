//! Extract the bundled Node runtime and browser-agent once, into a directory
//! named by the payload's content hash (spec §5), with an all-or-nothing copy
//! and an integrity check so a half-written or tampered program dir is never
//! trusted.
//!
//! The core (`content_hash`, `extract_into`, `verify`, `materialize`) is pure and
//! feature-independent, so it is tested without a real `node.exe`. Only the thin
//! `ensure_extracted` wrapper, which pulls the real payload from the embedded
//! bundle, is compiled under the `packaged` feature.

use anyhow::Result;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Where the extracted runtime lives and the two paths the rest of HUNTR needs.
pub struct ExtractedBundle {
    pub dir: PathBuf,
    pub node_exe: PathBuf,
    pub agent_dir: PathBuf,
}

/// Hex SHA-256 over the payload's `(path, bytes)` pairs, sorted by path so the
/// hash depends on contents only, never on iteration order (spec §5).
pub(crate) fn content_hash(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (path, bytes) in sorted {
        // Length-prefix each field so no two different file sets can hash the same.
        hasher.update((path.len() as u64).to_le_bytes());
        hasher.update(path.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    hex::encode(hasher.finalize())
}

/// `<dest>.partial`, the path the extract writes to before the atomic rename.
fn partial_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(".partial");
    PathBuf::from(s)
}

/// All-or-nothing extract: write every file under `<dest>.partial`, then rename
/// to `dest`. Any error removes the partial dir and leaves no `dest`.
pub(crate) fn extract_into(dest: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    let partial = partial_path(dest);
    let _ = std::fs::remove_dir_all(&partial);

    let write_all = || -> Result<()> {
        for (rel, bytes) in files {
            let target = partial.join(rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, bytes)?;
        }
        Ok(())
    };
    if let Err(e) = write_all() {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }

    // Rename needs the target absent on Windows; clear any incomplete dest first.
    let _ = std::fs::remove_dir_all(dest);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Err(e) = std::fs::rename(&partial, dest) {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e.into());
    }
    Ok(())
}

/// True when every manifest-listed relative path exists under `dir`.
pub(crate) fn verify(dir: &Path, manifest: &[String]) -> bool {
    manifest.iter().all(|rel| dir.join(rel).exists())
}

/// Remove every entry of `root` whose name is not `keep`.
fn remove_stale_siblings(root: &Path, keep: &str) -> Result<()> {
    if !root.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(root)?.flatten() {
        if entry.file_name() != std::ffi::OsStr::new(keep) {
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

/// Reuse `program_root\<hash>` when it already holds every manifest file, else
/// (re)extract it, then delete sibling `program_root\*` entries whose name is not
/// the current hash. Returns the program dir.
pub(crate) fn materialize(
    program_root: &Path,
    files: &[(String, Vec<u8>)],
    manifest: &[String],
) -> Result<PathBuf> {
    let hash = content_hash(files);
    let dir = program_root.join(&hash);
    if !verify(&dir, manifest) {
        extract_into(&dir, files)?;
    }
    remove_stale_siblings(program_root, &hash)?;
    Ok(dir)
}

/// The real single-exe payload: the embedded Node runtime + browser-agent,
/// assembled into `deploy/payload` by `buat-exe.bat` and extracted once per PC.
#[cfg(feature = "packaged")]
mod packaged_impl {
    use super::*;
    use rust_embed::RustEmbed;

    #[derive(RustEmbed)]
    #[folder = "deploy/payload"]
    struct Payload;

    /// The committed integrity anchors, one relative path per line. Only the
    /// `pack::payload_tests` manifest test reads this (anchors == tracked payload);
    /// runtime extraction verifies the full embedded payload via
    /// `extracted_verify_list`, not this file.
    const MANIFEST: &str = include_str!("../../deploy/bundle-manifest.txt");

    fn manifest() -> Vec<String> {
        MANIFEST
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect()
    }

    fn payload_files() -> Vec<(String, Vec<u8>)> {
        Payload::iter()
            .filter_map(|rel| Payload::get(&rel).map(|f| (rel.to_string(), f.data.into_owned())))
            .collect()
    }

    /// The manifest's listed paths — exposed so the §11 "isi paket sesuai daftar"
    /// test in `pack` can compare them against what the embed actually carries.
    pub(crate) fn manifest_paths() -> Vec<String> {
        manifest()
    }

    /// The integrity list `ensure_extracted` verifies after extraction: every file
    /// the exe actually embeds, not just the manifest anchors. So if any one is
    /// lost later — node.exe quarantined by antivirus, a node_modules file
    /// deleted — the next launch sees the gap and re-extracts (spec §5, §7),
    /// instead of reusing a program dir that passes an anchors-only check.
    pub(crate) fn extracted_verify_list(files: &[(String, Vec<u8>)]) -> Vec<String> {
        files.iter().map(|(rel, _)| rel.clone()).collect()
    }

    /// Every relative path the embed carries under `deploy/payload`.
    pub(crate) fn embedded_paths() -> Vec<String> {
        Payload::iter().map(|c| c.to_string()).collect()
    }

    /// Extraction writes to one shared dir under `%LOCALAPPDATA%\HUNTR`. Two
    /// HUNTR.exe double-clicked at once both reach here before the single-instance
    /// port guard fires, so serialise within the process; the materialise step
    /// then reuses a dir a sibling process already finished.
    static EXTRACT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Extract the payload to `%LOCALAPPDATA%\HUNTR\program\<content-hash>` (or
    /// reuse it when already complete) and return the paths HUNTR runs from.
    pub fn ensure_extracted() -> Result<ExtractedBundle> {
        let _guard = EXTRACT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let program_root = crate::pack::dirs::base_dir()?.join("program");
        let files = payload_files();
        // Verify against every embedded file, not just the manifest anchors, so a
        // later loss of node.exe (or any payload file) forces a re-extract.
        let verify_list = extracted_verify_list(&files);
        let dir = materialize(&program_root, &files, &verify_list)?;
        Ok(ExtractedBundle {
            node_exe: dir.join("node.exe"),
            agent_dir: dir.join("agent"),
            dir,
        })
    }
}

#[cfg(feature = "packaged")]
pub use packaged_impl::ensure_extracted;
#[cfg(feature = "packaged")]
pub(crate) use packaged_impl::{embedded_paths, manifest_paths};

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str, bytes: &[u8]) -> (String, Vec<u8>) {
        (path.to_string(), bytes.to_vec())
    }

    #[test]
    fn content_hash_is_stable_and_order_independent() {
        let a = vec![f("node.exe", b"NODE"), f("agent/server.mjs", b"SRV")];
        let b = vec![f("agent/server.mjs", b"SRV"), f("node.exe", b"NODE")];
        assert_eq!(content_hash(&a), content_hash(&b), "order must not matter");
        assert_eq!(content_hash(&a), content_hash(&a), "must be stable");
        let c = vec![f("node.exe", b"NODE"), f("agent/server.mjs", b"CHANGED")];
        assert_ne!(content_hash(&a), content_hash(&c), "content change must change hash");
    }

    #[test]
    fn extraction_is_all_or_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("prog");
        // Second entry's parent is the first entry, written as a file: the copy
        // fails mid-way, deterministically, on every platform.
        let files = vec![f("dir", b"iamafile"), f("dir/inner.txt", b"y")];
        assert!(extract_into(&dest, &files).is_err());
        assert!(!dest.exists(), "a failed extract must leave no program dir");
        let partial = {
            let mut s = dest.clone().into_os_string();
            s.push(".partial");
            PathBuf::from(s)
        };
        assert!(!partial.exists(), "the partial dir must be cleaned up");
    }

    #[test]
    fn missing_bundled_file_triggers_reextract() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("program");
        let files = vec![f("node.exe", b"NODE"), f("agent/server.mjs", b"SRV")];
        let manifest = vec!["node.exe".to_string(), "agent/server.mjs".to_string()];

        let dir1 = materialize(&root, &files, &manifest).unwrap();
        assert!(dir1.join("node.exe").exists());
        assert!(dir1.join("agent/server.mjs").exists());

        std::fs::remove_file(dir1.join("agent/server.mjs")).unwrap();
        assert!(!verify(&dir1, &manifest), "a deleted file must fail verify");

        let dir2 = materialize(&root, &files, &manifest).unwrap();
        assert_eq!(dir1, dir2, "same payload -> same hash dir");
        assert!(dir2.join("agent/server.mjs").exists(), "missing file re-materialised");
    }

    #[test]
    fn stale_program_dirs_are_removed_after_success() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("program");
        std::fs::create_dir_all(root.join("oldhash")).unwrap();
        std::fs::write(root.join("oldhash").join("junk"), b"x").unwrap();

        let files = vec![f("node.exe", b"NODE")];
        let manifest = vec!["node.exe".to_string()];
        let dir = materialize(&root, &files, &manifest).unwrap();

        assert!(dir.exists());
        assert!(!root.join("oldhash").exists(), "stale sibling must be removed");
        let remaining: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(remaining.len(), 1, "only the current hash dir remains: {remaining:?}");
    }

    #[cfg(feature = "packaged")]
    #[test]
    fn verify_list_covers_every_embedded_file_not_just_anchors() {
        // ensure_extracted must verify node.exe and node_modules too, so a later
        // loss of any of them re-extracts instead of silently reusing the dir.
        let files = vec![
            f("node.exe", b"N"),
            f("agent/server.mjs", b"S"),
            f("agent/package.json", b"P"),
            f("agent/node_modules/playwright-core/package.json", b"X"),
        ];
        let list = super::packaged_impl::extracted_verify_list(&files);
        assert!(list.contains(&"node.exe".to_string()), "node.exe must be on the verify list");
        assert!(
            list.contains(&"agent/node_modules/playwright-core/package.json".to_string()),
            "node_modules files must be on the verify list"
        );
        assert_eq!(list.len(), files.len(), "every embedded file is verified, not just the anchors");
    }
}
