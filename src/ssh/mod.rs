use crate::db::SshTargetRecord;
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use russh::client;
use russh_keys::PublicKey;
use russh_sftp::client::SftpSession;
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct ClientHandler;

#[async_trait]
impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKey,
    ) -> std::result::Result<bool, Self::Error> {
        Ok(true)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: String, // "context" | "delete" | "insert"
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

/// Strictly validates that `rel_path` stays inside `app_root_path` (blocks `..`, null bytes, absolute escape).
pub fn sanitize_remote_path(app_root: &str, rel_path: &str) -> Result<String> {
    let root = app_root.trim().trim_end_matches('/');
    if root.is_empty() || !root.starts_with('/') {
        return Err(anyhow!("app_root_path must be an absolute Unix path (e.g. /var/www/app)"));
    }
    let clean_rel = rel_path
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string();
    if clean_rel.is_empty() {
        return Ok(root.to_string());
    }
    if clean_rel.contains('\0') {
        return Err(anyhow!("invalid null byte in path"));
    }
    for seg in clean_rel.split('/') {
        if seg == ".." || seg == "." || seg.is_empty() {
            return Err(anyhow!(
                "path traversal or invalid segment '{}' blocked by SSH path jail",
                seg
            ));
        }
    }
    Ok(format!("{}/{}", root, clean_rel))
}

/// Build a GitLab-style unified diff string + structured line array for red/green rendering.
pub fn build_diff(file_path: &str, original: &str, patched: &str) -> (String, Vec<DiffLine>) {
    let diff = TextDiff::from_lines(original, patched);
    let unified = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{}", file_path), &format!("b/{}", file_path))
        .to_string();

    let mut lines = Vec::new();
    let mut old_no = 1usize;
    let mut new_no = 1usize;
    for change in diff.iter_all_changes() {
        let text = change.to_string().trim_end_matches('\n').to_string();
        match change.tag() {
            ChangeTag::Equal => {
                lines.push(DiffLine {
                    kind: "context".into(),
                    old_line: Some(old_no),
                    new_line: Some(new_no),
                    text,
                });
                old_no += 1;
                new_no += 1;
            }
            ChangeTag::Delete => {
                lines.push(DiffLine {
                    kind: "delete".into(),
                    old_line: Some(old_no),
                    new_line: None,
                    text,
                });
                old_no += 1;
            }
            ChangeTag::Insert => {
                lines.push(DiffLine {
                    kind: "insert".into(),
                    old_line: None,
                    new_line: Some(new_no),
                    text,
                });
                new_no += 1;
            }
        }
    }
    (unified, lines)
}

async fn connect(cfg: &SshTargetRecord) -> Result<client::Handle<ClientHandler>> {
    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(30)),
        ..Default::default()
    });
    let addr = (cfg.host.as_str(), cfg.port as u16);
    let mut handle = tokio::time::timeout(
        Duration::from_secs(15),
        client::connect(config, addr, ClientHandler),
    )
    .await
    .map_err(|_| anyhow!("SSH connection to {}:{} timed out", cfg.host, cfg.port))??;

    let authed = if cfg.auth_type == "private_key" {
        let key_pair = russh_keys::decode_secret_key(&cfg.secret, None)
            .map_err(|e| anyhow!("invalid SSH private key: {}", e))?;
        handle
            .authenticate_publickey(&cfg.username, Arc::new(key_pair))
            .await?
    } else {
        handle
            .authenticate_password(&cfg.username, &cfg.secret)
            .await?
    };

    if !authed {
        return Err(anyhow!(
            "SSH authentication failed for {}@{}:{}",
            cfg.username,
            cfg.host,
            cfg.port
        ));
    }
    Ok(handle)
}

async fn exec_remote(handle: &client::Handle<ClientHandler>, cmd: &str) -> Result<(u32, String)> {
    let mut channel = handle.channel_open_session().await?;
    channel.exec(true, cmd).await?;
    let mut output = Vec::new();
    let mut exit_code = 0u32;
    while let Some(msg) = channel.wait().await {
        match msg {
            russh::ChannelMsg::Data { data } => output.extend_from_slice(&data),
            russh::ChannelMsg::ExtendedData { data, .. } => output.extend_from_slice(&data),
            russh::ChannelMsg::ExitStatus { exit_status } => exit_code = exit_status,
            _ => {}
        }
    }
    Ok((exit_code, String::from_utf8_lossy(&output).to_string()))
}

fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Test SSH connectivity and verify that `app_root_path` exists on the dev server.
pub async fn test_connection(cfg: &SshTargetRecord) -> Result<String> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let handle = connect(cfg).await?;
    let (code, out) = exec_remote(
        &handle,
        &format!(
            "test -d {} && ls -1 {} | head -n 12",
            shell_escape(&root),
            shell_escape(&root)
        ),
    )
    .await?;
    if code != 0 {
        return Err(anyhow!(
            "Connected via SSH, but app_root_path '{}' does not exist or is unreadable",
            root
        ));
    }
    Ok(format!("Connected to {}@{}:{} — root entries:\n{}", cfg.username, cfg.host, cfg.port, out.trim()))
}

/// Search code strictly inside `app_root_path` using grep (read-only).
pub async fn search_code(cfg: &SshTargetRecord, query: &str) -> Result<String> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let q = query.trim();
    if q.is_empty() || q.len() > 120 {
        return Err(anyhow!("search query must be 1..=120 chars"));
    }
    let handle = connect(cfg).await?;
    let cmd = format!(
        "cd {} && grep -rnI --exclude-dir=node_modules --exclude-dir=vendor --exclude-dir=.git --exclude-dir=storage --exclude-dir=dist -F {} . | head -n 35",
        shell_escape(&root),
        shell_escape(q)
    );
    let (_code, out) = exec_remote(&handle, &cmd).await?;
    if out.trim().is_empty() {
        Ok("No matches found.".to_string())
    } else {
        Ok(out.chars().take(6000).collect())
    }
}

/// Read a file inside `app_root_path` via SFTP (read-only).
pub async fn read_file(cfg: &SshTargetRecord, rel_path: &str) -> Result<String> {
    let abs = sanitize_remote_path(&cfg.app_root_path, rel_path)?;
    let handle = connect(cfg).await?;
    let channel = handle.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    let sftp = SftpSession::new(channel.into_stream()).await?;
    let mut file = sftp
        .open(&abs)
        .await
        .with_context(|| format!("failed to open remote file {}", abs))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).await?;
    if buf.len() > 256 * 1024 {
        return Err(anyhow!("file {} exceeds 256KB safety cap", rel_path));
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

/// Apply a verified patch via SFTP with mandatory `.aptiscan.bak` backup (and optional git branch).
pub async fn apply_patch_with_backup(
    cfg: &SshTargetRecord,
    rel_path: &str,
    patched_content: &str,
    finding_id: i64,
) -> Result<String> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let abs = sanitize_remote_path(&cfg.app_root_path, rel_path)?;
    let backup_rel = format!("{}.aptiscan.bak", rel_path.trim_start_matches('/'));
    let backup_abs = sanitize_remote_path(&cfg.app_root_path, &backup_rel)?;

    let handle = connect(cfg).await?;

    // Optional git safety branch if enabled and repo exists
    if cfg.auto_git_branch {
        let branch = format!("aptiscan-fix/finding-{}", finding_id);
        let _ = exec_remote(
            &handle,
            &format!(
                "cd {} && if [ -d .git ]; then git checkout -B {}; fi",
                shell_escape(&root),
                shell_escape(&branch)
            ),
        )
        .await;
    }

    // Create backup copy of original file via SFTP
    let channel = handle.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    let sftp = SftpSession::new(channel.into_stream()).await?;

    let mut orig_file = sftp.open(&abs).await?;
    let mut orig_bytes = Vec::new();
    orig_file.read_to_end(&mut orig_bytes).await?;
    drop(orig_file);

    let mut bak = sftp.create(&backup_abs).await?;
    bak.write_all(&orig_bytes).await?;
    bak.shutdown().await?;
    drop(bak);

    // Write patched content
    let mut target = sftp.create(&abs).await?;
    target.write_all(patched_content.as_bytes()).await?;
    target.shutdown().await?;

    Ok(backup_rel)
}

/// Roll back a previously applied patch from its `.aptiscan.bak` backup file via SFTP.
pub async fn rollback_patch(cfg: &SshTargetRecord, rel_path: &str, backup_rel: &str) -> Result<()> {
    let abs = sanitize_remote_path(&cfg.app_root_path, rel_path)?;
    let bak_abs = sanitize_remote_path(&cfg.app_root_path, backup_rel)?;
    let handle = connect(cfg).await?;
    let channel = handle.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    let sftp = SftpSession::new(channel.into_stream()).await?;

    let mut bak = sftp.open(&bak_abs).await?;
    let mut orig_bytes = Vec::new();
    bak.read_to_end(&mut orig_bytes).await?;
    drop(bak);

    let mut target = sftp.create(&abs).await?;
    target.write_all(&orig_bytes).await?;
    target.shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_jail_blocks_traversal() {
        assert_eq!(
            sanitize_remote_path("/var/www/kanda", "app/Http/Controllers/Auth.php").unwrap(),
            "/var/www/kanda/app/Http/Controllers/Auth.php"
        );
        assert!(sanitize_remote_path("/var/www/kanda", "../../etc/passwd").is_err());
        assert!(sanitize_remote_path("relative/root", "index.php").is_err());
    }

    #[test]
    fn test_gitlab_diff_builder() {
        let old = "line1\n$u = User::find($id);\nline3\n";
        let new = "line1\n$u = User::where('id', $id)->where('owner_id', auth()->id())->firstOrFail();\nline3\n";
        let (unified, lines) = build_diff("app/UserController.php", old, new);
        assert!(unified.contains("-$u = User::find($id);"));
        assert!(unified.contains("+$u = User::where('id', $id)"));
        assert!(lines.iter().any(|l| l.kind == "delete"));
        assert!(lines.iter().any(|l| l.kind == "insert"));
    }
}
