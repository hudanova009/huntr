use crate::db::SshTargetRecord;
use crate::patching::{apply_block, backup_name, WriteOutcome};
use crate::tr;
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
        return Err(anyhow!(tr!("Folder aplikasi di server harus jalur lengkap, misalnya /var/www/app.", "The application folder on the server must be a full path, for example /var/www/app.")));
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
        return Err(anyhow!(tr!("Jalur file tidak valid.", "Invalid file path.")));
    }
    for seg in clean_rel.split('/') {
        if seg == ".." || seg == "." || seg.is_empty() {
            return Err(anyhow!(tr!(
                "Bagian jalur '{}' tidak diizinkan karena bisa keluar dari folder aplikasi.",
                "Path segment '{}' is not allowed because it could leave the application folder.",
                seg
            )));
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
    .map_err(|_| anyhow!(tr!("Server SSH {}:{} terlalu lama menjawab.", "The SSH server {}:{} took too long to answer.", cfg.host, cfg.port)))??;

    let authed = if cfg.auth_type == "private_key" {
        let key_pair = russh_keys::decode_secret_key(&cfg.secret, None)
            .map_err(|e| anyhow!(tr!("Kunci SSH tidak valid: {}", "Invalid SSH private key: {}", e)))?;
        handle
            .authenticate_publickey(&cfg.username, Arc::new(key_pair))
            .await?
    } else {
        handle
            .authenticate_password(&cfg.username, &cfg.secret)
            .await?
    };

    if !authed {
        return Err(anyhow!(tr!(
            "Login SSH {}@{}:{} ditolak. Periksa username dan sandi atau kunci.",
            "SSH login {}@{}:{} was refused. Check the username and the password or key.",
            cfg.username,
            cfg.host,
            cfg.port
        )));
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

async fn run_step(handle: &client::Handle<ClientHandler>, cmd: &str, what: &str) -> Result<()> {
    let (code, out) = exec_remote(handle, cmd).await?;
    if code != 0 {
        return Err(anyhow!(tr!("Gagal {} di server: {}", "Could not {} on the server: {}", what, out.trim())));
    }
    Ok(())
}

fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// First entries of `app_root_path` on the server; fails when it cannot be read.
pub async fn list_root(cfg: &SshTargetRecord) -> Result<Vec<String>> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let handle = connect(cfg).await?;
    let (code, out) = exec_remote(
        &handle,
        &format!(
            "test -d {} && ls -1 {} | head -n 25",
            shell_escape(&root),
            shell_escape(&root)
        ),
    )
    .await?;
    if code != 0 {
        return Err(anyhow!(tr!("SSH tersambung, tetapi folder '{}' tidak ada atau tidak bisa dibaca.", "SSH is connected, but folder '{}' does not exist or cannot be read.", root)));
    }
    Ok(out.lines().map(str::to_string).collect())
}

/// Test SSH connectivity and verify that `app_root_path` exists on the dev server.
pub async fn test_connection(cfg: &SshTargetRecord) -> Result<String> {
    let entries = list_root(cfg).await?;
    Ok(tr!("Tersambung ke {}@{}:{}. Isi folder:\n{}", "Connected to {}@{}:{}. Folder contents:\n{}", cfg.username, cfg.host, cfg.port, entries.join("\n")))
}

/// Search code strictly inside `app_root_path` using grep (read-only).
pub async fn search_code(cfg: &SshTargetRecord, query: &str) -> Result<String> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let q = query.trim();
    if q.is_empty() || q.len() > 120 {
        return Err(anyhow!(tr!("Kata pencarian harus 1 sampai 120 karakter.", "The search text must be 1 to 120 characters.")));
    }
    let handle = connect(cfg).await?;
    let cmd = format!(
        "cd {} && grep -rnI --exclude-dir=node_modules --exclude-dir=vendor --exclude-dir=.git --exclude-dir=storage --exclude-dir=dist --exclude='*.haven.bak' --exclude='*.haven.tmp' -F {} . | head -n 35",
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
        .with_context(|| tr!("Gagal membuka {}", "Could not open {}", abs))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).await?;
    if buf.len() > 256 * 1024 {
        return Err(anyhow!(tr!("File {} lebih besar dari 256 KB.", "File {} is larger than 256 KB.", rel_path)));
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

/// SFTP counterpart of [`crate::localfs::write_block`], with the same guarantees.
/// The new content is uploaded next to the file and then swapped in, so a lost
/// connection never leaves the project with a half-written file.
pub async fn write_block(
    cfg: &SshTargetRecord,
    rel_path: &str,
    from: &str,
    to: &str,
    branch: Option<&str>,
) -> Result<WriteOutcome> {
    let root = sanitize_remote_path(&cfg.app_root_path, "")?;
    let abs = sanitize_remote_path(&cfg.app_root_path, rel_path)?;
    let backup_rel = backup_name(rel_path);
    let backup_abs = sanitize_remote_path(&cfg.app_root_path, &backup_rel)?;

    let handle = connect(cfg).await?;
    let channel = handle.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    let sftp = SftpSession::new(channel.into_stream()).await?;

    let mut original = Vec::new();
    let mut file = sftp
        .open(&abs)
        .await
        .with_context(|| tr!("Gagal membuka {}", "Could not open {}", abs))?;
    file.read_to_end(&mut original).await?;
    drop(file);
    let current = std::str::from_utf8(&original)
        .map_err(|_| anyhow!(tr!("{} bukan teks UTF-8, jadi tidak bisa diperbaiki otomatis", "{} is not UTF-8 text, so it cannot be fixed automatically", rel_path)))?;
    let updated = match apply_block(current, from, to) {
        Ok(text) => text,
        Err(e) => return Ok(WriteOutcome::Conflict(e.to_string())),
    };

    // Create and enter the safety branch once; if it exists, respect the operator's branch.
    if let Some(branch) = branch {
        let b = shell_escape(branch);
        let reference = shell_escape(&format!("refs/heads/{}", branch));
        let _ = exec_remote(
            &handle,
            &format!(
                "cd {} && if [ -d .git ] && ! git rev-parse --verify --quiet {} >/dev/null; then git checkout -b {}; fi",
                shell_escape(&root),
                reference,
                b
            ),
        )
        .await;
    }

    let tmp_abs = format!("{}.haven.tmp", abs);
    let (file, bak, tmp) = (shell_escape(&abs), shell_escape(&backup_abs), shell_escape(&tmp_abs));
    // `cp -p` keeps the file's permissions on the copy that replaces it.
    run_step(
        &handle,
        &format!("if [ ! -e {bak} ]; then cp -p {file} {tmp} && mv -f {tmp} {bak}; fi && cp -p {file} {tmp}"),
        &tr!("menyiapkan salinan", "prepare a copy"),
    )
    .await?;
    let uploaded = async {
        let mut target = sftp.create(&tmp_abs).await?;
        target.write_all(updated.as_bytes()).await?;
        target.shutdown().await?;
        // Follow a symlink to the real file instead of replacing the link.
        run_step(
            &handle,
            &format!(
                "[ \"$(wc -c < {tmp})\" -eq {} ] && mv -f {tmp} \"$(readlink -f {file})\"",
                updated.len()
            ),
            &tr!("mengganti file", "replace the file"),
        )
        .await
    }
    .await;
    if let Err(e) = uploaded {
        let _ = exec_remote(&handle, &format!("rm -f {tmp}")).await;
        return Err(e);
    }
    Ok(WriteOutcome::Written { backup_rel })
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

    // ---- real SSH round trip against an in-process server --------------------
    // Commands run in the system `sh`, SFTP in the system `sftp-server`.
    use russh::server::{self, Auth, Msg, Session};
    use russh::{Channel, ChannelId, CryptoVec};
    use std::collections::HashMap;
    use std::process::Stdio;

    #[derive(Default)]
    struct ShellServer {
        channels: HashMap<ChannelId, Channel<Msg>>,
    }

    #[async_trait]
    impl server::Handler for ShellServer {
        type Error = russh::Error;

        async fn auth_password(&mut self, _user: &str, password: &str) -> std::result::Result<Auth, Self::Error> {
            Ok(if password == "uji" { Auth::Accept } else { Auth::Reject { proceed_with_methods: None } })
        }

        async fn channel_open_session(
            &mut self,
            channel: Channel<Msg>,
            _session: &mut Session,
        ) -> std::result::Result<bool, Self::Error> {
            self.channels.insert(channel.id(), channel);
            Ok(true)
        }

        async fn exec_request(
            &mut self,
            id: ChannelId,
            data: &[u8],
            session: &mut Session,
        ) -> std::result::Result<(), Self::Error> {
            let cmd = String::from_utf8_lossy(data).into_owned();
            let out = tokio::process::Command::new("sh").args(["-c", &cmd]).output().await?;
            session.channel_success(id)?;
            session.data(id, CryptoVec::from([out.stdout, out.stderr].concat()))?;
            session.exit_status_request(id, out.status.code().unwrap_or(255) as u32)?;
            session.eof(id)?;
            session.close(id)
        }

        async fn subsystem_request(
            &mut self,
            id: ChannelId,
            _name: &str,
            session: &mut Session,
        ) -> std::result::Result<(), Self::Error> {
            let channel = self.channels.remove(&id).unwrap();
            session.channel_success(id)?;
            let mut child = tokio::process::Command::new("sh")
                .args(["-c", "for s in /usr/lib/ssh/sftp-server /usr/lib/openssh/sftp-server; do [ -x $s ] && exec $s; done"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            let mut process = tokio::io::join(child.stdout.take().unwrap(), child.stdin.take().unwrap());
            tokio::spawn(async move {
                let mut stream = channel.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut stream, &mut process).await;
                drop(child);
            });
            Ok(())
        }
    }

    async fn serve(dir: &std::path::Path) -> SshTargetRecord {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port() as i32;
        let key = russh_keys::PrivateKey::random(&mut rand::rngs::OsRng, russh_keys::Algorithm::Ed25519).unwrap();
        let config = Arc::new(server::Config { keys: vec![key], ..Default::default() });
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(running) = server::run_stream(config, stream, ShellServer::default()).await {
                        let _ = running.await;
                    }
                });
            }
        });
        let root = std::process::Command::new("sh")
            .args(["-c", "cygpath -u \"$1\" 2>/dev/null || echo \"$1\"", "sh"])
            .arg(dir)
            .output()
            .unwrap();
        SshTargetRecord {
            website_id: 1,
            host: "127.0.0.1".into(),
            port,
            username: "uji".into(),
            auth_type: "password".into(),
            secret: "uji".into(),
            has_secret: true,
            app_root_path: String::from_utf8_lossy(&root.stdout).trim().into(),
            auto_git_branch: false,
            updated_at: String::new(),
        }
    }

    #[tokio::test]
    #[ignore = "butuh sh dan sftp-server di komputer ini"]
    async fn remote_write_replaces_the_file_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.js");
        std::fs::write(&file, "a\r\nb\r\nc\r\n").unwrap();
        // Writing in place would also change the second name of the same file.
        let old_content = dir.path().join("lama.js");
        std::fs::hard_link(&file, &old_content).unwrap();
        let cfg = serve(dir.path()).await;
        let text = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();

        assert!(list_root(&cfg).await.unwrap().contains(&"f.js".to_string()));
        assert!(search_code(&cfg, "b").await.unwrap().contains("f.js:2:"));
        let done = write_block(&cfg, "f.js", "a", "A", None).await.unwrap();
        assert_eq!(done, WriteOutcome::Written { backup_rel: "f.js.haven.bak".into() });
        write_block(&cfg, "f.js", "c", "C", None).await.unwrap();
        assert_eq!(text("f.js"), "A\r\nb\r\nC\r\n");
        assert_eq!(text("f.js.haven.bak"), "a\r\nb\r\nc\r\n");
        assert_eq!(text("lama.js"), "a\r\nb\r\nc\r\n", "file ditulis di tempat, bukan diganti utuh");

        assert!(matches!(write_block(&cfg, "f.js", "z", "Z", None).await.unwrap(), WriteOutcome::Conflict(_)));
        write_block(&cfg, "f.js", "A", "a", None).await.unwrap();
        assert_eq!(text("f.js"), "a\r\nb\r\nC\r\n");
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["f.js", "f.js.haven.bak", "lama.js"], "tidak boleh ada berkas sementara tersisa");
    }
}
