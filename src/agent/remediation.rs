use crate::db::{Database, FindingPatchRecord};
use crate::llm::{ChatMessage, ChatRole, LlmPool, ToolDefinition};
use crate::ssh;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

const REMEDIATION_PROMPT: &str = r#"You are AptiScan's Senior Security Code Remediation Engineer.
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

pub async fn generate_patch_for_finding(
    db: &Database,
    llm: &LlmPool,
    finding_id: i64,
) -> Result<FindingPatchRecord> {
    let finding = db
        .get_finding(finding_id)?
        .ok_or_else(|| anyhow!("finding #{} not found", finding_id))?;
    let ssh_cfg = db
        .get_ssh_target(finding.exploration_id)?
        .ok_or_else(|| {
            anyhow!(
                "Dev Server SSH belum dikonfigurasi untuk Task #{}. Atur SSH di tab 'Dev Server SSH' pada halaman Scans terlebih dahulu.",
                finding.exploration_id
            )
        })?;

    let tools = vec![
        ToolDefinition {
            name: "remote_search_code".into(),
            description: "Search source code inside app_root_path on the remote dev server (read-only grep).".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "remote_read_file".into(),
            description: "Read a source file relative to app_root_path on the remote dev server via SFTP.".into(),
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
        "Finding #{}: [{}] {}\nClass: {}\nSummary: {}\nPoC:\n{}\nRemediation hint: {}\n\nLocate the vulnerable file inside `{}` on the dev server and call `propose_code_patch`.",
        finding.id,
        finding.severity,
        finding.name,
        finding.vuln_class,
        finding.summary,
        finding.poc,
        finding.remediation,
        ssh_cfg.app_root_path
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
                    match ssh::search_code(&ssh_cfg, q).await {
                        Ok(s) => s,
                        Err(e) => format!("SSH search error: {}", e),
                    }
                }
                "remote_read_file" => {
                    let p = tc
                        .arguments
                        .get("file_path")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    match ssh::read_file(&ssh_cfg, p).await {
                        Ok(content) => content.chars().take(10_000).collect(),
                        Err(e) => format!("SFTP read error: {}", e),
                    }
                }
                "propose_code_patch" => {
                    match build_and_store_patch(db, &ssh_cfg, finding.id, finding.exploration_id, &tc.arguments).await {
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
        "Remediation agent selesai tanpa menghasilkan patch yang valid — pastikan SSH dan app_root_path benar."
    ))
}

async fn build_and_store_patch(
    db: &Database,
    ssh_cfg: &crate::db::SshTargetRecord,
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

    let original_code = ssh::read_file(ssh_cfg, &file_path).await?;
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
