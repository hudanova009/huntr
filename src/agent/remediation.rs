use crate::db::{Database, FindingPatchRecord, LocalCodeTarget, SshTargetRecord};
use crate::llm::{ChatMessage, ChatRole, LlmPool, ToolDefinition};
use crate::localfs;
use crate::ssh;
use std::path::Path;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

const REMEDIATION_PROMPT: &str = r#"You are HAVEN's Senior Security Code Remediation Engineer.
A confirmed vulnerability was discovered on the target application. You have READ-ONLY SSH/SFTP access to the dev server's source code inside `app_root_path`.

Your mission (complete in 2-5 turns):
1. Use `remote_search_code` to locate the exact route, controller, handler, or template file responsible for the vulnerable endpoint.
2. Use `remote_read_file` to inspect the vulnerable file carefully.
3. Call `propose_code_patch` ONCE with:
   - `file_path`: exact relative path inside `app_root_path` (e.g. `app/Http/Controllers/UserController.php`)
   - `root_cause`: clear explanation (in Bahasa Indonesia) of why the code is vulnerable and how your fix closes it
   - `search_block`: exact verbatim snippet from the file to replace (must match character-for-character, 2-30 lines)
   - `replace_block`: secure drop-in replacement code following the framework's idioms (parameterized queries, ownership/role checks, output escaping, strict MIME/ext validation, etc.)

Never invent files or line content you did not read with `remote_read_file`."#;

/// Where HAVEN reads and patches code for a finding: a remote dev server over
/// SSH, or a local project folder. Local is preferred when both are set.
pub enum CodeSource {
    Ssh(SshTargetRecord),
    Local(LocalCodeTarget),
}

/// Resolve the code source for a task: local folder first, then SSH, else error.
pub fn resolve_code_source(db: &Database, exploration_id: i64) -> Result<CodeSource> {
    let website_id = db.website_id_of_task(exploration_id)?;
    if let Some(local) = db.get_website_local_code(website_id)? {
        return Ok(CodeSource::Local(local));
    }
    if let Some(ssh_cfg) = db.get_website_ssh(website_id)? {
        return Ok(CodeSource::Ssh(ssh_cfg));
    }
    Err(anyhow!(
        "Sumber kode website ini belum diatur. Isi folder lokal atau SSH di tab Sumber Kode."
    ))
}

impl CodeSource {
    pub fn root_label(&self) -> String {
        match self {
            CodeSource::Ssh(s) => s.app_root_path.clone(),
            CodeSource::Local(l) => l.app_root_path.clone(),
        }
    }

    /// Short machine kind for the UI badge: "local" or "ssh".
    pub fn kind(&self) -> &'static str {
        match self {
            CodeSource::Local(_) => "local",
            CodeSource::Ssh(_) => "ssh",
        }
    }

    pub async fn search(&self, query: &str) -> Result<String> {
        match self {
            CodeSource::Ssh(s) => ssh::search_code(s, query).await,
            CodeSource::Local(l) => localfs::search_code(Path::new(&l.app_root_path), query),
        }
    }

    pub async fn read(&self, rel_path: &str) -> Result<String> {
        match self {
            CodeSource::Ssh(s) => ssh::read_file(s, rel_path).await,
            CodeSource::Local(l) => localfs::read_file(Path::new(&l.app_root_path), rel_path),
        }
    }

    pub async fn apply(&self, rel_path: &str, patched: &str, finding_id: i64) -> Result<String> {
        match self {
            CodeSource::Ssh(s) => ssh::apply_patch_with_backup(s, rel_path, patched, finding_id).await,
            CodeSource::Local(l) => localfs::apply_patch_with_backup(
                Path::new(&l.app_root_path),
                rel_path,
                patched,
                finding_id,
                l.auto_git_branch,
            ),
        }
    }

    pub async fn rollback(&self, rel_path: &str, backup_rel: &str) -> Result<()> {
        match self {
            CodeSource::Ssh(s) => ssh::rollback_patch(s, rel_path, backup_rel).await,
            CodeSource::Local(l) => {
                localfs::rollback_patch(Path::new(&l.app_root_path), rel_path, backup_rel)
            }
        }
    }
}

pub async fn generate_patch_for_finding(
    db: &Database,
    llm: &LlmPool,
    finding_id: i64,
) -> Result<FindingPatchRecord> {
    let finding = db
        .get_finding(finding_id)?
        .ok_or_else(|| anyhow!("finding #{} not found", finding_id))?;
    let source = resolve_code_source(db, finding.exploration_id)?;

    let tools = vec![
        ToolDefinition {
            name: "remote_search_code".into(),
            description: "Search the code source for this task (local project folder OR remote SSH dev server), read-only, confined to the configured root.".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "remote_read_file".into(),
            description: "Read a source file by path relative to the configured code root (local folder or SSH).".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "file_path": { "type": "string" } },
                "required": ["file_path"]
            }),
        },
        ToolDefinition {
            name: "propose_code_patch".into(),
            description: "Submit a verified red/green code fix patch for programmer review.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "root_cause": { "type": "string" },
                    "search_block": { "type": "string" },
                    "replace_block": { "type": "string" }
                },
                "required": ["file_path", "root_cause", "search_block", "replace_block"]
            }),
        },
    ];

    let user_prompt = format!(
        "Finding #{}: [{}] {}\nClass: {}\nSummary: {}\nPoC:\n{}\nRemediation hint: {}\n\nLocate the vulnerable file inside the code root `{}` and call `propose_code_patch`.",
        finding.id,
        finding.severity,
        finding.name,
        finding.vuln_class,
        finding.summary,
        finding.poc,
        finding.remediation,
        source.root_label()
    );

    let mut messages = vec![ChatMessage {
        role: ChatRole::User,
        content: user_prompt,
        tool_calls: vec![],
        tool_call_id: None,
        tool_name: None,
    }];

    for _turn in 0..7 {
        let resp = llm
            .complete(
                Some(finding.exploration_id),
                "remediation",
                REMEDIATION_PROMPT,
                &messages,
                &tools,
                false,
            )
            .await?;

        if resp.tool_calls.is_empty() {
            break;
        }

        messages.push(ChatMessage {
            role: ChatRole::Assistant,
            content: resp.text,
            tool_calls: resp.tool_calls.clone(),
            tool_call_id: None,
            tool_name: None,
        });

        for tc in resp.tool_calls {
            let output = match tc.name.as_str() {
                "remote_search_code" => {
                    let q = tc.arguments.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    match source.search(q).await {
                        Ok(s) => s,
                        Err(e) => format!("Code search error: {}", e),
                    }
                }
                "remote_read_file" => {
                    let p = tc
                        .arguments
                        .get("file_path")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    match source.read(p).await {
                        Ok(content) => content.chars().take(10_000).collect(),
                        Err(e) => format!("File read error: {}", e),
                    }
                }
                "propose_code_patch" => {
                    match build_and_store_patch(db, &source, finding.id, finding.exploration_id, &tc.arguments).await {
                        Ok(patch) => return Ok(patch),
                        Err(e) => format!("Patch validation error (fix and retry): {}", e),
                    }
                }
                other => format!("unknown tool {}", other),
            };

            messages.push(ChatMessage {
                role: ChatRole::Tool,
                content: output,
                tool_calls: vec![],
                tool_call_id: Some(tc.id),
                tool_name: Some(tc.name),
            });
        }
    }

    Err(anyhow!(
        "Agen AI belum menghasilkan patch yang valid (sumber kode '{}' sudah terbaca). Biasanya karena model AI belum aktif/terbatas — cek Pengaturan → AI Engine, pastikan Profil Utama terpasang dan Tes Koneksi hijau, lalu coba lagi.",
        source.root_label()
    ))
}

async fn build_and_store_patch(
    db: &Database,
    source: &CodeSource,
    finding_id: i64,
    exploration_id: i64,
    args: &Value,
) -> Result<FindingPatchRecord> {
    let file_path = args
        .get("file_path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing file_path"))?
        .trim()
        .trim_start_matches("./")
        .to_string();
    let root_cause = args
        .get("root_cause")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let search_block = args
        .get("search_block")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing search_block"))?;
    let replace_block = args
        .get("replace_block")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing replace_block"))?;

    let original_code = source.read(&file_path).await?;
    if !original_code.contains(search_block) {
        return Err(anyhow!(
            "search_block not found verbatim in '{}'; read the file again and copy exact lines",
            file_path
        ));
    }
    let patched_code = original_code.replacen(search_block, replace_block, 1);
    let (unified_diff, _lines) = ssh::build_diff(&file_path, &original_code, &patched_code);

    db.create_finding_patch(
        finding_id,
        exploration_id,
        &file_path,
        &root_cause,
        &original_code,
        &patched_code,
        &unified_diff,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::SecretBox;

    #[test]
    fn resolve_prefers_local_then_ssh_then_errors() {
        let db = Database::open_in_memory(SecretBox::from_bytes([9u8; 32])).unwrap();
        let task = db
            .create_task(
                "App",
                "scope",
                "goal",
                &[("domain".into(), "example.com".into())],
                true,
                false,
                false,
            )
            .unwrap();
        let exp = task.id;
        assert!(resolve_code_source(&db, exp).is_err());
        db.upsert_website_ssh(task.website_id, "h", 22, "u", "password", "s", "/var/www/app", true)
            .unwrap();
        let ssh_src = resolve_code_source(&db, exp).unwrap();
        assert!(matches!(ssh_src, CodeSource::Ssh(_)));
        assert_eq!(ssh_src.kind(), "ssh");
        db.upsert_website_local_code(task.website_id, "D:/x", false).unwrap();
        let local_src = resolve_code_source(&db, exp).unwrap();
        assert!(matches!(local_src, CodeSource::Local(_)));
        assert_eq!(local_src.kind(), "local");
        assert_eq!(local_src.root_label(), "D:/x");
    }
}
