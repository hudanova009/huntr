use crate::agent::prompts::localized;
use crate::compare::earlier_matches;
use crate::db::{Database, FindingPatchRecord, FindingRecord, LocalCodeTarget, SshTargetRecord};
use crate::llm::{ChatMessage, ChatRole, LlmPool, LlmResponse, ToolDefinition};
use crate::localfs;
use crate::patching::{page_text, revert_block, validate_proposal, WriteOutcome};
use crate::ssh;
use crate::tr;
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::Path;
use tokio::sync::Mutex;

/// Characters of source code shown to the AI per read.
const PAGE_CHARS: usize = 10_000;
/// LLM turns allowed for one patch.
const MAX_STEPS: usize = 12;
/// From this many remaining turns on, the AI is told to stop reading and decide.
const DECIDE_STEPS: usize = 4;
/// Fixes of the same scan shown to the AI, and characters of each text in them.
const SHOWN_FIXES: usize = 12;
const SHOWN_FIX_CHARS: usize = 400;

pub(super) const REMEDIATION_PROMPT: &str = r#"You are HUNTR's Senior Security Code Remediation Engineer.
A confirmed vulnerability or functional bug was found in the target application. You have READ-ONLY access to its source code (a local folder or a server over SSH). All paths are relative to the code root.

Your mission:
1. Use `remote_search_code` to locate the exact route, controller, handler, or template responsible. Results look like `path:line:text`.
2. Use `remote_read_file` to read the code. Files are shown in pages of whole lines headed `[baris X–Y dari Z]`. Pass `start_line` to open the page around a line number from the search results, or to continue reading.
3. Before proposing, search for and read the definition of EVERY project function your replacement calls, including functions the old code already used and those in other files (database wrappers, escaping helpers, auth helpers). Never trust a name: a wrapper may ignore extra arguments, and an escaping helper may not escape. If a helper cannot do what your fix needs, do not rely on it; write a fix inside your block that works with the helper exactly as it is today (for example, validate or escape the value correctly right there).
4. Use only table columns, fields, functions and variables you have seen in the code; look up the schema before naming a column. Check that normal use by legitimate users still returns the same results after your change.
5. Call `propose_code_patch` ONCE with:
   - `file_path`: exact relative path (e.g. `app/Http/Controllers/UserController.php`)
   - `root_cause`: clear explanation of why the code is vulnerable and how your fix closes it. Claim only what the replacement really does
   - `search_block`: exact verbatim snippet to replace (2-30 lines, character-for-character, WITHOUT the page header). It must occur exactly once in the file, so include enough surrounding lines.
   - `replace_block`: secure drop-in replacement following the framework's idioms (parameterized queries, ownership/role checks, output escaping, strict MIME/ext validation, etc.). To delete code, keep a neighbouring line in both blocks.

When the task lists fixes that already exist and one of them, exactly as it is, also closes this finding, call `use_existing_fix` instead of proposing the same change again. Read the code first; the same file or the same kind of bug alone is not enough.

Never invent files or line content you did not read with `remote_read_file`. Do not answer with prose; always act through the tools."#;

/// Where HUNTR reads and patches code for a finding: a remote dev server over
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
    Err(anyhow!(tr!(
        "Sumber kode website ini belum diatur. Isi folder lokal atau SSH di Atur website.",
        "This website has no code source yet. Set a local folder or SSH in Website settings."
    )))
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

    /// Fails when the folder or server cannot be read.
    pub async fn check(&self) -> Result<()> {
        match self {
            CodeSource::Ssh(s) => ssh::list_root(s).await.map(|_| ()),
            CodeSource::Local(l) => localfs::validate_root(&l.app_root_path).map(|_| ()),
        }
        .map_err(|e| {
            let text = tr!("Kode aplikasi tidak bisa dibaca di {}: {}", "The application's code cannot be read at {}: {}", self.root_label(), e);
            e.context(text)
        })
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

    /// Replace one block in a project file on the scan's safety branch.
    async fn apply_block(&self, rel: &str, search: &str, replace: &str, scan_id: i64) -> Result<WriteOutcome> {
        let wanted = match self {
            CodeSource::Ssh(s) => s.auto_git_branch,
            CodeSource::Local(l) => l.auto_git_branch,
        };
        let branch = format!("huntr-fix/scan-{}", scan_id);
        self.write_block(rel, search, replace, wanted.then_some(branch.as_str())).await
    }

    /// Put the original block back, on whatever branch the operator is on.
    async fn revert_block(&self, rel: &str, search: &str, replace: &str) -> Result<WriteOutcome> {
        self.write_block(rel, replace, search, None).await
    }

    async fn write_block(&self, rel: &str, from: &str, to: &str, branch: Option<&str>) -> Result<WriteOutcome> {
        match self {
            CodeSource::Ssh(s) => ssh::write_block(s, rel, from, to, branch).await,
            CodeSource::Local(l) => localfs::write_block(Path::new(&l.app_root_path), rel, from, to, branch),
        }
    }
}

/// The one LLM call the patch loop needs; lets tests script the replies.
#[async_trait]
trait PatchLlm: Send + Sync {
    async fn next(&self, system: &str, messages: &[ChatMessage], tools: &[ToolDefinition]) -> Result<LlmResponse>;
}

struct PoolLlm<'a> {
    pool: &'a LlmPool,
    exploration_id: i64,
}

#[async_trait]
impl PatchLlm for PoolLlm<'_> {
    async fn next(&self, system: &str, messages: &[ChatMessage], tools: &[ToolDefinition]) -> Result<LlmResponse> {
        self.pool
            .complete(
                Some(self.exploration_id),
                "remediation",
                system,
                messages,
                tools,
                false,
            )
            .await
    }
}

/// Store a proposal for a finding. With `offer_existing` the AI may answer with a
/// fix this scan already has.
pub async fn generate_patch_for_finding(
    db: &Database,
    llm: &LlmPool,
    finding_id: i64,
    offer_existing: bool,
) -> Result<FindingPatchRecord> {
    let finding = db
        .get_finding(finding_id)?
        .ok_or_else(|| anyhow!(tr!("Temuan #{} tidak ditemukan.", "Finding #{} not found.", finding_id)))?;
    let source = resolve_code_source(db, finding.exploration_id)?;
    let llm = PoolLlm { pool: llm, exploration_id: finding.exploration_id };
    run_patch_loop(db, &llm, &source, &finding, offer_existing).await
}

fn patch_tools() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "remote_search_code".into(),
            description: "Search the source code for a literal text (read-only). Returns `path:line:text` matches.".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "remote_read_file".into(),
            description: "Read one page of a source file, starting at `start_line` (default 1).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "start_line": { "type": "integer", "minimum": 1 }
                },
                "required": ["file_path"]
            }),
        },
        ToolDefinition {
            name: "propose_code_patch".into(),
            description: "Submit a red/green code fix for programmer review. `search_block` must occur exactly once in the file.".into(),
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
    ]
}

fn use_existing_fix_tool() -> ToolDefinition {
    ToolDefinition {
        name: "use_existing_fix".into(),
        description: "Use a fix from the list of existing fixes for this finding too, because it closes the same cause.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "patch_id": { "type": "integer" },
                "reason": { "type": "string", "description": "Why that fix also closes this finding, for the programmer who reviews it" }
            },
            "required": ["patch_id", "reason"]
        }),
    }
}

/// The fixes this scan already has, as the AI sees them.
fn existing_fixes(db: &Database, exploration_id: i64) -> Result<String> {
    let short = |s: &str| {
        let cut: String = s.chars().take(SHOWN_FIX_CHARS).collect();
        if cut.len() < s.len() { cut + "…" } else { cut }
    };
    Ok(db
        .list_open_patches(exploration_id, SHOWN_FIXES)?
        .iter()
        .map(|p| {
            let state = if p.status == "proposed" { "waiting for the programmer" } else { "already in the code" };
            format!(
                "\n\npatch_id={} ({}) in `{}`\nCause: {}\nReplaces:\n{}\nWith:\n{}",
                p.id, state, p.file_path, short(&p.root_cause), short(&p.search_block), short(&p.replace_block)
            )
        })
        .collect())
}

fn message(role: ChatRole, content: String) -> ChatMessage {
    ChatMessage { role, content, tool_calls: vec![], tool_call_id: None, tool_name: None }
}

async fn run_patch_loop(
    db: &Database,
    llm: &dyn PatchLlm,
    source: &CodeSource,
    finding: &FindingRecord,
    offer_existing: bool,
) -> Result<FindingPatchRecord> {
    let mut tools = patch_tools();
    let mut existing = String::new();
    if offer_existing {
        existing = existing_fixes(db, finding.exploration_id)?;
    }
    if !existing.is_empty() {
        tools.push(use_existing_fix_tool());
        existing.insert_str(0, "\n\nFixes that already exist for this application:");
    }
    let mut messages = vec![message(
        ChatRole::User,
        format!(
            "Finding #{}: [{}] {}\nClass: {}\nSummary: {}\nPoC:\n{}\nRemediation hint: {}\n\nLocate the responsible file inside the code root `{}` and call `propose_code_patch`.{}",
            finding.id,
            finding.severity,
            finding.name,
            finding.vuln_class,
            finding.summary,
            finding.poc,
            finding.remediation,
            source.root_label(),
            existing
        ),
    )];
    let mut nudged = false;
    let mut last_rejection: Option<String> = None;

    for step in 1..=MAX_STEPS {
        let resp = llm
            .next(&localized(REMEDIATION_PROMPT), &messages, &tools)
            .await
            .map_err(|e| {
                let text = tr!("Perbaikan belum dibuat karena layanan AI gagal menjawab: {}", "No fix yet because the AI service failed to answer: {}", e);
                e.context(text)
            })?;

        if resp.tool_calls.is_empty() {
            // Near the end the AI is invited to explain why no safe fix exists.
            if nudged || step > MAX_STEPS - DECIDE_STEPS {
                let said: String = resp.text.trim().chars().take(300).collect();
                return Err(anyhow!(tr!(
                    "Perbaikan belum dibuat: AI berhenti tanpa mengusulkan perbaikan. Jawaban terakhirnya: \"{}\"",
                    "No fix yet: the AI stopped without proposing one. Its last answer: \"{}\"",
                    said
                )));
            }
            nudged = true;
            messages.push(message(ChatRole::Assistant, resp.text));
            messages.push(message(
                ChatRole::User,
                "Do not answer in prose. Keep using the tools, and finish by calling `propose_code_patch`.".into(),
            ));
            continue;
        }

        messages.push(ChatMessage {
            role: ChatRole::Assistant,
            content: resp.text,
            tool_calls: resp.tool_calls.clone(),
            tool_call_id: None,
            tool_name: None,
        });

        for tc in resp.tool_calls {
            tracing::info!(
                "Patch temuan #{} langkah {}/{}: {} {}",
                finding.id,
                step,
                MAX_STEPS,
                tc.name,
                tc.arguments.to_string().chars().take(160).collect::<String>()
            );
            let arg = |k: &str| tc.arguments.get(k).and_then(|v| v.as_str()).unwrap_or("");
            let output = match tc.name.as_str() {
                "remote_search_code" => match source.search(arg("query")).await {
                    Ok(s) => s,
                    Err(e) => format!("Code search error: {}", e),
                },
                "remote_read_file" => {
                    let start = tc.arguments.get("start_line").and_then(json_number).unwrap_or(1);
                    match source
                        .read(arg("file_path"))
                        .await
                        .and_then(|content| page_text(&content, start, PAGE_CHARS))
                    {
                        Ok(page) => page,
                        Err(e) => format!("File read error: {}", e),
                    }
                }
                "propose_code_patch" => {
                    match build_and_store_patch(db, source, finding.id, finding.exploration_id, &tc.arguments).await {
                        Ok(patch) => return Ok(patch),
                        Err(e) => {
                            last_rejection = Some(e.to_string());
                            format!("Patch ditolak, perbaiki lalu usulkan lagi: {}", e)
                        }
                    }
                }
                "use_existing_fix" if offer_existing => {
                    let id = tc.arguments.get("patch_id").and_then(json_number).unwrap_or(0) as i64;
                    if db.link_patch(id, finding.id)? {
                        db.set_fix_note(finding.id, &arg("reason").chars().take(500).collect::<String>())?;
                        return load_linked(db, id);
                    }
                    format!("Fix {} cannot be used: it is not an open fix of this scan. Use one from the list, or call `propose_code_patch`.", id)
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

        let left = MAX_STEPS - step;
        if (1..=DECIDE_STEPS).contains(&left) {
            messages.push(message(
                ChatRole::User,
                format!(
                    "You have {} steps left. Do not re-read what you have already seen. Call `propose_code_patch` now with the fix that works with the helpers as they are. If no safe single-block fix exists, explain why in one sentence instead.",
                    left
                ),
            ));
        }
    }

    Err(match last_rejection {
        Some(why) => anyhow!(tr!(
            "Perbaikan belum dibuat: batas langkah ({}) habis dan usulan terakhir AI ditolak karena {}",
            "No fix yet: the step limit ({}) was reached and the AI's last proposal was rejected because {}",
            MAX_STEPS,
            why
        )),
        None => anyhow!(tr!(
            "Perbaikan belum dibuat: batas langkah ({}) habis sebelum AI mengusulkan perbaikan",
            "No fix yet: the step limit ({}) was reached before the AI proposed one",
            MAX_STEPS
        )),
    })
}

/// Use what earlier scans already did about this finding, newest first. False when
/// the AI has to look for a fix. What the owner declined or undid is not offered again.
pub(super) async fn reuse_earlier_fix(db: &Database, source: &CodeSource, finding: &FindingRecord) -> Result<bool> {
    let mut declined = Vec::new();
    for old in earlier_matches(db, finding)? {
        for p in db.list_finding_patches(old.id)? {
            let change = (p.file_path.clone(), p.search_block.clone(), p.replace_block.clone());
            if matches!(p.status.as_str(), "rejected" | "rolled_back") {
                declined.push(change);
                continue;
            }
            if p.stale || (p.status == "proposed" && declined.contains(&change)) {
                continue;
            }
            let Ok(code) = source.read(&p.file_path).await else { continue };
            match p.status.as_str() {
                "applied" | "verified_fixed" if revert_block(&code, &p.search_block, &p.replace_block).is_ok() => {
                    db.set_fix_note(finding.id, "restart")?;
                    return Ok(true);
                }
                "proposed" if validate_proposal(&code, &p.search_block, &p.replace_block).is_ok() => {
                    copy_proposal(db, source, finding, &p).await?;
                    return Ok(true);
                }
                _ => {}
            }
        }
    }
    Ok(false)
}

/// Only fixes of the newest scan can be confirmed, so an undecided one moves there.
async fn copy_proposal(db: &Database, source: &CodeSource, finding: &FindingRecord, old: &FindingPatchRecord) -> Result<()> {
    let same = |p: &FindingPatchRecord| p.file_path == old.file_path && p.search_block == old.search_block && p.replace_block == old.replace_block;
    if let Some(copy) = db.list_open_patches(finding.exploration_id, 1000)?.into_iter().find(same) {
        db.link_patch(copy.id, finding.id)?;
        return Ok(());
    }
    let args = json!({
        "file_path": old.file_path, "root_cause": old.root_cause, "search_block": old.search_block, "replace_block": old.replace_block
    });
    build_and_store_patch(db, source, finding.id, finding.exploration_id, &args).await?;
    Ok(())
}

fn load_linked(db: &Database, patch_id: i64) -> Result<FindingPatchRecord> {
    db.get_finding_patch(patch_id)?
        .ok_or_else(|| anyhow!(tr!("Perbaikan #{} tidak ditemukan.", "Fix #{} not found.", patch_id)))
}

/// Models send numbers as numbers or as strings.
fn json_number(v: &Value) -> Option<usize> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .map(|n| n as usize)
}

async fn build_and_store_patch(
    db: &Database,
    source: &CodeSource,
    finding_id: i64,
    exploration_id: i64,
    args: &Value,
) -> Result<FindingPatchRecord> {
    let field = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!(tr!("argumen '{}' tidak ada", "argument '{}' is missing", k)))
    };
    let file_path = field("file_path")?.trim().trim_start_matches("./").to_string();
    let root_cause = field("root_cause").unwrap_or("");
    let search_block = field("search_block")?;
    let replace_block = field("replace_block")?;

    let original_code = source.read(&file_path).await?;
    if original_code.contains('\u{FFFD}') {
        return Err(anyhow!(tr!("{} bukan teks UTF-8, jadi tidak bisa diperbaiki otomatis", "{} is not UTF-8 text, so it cannot be fixed automatically", file_path)));
    }
    let patched_code = validate_proposal(&original_code, search_block, replace_block)
        .map_err(|e| anyhow!("{} ({})", e, file_path))?;
    let (unified_diff, _lines) = ssh::build_diff(&file_path, &original_code, &patched_code);

    db.create_finding_patch(
        finding_id,
        exploration_id,
        &file_path,
        root_cause,
        &original_code,
        &patched_code,
        &unified_diff,
        search_block,
        replace_block,
    )
}

// -----------------------------------------------------------------------------
// Programmer decisions. Only these functions change project files.
// -----------------------------------------------------------------------------

#[derive(Debug)]
pub enum PatchActionError {
    NotFound,
    /// The action does not fit the patch status or the current file content.
    Conflict(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for PatchActionError {
    fn from(e: anyhow::Error) -> Self {
        PatchActionError::Other(e)
    }
}

type PatchResult = std::result::Result<FindingPatchRecord, PatchActionError>;

fn load_patch(db: &Database, id: i64) -> PatchResult {
    db.get_finding_patch(id)?.ok_or(PatchActionError::NotFound)
}

fn require_status(p: &FindingPatchRecord, allowed: &[&str], action: String) -> std::result::Result<(), PatchActionError> {
    if allowed.contains(&p.status.as_str()) {
        return Ok(());
    }
    let state = match p.status.as_str() {
        "proposed" => tr!("belum diterapkan", "has not been applied"),
        "applied" => tr!("sudah diterapkan", "is already applied"),
        "verified_fixed" => tr!("sudah diterapkan dan terbukti", "is already applied and proven"),
        "rejected" => tr!("sudah ditolak", "was rejected"),
        "rolled_back" => tr!("sudah dibatalkan", "was undone"),
        other => other.to_string(),
    };
    Err(PatchActionError::Conflict(tr!(
        "Perbaikan #{} {}, jadi tidak bisa {}.",
        "Fix #{} {}, so it cannot be {}.",
        p.id,
        state,
        action
    )))
}

/// Find waiting proposals for a changed file that no longer fit it and queue their
/// findings for a new one. Returns the queued findings.
async fn mark_stale_proposals(db: &Database, source: &CodeSource, rel_path: &str, exploration_id: i64) -> Result<Vec<i64>> {
    let name = |path: &str| path.replace('\\', "/").to_lowercase();
    let mut waiting = db.list_waiting_proposals(exploration_id)?;
    waiting.retain(|p| name(&p.file_path) == name(rel_path));
    if waiting.is_empty() {
        return Ok(Vec::new());
    }
    let code = source.read(rel_path).await?;
    let mut queued = Vec::new();
    for p in waiting {
        if validate_proposal(&code, &p.search_block, &p.replace_block).is_err() {
            queued.extend(db.set_proposal_aside(&p)?);
        }
    }
    Ok(queued)
}

/// The confirmed change is already written, so a failure here must not hide that:
/// a proposal that does not fit is refused when it is confirmed anyway.
async fn check_other_proposals(db: &Database, source: &CodeSource, changed: &FindingPatchRecord, exploration_id: i64) {
    if let Err(e) = mark_stale_proposals(db, source, &changed.file_path, exploration_id).await {
        tracing::warn!("Usulan lain untuk {} tidak bisa diperiksa: {}", changed.file_path, e);
    }
}

pub fn old_scan_text() -> String {
    tr!(
        "Perbaikan ini milik scan lama, jadi hanya bisa dibatalkan. Buka scan terbaru untuk perbaikan yang berlaku.",
        "This fix belongs to an old scan, so it can only be undone. Open the newest scan for the current fixes."
    )
}

/// Write a confirmed patch into the project, keeping every other change in the file.
pub async fn apply_patch(db: &Database, lock: &Mutex<()>, id: i64) -> PatchResult {
    let _one_at_a_time = lock.lock().await;
    let p = load_patch(db, id)?;
    require_status(&p, &["proposed", "rolled_back"], tr!("diterapkan", "applied"))?;
    if db.has_newer_scan(p.exploration_id)? {
        return Err(PatchActionError::Conflict(old_scan_text()));
    }
    if p.stale {
        return Err(PatchActionError::Conflict(tr!(
            "Usulan ini tidak cocok lagi karena perbaikan lain sudah mengubah kode yang sama. File tidak disentuh; tunggu usulan barunya atau siapkan ulang.",
            "This proposal no longer fits because another fix changed the same code. The file was not touched; wait for the new proposal or prepare it again."
        )));
    }
    let source = resolve_code_source(db, p.exploration_id)?;
    match source
        .apply_block(&p.file_path, &p.search_block, &p.replace_block, p.exploration_id)
        .await?
    {
        WriteOutcome::Written { backup_rel } => {
            db.update_patch_status(id, "applied", Some(&backup_rel), None)?;
            check_other_proposals(db, &source, &p, p.exploration_id).await;
            load_patch(db, id)
        }
        WriteOutcome::Conflict(why) => Err(PatchActionError::Conflict(tr!(
            "File {} sudah berubah sejak perbaikan diusulkan ({}). File tidak disentuh; silakan siapkan ulang perbaikan ini.",
            "File {} has changed since the fix was proposed ({}). The file was not touched; please prepare the fix again.",
            p.file_path, why
        ))),
    }
}

/// Take back one applied patch, keeping every other change in the file.
pub async fn undo_patch(db: &Database, lock: &Mutex<()>, id: i64) -> PatchResult {
    let _one_at_a_time = lock.lock().await;
    let p = load_patch(db, id)?;
    require_status(&p, &["applied", "verified_fixed"], tr!("dibatalkan", "undone"))?;
    let source = resolve_code_source(db, p.exploration_id)?;
    match source
        .revert_block(&p.file_path, &p.search_block, &p.replace_block)
        .await?
    {
        WriteOutcome::Written { .. } => {
            db.update_patch_status(id, "rolled_back", None, Some(&tr!("Perbaikan dibatalkan", "Fix undone")))?;
            db.reopen_findings_of(id)?;
            // The newest scan may have counted on a fix of an older one.
            let newest = db.newest_scan(db.website_id_of_task(p.exploration_id)?)?.unwrap_or(p.exploration_id);
            db.recheck_fixes_in_code(newest)?;
            check_other_proposals(db, &source, &p, newest).await;
            load_patch(db, id)
        }
        WriteOutcome::Conflict(why) => Err(PatchActionError::Conflict(tr!(
            "Bagian ini sudah diubah lagi setelah perbaikan diterapkan ({}). File tidak disentuh; batalkan manual dengan melihat {}.",
            "This part was changed again after the fix was applied ({}). The file was not touched; undo it by hand using {}.",
            why, p.backup_path
        ))),
    }
}

/// Decline a proposal. The finding itself stays open.
pub async fn reject_patch(db: &Database, lock: &Mutex<()>, id: i64) -> PatchResult {
    let _one_at_a_time = lock.lock().await;
    let p = load_patch(db, id)?;
    require_status(&p, &["proposed"], tr!("ditolak", "rejected"))?;
    db.update_patch_status(id, "rejected", None, None)?;
    load_patch(db, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::SecretBox;
    use crate::i18n::{set_current, Lang};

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

    // ---- helpers -----------------------------------------------------------
    struct Fixture {
        db: Database,
        dir: tempfile::TempDir,
        scan: i64,
        finding: i64,
    }

    fn fixture(file: &str) -> Fixture {
        let db = Database::open_in_memory(SecretBox::from_bytes([9u8; 32])).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("server.js"), file).unwrap();
        let site = db.create_website("App", "http://a.id", &[]).unwrap();
        db.upsert_website_local_code(site.id, &dir.path().to_string_lossy(), false).unwrap();
        let scan = db
            .create_website_scan(site.id, "S", "", "g", "custom", true, false, false)
            .unwrap()
            .id;
        let finding = db
            .create_finding(scan, None, "SQLi", "sqli", "High", "high", "executed-live", "s", "p", "", "")
            .unwrap()
            .id;
        Fixture { db, dir, scan, finding }
    }

    impl Fixture {
        fn text(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("server.js")).unwrap()
        }
        async fn propose(&self, search: &str, replace: &str) -> FindingPatchRecord {
            let source = resolve_code_source(&self.db, self.scan).unwrap();
            let args = json!({"file_path": "server.js", "root_cause": "r", "search_block": search, "replace_block": replace});
            build_and_store_patch(&self.db, &source, self.finding, self.scan, &args).await.unwrap()
        }
        fn status(&self, id: i64) -> String {
            self.db.get_finding_patch(id).unwrap().unwrap().status
        }
    }

    fn conflict_text<T: std::fmt::Debug>(r: std::result::Result<T, PatchActionError>) -> String {
        match r {
            Err(PatchActionError::Conflict(m)) => m,
            other => panic!("harus konflik, dapat {:?}", other),
        }
    }

    // ---- confirm / reject / undo -------------------------------------------
    #[tokio::test]
    async fn confirming_two_patches_in_one_file_keeps_both() {
        let f = fixture("a = 1\nb = 2\nc = 3\n");
        let lock = tokio::sync::Mutex::new(());
        let p1 = f.propose("a = 1", "a = 10").await;
        let p2 = f.propose("c = 3", "c = 30").await;
        let applied = apply_patch(&f.db, &lock, p1.id).await.unwrap();
        assert_eq!(applied.status, "applied");
        assert_eq!(applied.backup_path, "server.js.huntr.bak");
        apply_patch(&f.db, &lock, p2.id).await.unwrap();
        assert_eq!(f.text(), "a = 10\nb = 2\nc = 30\n");

        assert_eq!(undo_patch(&f.db, &lock, p1.id).await.unwrap().status, "rolled_back");
        assert_eq!(f.text(), "a = 1\nb = 2\nc = 30\n");
        apply_patch(&f.db, &lock, p1.id).await.unwrap();
        assert_eq!(f.text(), "a = 10\nb = 2\nc = 30\n");
    }

    #[tokio::test]
    async fn hand_edited_file_yields_conflict_and_stays_proposed() {
        let f = fixture("a = 1\n");
        let lock = tokio::sync::Mutex::new(());
        let p = f.propose("a = 1", "a = 10").await;
        std::fs::write(f.dir.path().join("server.js"), "a = 7\n").unwrap();
        assert!(conflict_text(apply_patch(&f.db, &lock, p.id).await).contains("siapkan ulang"));
        assert_eq!(f.status(p.id), "proposed");
        assert_eq!(f.text(), "a = 7\n");
    }

    #[tokio::test]
    async fn status_rules_are_enforced() {
        let f = fixture("a = 1\n");
        let lock = tokio::sync::Mutex::new(());
        let p = f.propose("a = 1", "a = 10").await;
        conflict_text(undo_patch(&f.db, &lock, p.id).await);
        assert_eq!(reject_patch(&f.db, &lock, p.id).await.unwrap().status, "rejected");
        conflict_text(apply_patch(&f.db, &lock, p.id).await);
        assert_eq!(f.text(), "a = 1\n");
        assert_eq!(f.db.get_finding(f.finding).unwrap().unwrap().status, "open");
        assert!(matches!(apply_patch(&f.db, &lock, 999).await, Err(PatchActionError::NotFound)));

        let q = f.propose("a = 1", "a = 11").await;
        apply_patch(&f.db, &lock, q.id).await.unwrap();
        conflict_text(apply_patch(&f.db, &lock, q.id).await);
        conflict_text(reject_patch(&f.db, &lock, q.id).await);
    }

    #[tokio::test]
    async fn undoing_a_proven_fix_reopens_its_findings() {
        let f = fixture("a = 1\n");
        let lock = tokio::sync::Mutex::new(());
        let patch = f.propose("a = 1", "a = 10").await;
        let second = f.another().id;
        f.db.link_patch(patch.id, second).unwrap();
        apply_patch(&f.db, &lock, patch.id).await.unwrap();
        f.db.begin_retest(patch.id).unwrap();
        assert!(f.db.finish_retest(patch.id, "closed", "proven").unwrap());
        let statuses = || [f.finding, second].map(|id| f.db.get_finding(id).unwrap().unwrap().status);
        assert_eq!(statuses(), ["fixed", "fixed"]);
        f.db.begin_retest(patch.id).unwrap();
        let undone = undo_patch(&f.db, &lock, patch.id).await.unwrap();
        assert_eq!((undone.status.as_str(), undone.retest_state.as_str()), ("rolled_back", ""));
        assert_eq!(statuses(), ["open", "open"]);
        assert!(!f.db.finish_retest(patch.id, "closed", "late").unwrap(), "a late answer is dropped");
        assert_eq!(f.status(patch.id), "rolled_back");
        let again = apply_patch(&f.db, &lock, patch.id).await.unwrap();
        assert_eq!((again.retest_state.as_str(), again.retest_result.as_str()), ("", ""), "old results do not count");
    }

    /// A retest can prove the fix while it is being undone, so its status does not decide.
    #[tokio::test]
    async fn undoing_always_reopens() {
        let f = fixture("a = 1\n");
        let lock = tokio::sync::Mutex::new(());
        let patch = f.propose("a = 1", "a = 10").await;
        apply_patch(&f.db, &lock, patch.id).await.unwrap();
        f.db.update_finding_status(f.finding, "fixed", None).unwrap();
        undo_patch(&f.db, &lock, patch.id).await.unwrap();
        assert_eq!(f.db.get_finding(f.finding).unwrap().unwrap().status, "open");
    }

    // ---- AI loop -----------------------------------------------------------
    struct ScriptedLlm {
        replies: std::sync::Mutex<std::collections::VecDeque<Result<LlmResponse>>>,
        seen: std::sync::Mutex<Vec<String>>,
        system: std::sync::Mutex<String>,
    }

    impl ScriptedLlm {
        fn new(replies: Vec<Result<LlmResponse>>) -> Self {
            Self { replies: std::sync::Mutex::new(replies.into()), seen: Default::default(), system: Default::default() }
        }
        fn seen(&self) -> String {
            self.seen.lock().unwrap().join("\n---\n")
        }
    }

    #[async_trait::async_trait]
    impl PatchLlm for ScriptedLlm {
        async fn next(&self, system: &str, messages: &[ChatMessage], _tools: &[ToolDefinition]) -> Result<LlmResponse> {
            *self.system.lock().unwrap() = system.to_string();
            self.seen.lock().unwrap().push(messages.last().unwrap().content.clone());
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(call("remote_search_code", json!({"query": "x"})).unwrap()))
        }
    }

    fn call(name: &str, arguments: Value) -> Result<LlmResponse> {
        Ok(LlmResponse {
            tool_calls: vec![crate::llm::ToolCall { id: "1".into(), name: name.into(), arguments, extra_content: None }],
            ..Default::default()
        })
    }

    fn say(text: &str) -> Result<LlmResponse> {
        Ok(LlmResponse { text: text.into(), ..Default::default() })
    }

    async fn run(f: &Fixture, llm: &ScriptedLlm) -> Result<FindingPatchRecord> {
        let source = resolve_code_source(&f.db, f.scan).unwrap();
        let finding = f.db.get_finding(f.finding).unwrap().unwrap();
        run_patch_loop(&f.db, llm, &source, &finding, true).await
    }

    impl Fixture {
        /// Another finding of the same scan.
        fn another(&self) -> FindingRecord {
            self.db.create_finding(self.scan, None, "SQLi 2", "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap()
        }
        fn fixes(&self, finding: i64) -> Vec<(i64, String, Vec<i64>)> {
            self.db.list_finding_patches(finding).unwrap().into_iter().map(|p| (p.id, p.status, p.shared_with)).collect()
        }
    }

    // ---- proposals that no longer fit --------------------------------------
    #[tokio::test]
    async fn untouched_proposals_stay() {
        let f = fixture("a = 1\nb = 2\nc = 3\n");
        let lock = tokio::sync::Mutex::new(());
        let first = f.propose("a = 1\nb = 2", "a = 10\nb = 2").await;
        let same_lines = f.propose("b = 2\nc = 3", "b = 20\nc = 3").await;
        let other_lines = f.propose("c = 3", "c = 4").await;
        let rejected = f.propose("a = 1", "a = 11").await;
        reject_patch(&f.db, &lock, rejected.id).await.unwrap();
        let stale = |id: i64| f.db.get_finding_patch(id).unwrap().unwrap().stale;
        apply_patch(&f.db, &lock, first.id).await.unwrap();
        assert!([same_lines.id, other_lines.id, rejected.id].into_iter().all(|id| !stale(id)), "all still fit");

        apply_patch(&f.db, &lock, other_lines.id).await.unwrap();
        assert!(stale(same_lines.id));
        assert!(!stale(rejected.id), "only proposals that wait are checked");
    }

    #[tokio::test]
    async fn stale_proposal_cannot_be_confirmed() {
        let f = fixture("a = 1\nb = 2\n");
        let lock = tokio::sync::Mutex::new(());
        let first = f.propose("a = 1", "a = 10").await;
        let second = f.propose("a = 1\nb = 2", "a = 1\nb = 20").await;
        let other_finding = f.another().id;
        assert!(f.db.link_patch(second.id, other_finding).unwrap());
        f.db.enqueue_fix(f.finding).unwrap();
        apply_patch(&f.db, &lock, first.id).await.unwrap();
        // The code fits again, but the finding is already waiting for a new proposal.
        undo_patch(&f.db, &lock, first.id).await.unwrap();
        assert!(conflict_text(apply_patch(&f.db, &lock, second.id).await).contains("perbaikan lain"));
        assert_eq!((f.text().as_str(), f.status(second.id).as_str()), ("a = 1\nb = 2\n", "proposed"));
        assert!(!f.db.link_patch(second.id, other_finding).unwrap(), "nor offered to other findings");
        assert!(f.db.list_open_patches(f.scan, 9).unwrap().is_empty());
        // It can still be declined.
        reject_patch(&f.db, &lock, second.id).await.unwrap();
    }

    #[tokio::test]
    async fn every_finding_of_a_stale_proposal_is_queued() {
        let f = fixture("a = 1\nb = 2\n");
        let lock = tokio::sync::Mutex::new(());
        let (second, third, covered) = (f.another().id, f.another().id, f.another().id);
        let first = f.propose("a = 1", "a = 10").await;
        let make = |finding: i64| {
            f.db.create_finding_patch(finding, f.scan, "server.js", "r", "", "", "", "a = 1\nb = 2", "a = 1\nb = 20").unwrap().id
        };
        let shared = make(second);
        make(covered);
        assert!(f.db.link_patch(shared, third).unwrap());
        assert!(f.db.link_patch(first.id, covered).unwrap());
        apply_patch(&f.db, &lock, first.id).await.unwrap();
        let queued: Vec<i64> = f.db.list_fix_jobs(f.scan).unwrap().iter().map(|j| j.finding_id).collect();
        assert_eq!(queued, [second, third], "the applied fix already covers the others");
    }

    // ---- one fix for several findings --------------------------------------
    #[tokio::test]
    async fn same_cause_links_to_the_existing_fix() {
        let f = fixture("a = 1\nb = 2\n");
        let patch = f.propose("a = 1", "a = 10").await;
        let second = f.another();
        let source = resolve_code_source(&f.db, f.scan).unwrap();
        let llm = ScriptedLlm::new(vec![call("use_existing_fix", json!({"patch_id": patch.id, "reason": "same query"}))]);
        assert_eq!(run_patch_loop(&f.db, &llm, &source, &second, true).await.unwrap().id, patch.id);
        for part in [format!("patch_id={}", patch.id), "server.js".into(), "a = 10".into()] {
            assert!(llm.seen().contains(&part), "the AI is told about the fix: {part}");
        }
        assert_eq!(f.fixes(f.finding), [(patch.id, "proposed".into(), vec![second.id])]);
        assert_eq!(f.fixes(second.id), [(patch.id, "proposed".into(), vec![f.finding])]);

        // The owner asked for another fix: the existing ones are not offered.
        let llm = ScriptedLlm::new(vec![
            call("use_existing_fix", json!({"patch_id": patch.id, "reason": "same"})),
            call("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 11"})),
        ]);
        let other = run_patch_loop(&f.db, &llm, &source, &second, false).await.unwrap();
        assert!(!llm.seen().contains("patch_id="));
        assert_ne!(other.id, patch.id);
        assert_eq!(f.fixes(second.id).len(), 2);
    }

    #[tokio::test]
    async fn only_open_fixes_of_the_same_scan_can_be_linked() {
        let f = fixture("a = 1\nb = 2\n");
        let lock = tokio::sync::Mutex::new(());
        let rejected = f.propose("a = 1", "a = 10").await;
        reject_patch(&f.db, &lock, rejected.id).await.unwrap();
        let site = f.db.website_id_of_task(f.scan).unwrap();
        let old_scan = f.db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let old_finding = f.db.create_finding(old_scan, None, "x", "", "Low", "high", "executed-live", "s", "p", "", "").unwrap().id;
        let old = f.db.create_finding_patch(old_finding, old_scan, "server.js", "r", "", "", "", "a = 1", "a = 2").unwrap();
        let second = f.another();
        let source = resolve_code_source(&f.db, f.scan).unwrap();
        let use_fix = |id: i64| call("use_existing_fix", json!({"patch_id": id, "reason": "same"}));
        let llm = ScriptedLlm::new(vec![
            use_fix(rejected.id),
            use_fix(old.id),
            use_fix(999),
            call("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "b = 2", "replace_block": "b = 20"})),
        ]);
        let patch = run_patch_loop(&f.db, &llm, &source, &second, true).await.unwrap();
        assert_eq!(patch.finding_id, second.id);
        assert_eq!(llm.seen().matches("cannot be used").count(), 3, "{}", llm.seen());
        assert!(!llm.seen().contains("patch_id="));
        assert_eq!(f.fixes(f.finding).len(), 1);
        assert_eq!(f.db.list_finding_patches(old_finding).unwrap()[0].shared_with, Vec::<i64>::new());
    }

    #[tokio::test]
    async fn confirming_counts_for_every_linked_finding() {
        let f = fixture("a = 1\n");
        let lock = tokio::sync::Mutex::new(());
        let patch = f.propose("a = 1", "a = 10").await;
        let second = f.another();
        f.db.link_patch(patch.id, second.id).unwrap();
        f.db.link_patch(patch.id, second.id).unwrap(); // twice is the same
        let states = || [f.fixes(f.finding)[0].1.clone(), f.fixes(second.id)[0].1.clone()];
        apply_patch(&f.db, &lock, patch.id).await.unwrap();
        assert_eq!((f.text().as_str(), states()), ("a = 10\n", ["applied".to_string(), "applied".to_string()]));
        assert_eq!(f.db.count_applied_patches(f.scan).unwrap(), 1, "one change in the code");
        undo_patch(&f.db, &lock, patch.id).await.unwrap();
        assert_eq!((f.text().as_str(), states()), ("a = 1\n", ["rolled_back".to_string(), "rolled_back".to_string()]));
    }

    #[tokio::test]
    async fn finds_code_past_ten_thousand_chars() {
        let filler: String = (0..300).map(|n| format!("// baris pengisi nomor {n} {}\n", "-".repeat(20))).collect();
        let vulnerable = "const rows = db.all(`LIKE '%${q}%'`);";
        let file = format!("{filler}{vulnerable}\n{filler}");
        assert!(file.find(vulnerable).unwrap() > 10_000);
        let f = fixture(&file);
        let llm = ScriptedLlm::new(vec![
            call("remote_search_code", json!({"query": "LIKE"})),
            call("remote_read_file", json!({"file_path": "server.js", "start_line": 295})),
            call("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r",
                "search_block": vulnerable, "replace_block": "const rows = db.all('LIKE ?', q);"})),
        ]);
        let patch = run(&f, &llm).await.unwrap();
        assert_eq!(patch.search_block, vulnerable);
        assert_eq!(patch.status, "proposed");
        let seen = llm.seen();
        assert!(seen.contains("server.js:301:"), "hasil pencarian harus memuat nomor baris");
        assert!(seen.contains("[baris 295–") && seen.matches(vulnerable).count() >= 2);
        assert_eq!(f.text(), file, "usulan tidak boleh mengubah file");
    }

    #[tokio::test]
    async fn bad_proposal_gets_reason_and_retry() {
        let f = fixture("x = 1\nx = 1\ny = 2\n");
        let propose = |s: &str, r: &str| {
            call("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": s, "replace_block": r}))
        };
        let llm = ScriptedLlm::new(vec![propose("x = 1", "x = 3"), propose("x = 1\ny = 2", "x = 3\ny = 2")]);
        run(&f, &llm).await.unwrap();
        assert!(llm.seen().contains("muncul 2 kali"));
    }

    #[tokio::test]
    async fn failure_names_the_real_cause() {
        let f = fixture("a\n");
        let cases = [
            (vec![say("tidak ketemu"), say("kode tidak ada di repo ini")], "kode tidak ada di repo ini"),
            (vec![Err(anyhow!("HTTP 429 terlalu sering"))], "429"),
            (vec![], "batas langkah"),
        ];
        for (script, expected) in cases {
            let e = run(&f, &ScriptedLlm::new(script)).await.unwrap_err().to_string();
            assert!(e.contains(expected), "{e}");
            assert!(!e.contains("AI Engine"), "{e}");
        }
        assert!(f.db.list_finding_patches(f.finding).unwrap().is_empty());
    }

    #[tokio::test]
    async fn wandering_ai_is_told_to_decide_before_steps_run_out() {
        let f = fixture("a = 1\n");
        let llm = ScriptedLlm::new(vec![]);
        run(&f, &llm).await.unwrap_err();
        let seen = llm.seen.lock().unwrap();
        assert_eq!(seen.len(), MAX_STEPS);
        assert!(!seen[MAX_STEPS - 5].contains("steps left"));
        assert!(seen[MAX_STEPS - 4].contains("4 steps left"));
        assert!(seen[MAX_STEPS - 1].contains("1 steps left"));
    }

    #[tokio::test]
    async fn one_text_reply_is_nudged_not_fatal() {
        let f = fixture("a = 1\n");
        let llm = ScriptedLlm::new(vec![
            say("Saya sudah menemukan masalahnya."),
            call("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 2"})),
        ]);
        run(&f, &llm).await.unwrap();
        assert!(llm.seen().contains("propose_code_patch"));
    }

    #[tokio::test]
    async fn undo_never_switches_the_branch() {
        let f = fixture("a = 1\n");
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").current_dir(f.dir.path()).args(args).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q", "-b", "utama"]);
        git(&["config", "user.email", "t@t.local"]);
        git(&["config", "user.name", "t"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "init"]);
        let site = f.db.website_id_of_task(f.scan).unwrap();
        f.db.upsert_website_local_code(site, &f.dir.path().to_string_lossy(), true).unwrap();
        let lock = tokio::sync::Mutex::new(());
        let p = f.propose("a = 1", "a = 2").await;
        apply_patch(&f.db, &lock, p.id).await.unwrap();
        let branch = format!("huntr-fix/scan-{}", f.scan);
        assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"]), branch);
        git(&["commit", "-qam", "perbaikan"]);
        git(&["checkout", "-q", "utama"]);
        git(&["merge", "-q", &branch]);
        git(&["branch", "-q", "-D", &branch]);

        undo_patch(&f.db, &lock, p.id).await.unwrap();
        assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"]), "utama");
        assert_eq!(f.text().replace("\r\n", "\n"), "a = 1\n");
    }

    #[tokio::test]
    async fn late_explanation_is_the_reported_reason() {
        let f = fixture("a = 1\n");
        let mut replies: Vec<_> = (0..MAX_STEPS - DECIDE_STEPS)
            .map(|_| call("remote_search_code", json!({"query": "x"})))
            .collect();
        replies.push(say("Perbaikan ini harus mengubah dua file sekaligus."));
        let e = run(&f, &ScriptedLlm::new(replies)).await.unwrap_err().to_string();
        assert!(e.contains("mengubah dua file"), "{e}");
    }

    #[tokio::test]
    async fn non_utf8_file_is_refused_at_proposal_time() {
        let f = fixture("");
        std::fs::write(f.dir.path().join("server.js"), [b"a = 1 // caf".as_slice(), &[0xE9], b"\n"].concat()).unwrap();
        let source = resolve_code_source(&f.db, f.scan).unwrap();
        let args = json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 2"});
        let e = build_and_store_patch(&f.db, &source, f.finding, f.scan, &args).await.unwrap_err();
        assert!(e.to_string().contains("UTF-8"), "{e}");
        assert!(f.db.list_finding_patches(f.finding).unwrap().is_empty());
    }

    #[tokio::test]
    async fn explanation_and_errors_follow_the_language() {
        let f = fixture("a = 1\n");
        let source = resolve_code_source(&f.db, f.scan).unwrap();
        let finding = f.db.get_finding(f.finding).unwrap().unwrap();
        for (lang, wanted, error) in [(Lang::Id, "in Bahasa Indonesia", "belum dibuat"), (Lang::En, "in English", "No fix yet")] {
            set_current(lang);
            let llm = ScriptedLlm::new(vec![Err(anyhow!("HTTP 429"))]);
            let e = run_patch_loop(&f.db, &llm, &source, &finding, true).await.unwrap_err().to_string();
            assert!(e.contains(error), "{e}");
            let system = llm.system.lock().unwrap().clone();
            assert!(system.contains(wanted) && system.contains("root cause"), "{lang:?}");
        }
    }
}
