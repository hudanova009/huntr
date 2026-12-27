use crate::agent::engine::{Conflict, Engine};
use crate::agent::remediation::{
    apply_patch, generate_patch_for_finding, old_scan_text, reject_patch, resolve_code_source, undo_patch,
    PatchActionError,
};
use crate::agent::tools::run_identity_diff_for_task;
use crate::browser::BrowserClient;
use crate::config::AppConfig;
use crate::crypto::JwtSigner;
use crate::compare::{compare_with_previous, ScanComparison};
use crate::db::{Database, FindingRecord, NewAsset, TaskRecord};
use crate::egress::{EgressGovernor, NoiseProfile};
use crate::i18n::Lang;
use crate::llm::LlmPool;
use crate::oob::OobStore;
use crate::report::{render_csv, render_markdown};
use crate::security::intercept::Interceptor;
use crate::ssh;
use crate::tr;
use crate::traffic::TrafficManager;
use crate::wire::{run_race_http, send_raw_http, RaceHttpRequest, RawHttpRequest};
use anyhow::Result;
use axum::{
    extract::{Path as AxumPath, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, post, put},
    Json, Router,
};
use futures::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tower::ServiceExt;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

mod screenshots;
mod websites;

#[derive(Clone)]
pub struct AppState {
    pub cfg: AppConfig,
    pub db: Database,
    pub llm: LlmPool,
    pub engine: Engine,
    pub interceptor: Interceptor,
    pub traffic: TrafficManager,
    pub egress: EgressGovernor,
    pub oob: OobStore,
    pub browser: BrowserClient,
    pub jwt: JwtSigner,
    /// Confirmed patches are written to project files one at a time.
    pub patch_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Websites whose picture is being taken.
    pub screenshot_jobs: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<i64>>>,
    /// One-time secret proving a request is from another HUNTR.exe (takeover);
    /// authorizes `POST /api/exit` from a non-browser caller.
    pub takeover_nonce: std::sync::Arc<str>,
    /// Fired to shut the server down cleanly (page Exit button, or a takeover).
    pub shutdown: std::sync::Arc<tokio::sync::Notify>,
}

/// Angular's dev server, the only other origin allowed to use the API.
const DEV_ORIGINS: [&str; 2] = ["http://localhost:4200", "http://127.0.0.1:4200"];

/// Whether this is a change requested by a page from another site.
fn is_foreign_change(req: &Request) -> bool {
    let header = |name| req.headers().get(name).map(|v| v.to_str().unwrap_or("?"));
    let Some(origin) = header(header::ORIGIN) else {
        return false; // not sent by a page on another site
    };
    let own = origin
        .split_once("://")
        .is_some_and(|(_, authority)| header(header::HOST).is_some_and(|h| h.eq_ignore_ascii_case(authority)));
    !req.method().is_safe() && !own && !DEV_ORIGINS.contains(&origin)
}

/// Browsers let any web page send requests to this machine. Without this check a
/// scanned or malicious site could confirm patches on the operator's behalf.
async fn reject_foreign_origins(req: Request, next: Next) -> Response {
    if is_foreign_change(&req) {
        return ApiError {
            status: StatusCode::FORBIDDEN,
            message: tr!("Permintaan dari situs lain ditolak.", "Requests from other sites are refused."),
        }
        .into_response();
    }
    next.run(req).await
}

pub fn build_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/exit", post(exit_api))
        .route("/language", get(get_language).put(set_language))
        // Tasks & Dual Graph
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/{id}", get(get_task).put(update_task).delete(delete_task))
        .route("/tasks/{id}/start", post(start_task))
        .route("/tasks/{id}/pause", post(pause_task))
        .route("/tasks/{id}/finish", post(finish_task))
        .route("/tasks/{id}/flags", put(update_task_flags))
        .route("/tasks/{id}/graph", get(get_task_graph))
        .route("/tasks/{id}/static-leads", get(get_task_static_leads))
        .route("/tasks/{id}/activity", get(get_task_activity))
        .route("/tasks/{id}/hint", post(add_task_hint))
        .route("/tasks/{id}/report", get(get_task_report))
        // Assets
        .route("/assets", get(list_assets).post(upsert_asset))
        // Findings
        .route("/findings", get(list_findings))
        .route("/findings/{id}/status", put(update_finding_status))
        // Traffic & Evidence
        .route("/traffic", get(search_traffic))
        .route("/traffic/{id}", get(get_traffic_detail))
        .route("/traffic/{id}/replay", post(replay_traffic))
        // Intercept Rules & Human-in-the-Loop Approvals
        .route("/intercept/rules", get(list_intercept_rules).post(create_intercept_rule))
        .route("/intercept/pending", get(list_pending))
        .route("/intercept/pending/{id}/decide", post(decide_pending))
        // LLM Profiles
        .route("/llm/profiles", get(list_llm_profiles).post(upsert_llm_profile))
        .route(
            "/llm/profiles/{id}",
            put(update_llm_profile).delete(delete_llm_profile),
        )
        .route("/llm/profiles/{id}/test", post(test_llm_profile))
        .route("/llm/models", post(fetch_llm_models))
        // Egress Noise Governor
        .route("/egress/profile", get(get_egress_profile).put(set_egress_profile))
        // Wire Lab (Raw HTTP & Last-Byte Sync Race)
        .route("/wire/raw", post(exec_raw_http))
        .route("/wire/race", post(exec_race_http))
        // OOB Callbacks
        .route("/oob/allocate", post(oob_allocate))
        .route("/oob/poll/{task_id}", get(oob_poll))
        // Skills / Playbooks Manager
        .route("/skills", get(list_skills).post(upsert_skill))
        .route("/skills/{id}", put(update_skill).delete(delete_skill))
        // Task Credentials Vault & Identity Diff
        .route("/tasks/{id}/credentials", get(list_task_credentials).post(create_task_credential))
        .route("/credentials/{id}", delete(delete_task_credential))
        .route("/tasks/{id}/identity-diff", post(run_task_identity_diff))
        // Live Playwright Browser Agent
        .route("/tasks/{id}/browser/state", get(get_browser_state))
        .route("/tasks/{id}/browser/navigate", post(browser_navigate_api))
        .route("/tasks/{id}/browser/takeover", post(browser_takeover_api))
        .route("/tasks/{id}/browser/interact", post(browser_interact_api))
        .route("/tasks/{id}/browser/headed", post(browser_headed_api))
        // Remote Dev Server SSH & GitLab-Style Code Remediation Patches
        .route("/tasks/{id}/ssh", get(get_task_ssh).put(upsert_task_ssh).delete(delete_task_ssh))
        .route("/tasks/{id}/ssh/test", post(test_task_ssh))
        .route("/tasks/{id}/local-code", get(get_task_local_code).put(upsert_task_local_code).delete(delete_task_local_code))
        .route("/tasks/{id}/local-code/validate", post(validate_task_local_code))
        .route("/tasks/{id}/code-source", get(get_task_code_source))
        .route("/findings/{id}/patches", get(list_finding_patches))
        .route("/findings/{id}/fix", post(ask_for_fix))
        .route("/tasks/{id}/fixes/pause", post(pause_fixes))
        .route("/tasks/{id}/comparison", get(scan_comparison))
        .route("/tasks/{id}/fixes/resume", post(resume_fixes))
        .route("/findings/{id}/generate-patch", post(generate_finding_patch))
        .route("/patches/{id}/apply", post(apply_finding_patch))
        .route("/patches/{id}/reject", post(reject_finding_patch))
        .route("/patches/{id}/retest", post(retest_finding_patch))
        .route("/patches/{id}/rollback", post(rollback_finding_patch))
        .merge(websites::routes())
        .merge(screenshots::routes())
        // Live SSE Stream
        .route("/events", get(sse_events))
        .fallback(unknown_api);

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(DEV_ORIGINS.map(HeaderValue::from_static)))
        .allow_methods(Any)
        .allow_headers(Any);

    let mut router = Router::new()
        .nest("/api", api)
        // A second HUNTR.exe and buat-exe.bat look for a running HUNTR here.
        .route("/health", get(health))
        .with_state(state)
        .layer(middleware::from_fn(reject_foreign_origins))
        .layer(cors);

    if let Some(dir) = static_dir {
        if dir.exists() {
            let index = dir.join("index.html");
            tracing::info!("Serving Angular UI static bundle from {}", dir.display());
            router = router.fallback_service(ui_service(dir, index));
        }
    } else {
        // Packaged build with no disk UI: serve the Angular bundle embedded in
        // the exe. The default build falls through with no UI, exactly as today.
        #[cfg(feature = "packaged")]
        {
            tracing::info!("Serving Angular UI from bytes embedded in the exe");
            router = router.fallback_service(crate::pack::embedded_ui_router());
        }
    }

    router
}

async fn unknown_api() -> ApiError {
    ApiError::not_found(tr!("Alamat API tidak dikenal.", "Unknown API address."))
}

/// The Angular bundle. Page addresses such as /website/3/scan/5/temuan open the app;
/// a missing file (its name has a dot) stays 404, so an old page notices an update.
fn ui_service(dir: PathBuf, index: PathBuf) -> Router {
    let page = move |req: Request| {
        let index = index.clone();
        async move {
            let last = req.uri().path().rsplit('/').next().unwrap_or("");
            if last.contains('.') {
                return StatusCode::NOT_FOUND.into_response();
            }
            ServeFile::new(index).oneshot(req).await.into_response()
        }
    };
    let files = ServeDir::new(dir).fallback(axum::handler::HandlerWithoutStateExt::into_service(page));
    Router::new()
        .fallback_service(files)
        .layer(middleware::map_response(|mut res: Response| async move {
            let html = res.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
            if html {
                res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            }
            res
        }))
}

pub async fn serve(listener: TcpListener, state: AppState, static_dir: Option<PathBuf>) -> Result<()> {
    tracing::info!("HUNTR server listening on http://{}", listener.local_addr()?);
    let shutdown = state.shutdown.clone();
    let app = build_router(state, static_dir);
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { shutdown.notified().await })
        .await?;
    Ok(())
}

// -----------------------------------------------------------------------------
// Handlers
// -----------------------------------------------------------------------------
async fn health(State(st): State<AppState>) -> Json<Value> {
    let tasks = st.db.list_tasks().map(|v| v.len()).unwrap_or(0);
    let findings = st.db.list_findings(None).map(|v| v.len()).unwrap_or(0);
    let assets = st.db.list_assets(None, 5000).map(|v| v.len()).unwrap_or(0);
    let pending = st.db.list_pending_approvals(None, true).map(|v| v.len()).unwrap_or(0);
    Json(json!({
        "status": "ok",
        "name": "HUNTR",
        // Full build string (includes the commit) so another HUNTR.exe can tell a
        // newer build from the running one for takeover — two shipped builds share
        // the same Cargo version and differ only by commit (spec §8).
        "version": crate::pack::version_string(),
        "llm_configured": st.llm.has_configured_profile(),
        "noise_profile": st.egress.profile().name,
        "untrusted_boundary": st.cfg.untrusted_boundary,
        "oob_enabled": st.oob.is_enabled(),
        "counts": {
            "tasks": tasks,
            "findings": findings,
            "assets": assets,
            "pending_approvals": pending
        }
    }))
}

/// Ask the running HUNTR to shut down cleanly. Reaching this handler already
/// means the request passed `reject_foreign_origins`: a browser POST with a
/// foreign Origin was refused upstream, and only a same-origin page (own Origin)
/// or a non-browser caller (no Origin) gets here. A same-origin page is HUNTR's
/// own Exit button; a non-browser caller must present the one-time takeover nonce
/// (another HUNTR.exe), so a scan or a plain local client cannot stop HUNTR.
async fn exit_api(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let from_own_page = headers.contains_key(header::ORIGIN);
    let nonce_ok = headers
        .get("x-huntr-takeover")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == &*st.takeover_nonce);
    if !from_own_page && !nonce_ok {
        return ApiError {
            status: StatusCode::FORBIDDEN,
            message: tr!("Permintaan berhenti tidak sah.", "Unauthorized shutdown request."),
        }
        .into_response();
    }
    tracing::info!("Clean shutdown requested via /api/exit");
    st.shutdown.notify_one();
    StatusCode::ACCEPTED.into_response()
}

async fn get_language(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "language": st.db.language() }))
}

#[derive(Deserialize)]
struct LanguageReq {
    language: String,
}

/// Switch everything HUNTR writes from now on: messages, AI output, reports and playbooks.
async fn set_language(State(st): State<AppState>, Json(req): Json<LanguageReq>) -> Result<Json<Value>, ApiError> {
    let Some(lang) = Lang::parse(&req.language) else {
        return Err(ApiError {
            status: StatusCode::BAD_REQUEST,
            message: tr!("Bahasa '{}' tidak tersedia.", "Language '{}' is not available.", req.language),
        });
    };
    st.db.set_language(lang)?;
    st.db.sync_builtin_skills_auto(lang)?;
    Ok(Json(json!({ "language": lang })))
}

#[derive(Deserialize)]
struct CreateTaskReq {
    title: String,
    #[serde(default)]
    description: String,
    goal: String,
    #[serde(default)]
    scope: Vec<ScopeInput>,
    #[serde(default = "default_true")]
    target_gate: bool,
    #[serde(default)]
    turbo_mode: bool,
    #[serde(default)]
    llm_rotate: bool,
    #[serde(default = "default_true")]
    auto_start: bool,
}

#[derive(Deserialize)]
struct ScopeInput {
    kind: String,
    value: String,
}

fn default_true() -> bool {
    true
}

async fn list_tasks(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let tasks = st.db.list_tasks()?;
    let mut enriched = Vec::with_capacity(tasks.len());
    for t in tasks {
        let progress = st.db.compute_task_progress(t.id).ok();
        let mut obj = serde_json::to_value(&t).unwrap_or(json!({}));
        if let (Some(map), Some(prog)) = (obj.as_object_mut(), progress) {
            map.insert("progress".into(), serde_json::to_value(prog).unwrap_or(json!({})));
        }
        enriched.push(obj);
    }
    Ok(Json(json!({ "tasks": enriched })))
}

async fn create_task(
    State(st): State<AppState>,
    Json(req): Json<CreateTaskReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let pairs: Vec<(String, String)> = req
        .scope
        .into_iter()
        .map(|s| (s.kind, s.value))
        .collect();
    let task = st.db.create_task(
        &req.title,
        &req.description,
        &req.goal,
        &pairs,
        req.target_gate,
        req.turbo_mode,
        req.llm_rotate,
    )?;
    if req.auto_start {
        start_new_scan(&st, task.id)?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "task": task }))))
}

async fn get_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let task = load_task(&st, id)?;
    let scope = st.db.list_task_scope(id)?;
    let constraints = st.db.list_constraints(id)?;
    let coverage = st.db.coverage_summary(id)?;
    let progress = st.db.compute_task_progress(id)?;
    let credentials = st.db.list_credentials_for_task(id)?;
    let ssh_target = st.db.get_website_ssh(st.db.website_id_of_task(id)?)?;
    let verifications = st.db.list_finding_verifications(id)?;
    let (tokens, turns, cost_micros) = st.db.task_usage_totals(id)?;
    Ok(Json(json!({
        "task": task,
        "progress": progress,
        "scope": scope,
        "constraints": constraints,
        "coverage": coverage,
        "credentials": credentials,
        "ssh": ssh_target,
        "verifications": verifications,
        "usage": { "tokens": tokens, "turns": turns, "cost_micros": cost_micros }
    })))
}

#[derive(Deserialize)]
struct UpdateTaskReq {
    title: String,
    #[serde(default)]
    description: String,
    goal: String,
    #[serde(default)]
    scope: Option<Vec<ScopeInput>>,
    #[serde(default = "default_true")]
    target_gate: bool,
    #[serde(default)]
    turbo_mode: bool,
    #[serde(default)]
    llm_rotate: bool,
}

async fn update_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpdateTaskReq>,
) -> Result<Json<Value>, ApiError> {
    let pairs: Option<Vec<(String, String)>> = req
        .scope
        .map(|s| s.into_iter().map(|i| (i.kind, i.value)).collect());
    let task = st.db.update_task(
        id,
        &req.title,
        &req.description,
        &req.goal,
        pairs.as_deref(),
        req.target_gate,
        req.turbo_mode,
        req.llm_rotate,
    )?;
    Ok(Json(json!({ "task": task })))
}

async fn delete_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    st.engine.stop_task_for_delete(id);
    let deleted = st.db.delete_task(id)?;
    if !deleted {
        return Err(ApiError::not_found(tr!("Scan tidak ditemukan.", "Scan not found.")));
    }
    Ok(Json(json!({ "ok": true, "deleted_id": id })))
}

fn load_task(st: &AppState, id: i64) -> Result<TaskRecord, ApiError> {
    st.db
        .get_task(id)?
        .ok_or_else(|| ApiError::not_found(tr!("Scan tidak ditemukan.", "Scan not found.")))
}

/// Starts a scan that was just created. One that may not start leaves nothing behind.
fn start_new_scan(st: &AppState, id: i64) -> Result<(), ApiError> {
    st.engine.start_task(id).inspect_err(|_| {
        let _ = st.db.delete_task(id);
    })?;
    Ok(())
}

async fn start_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    load_task(&st, id)?;
    st.engine.start_task(id)?;
    Ok(Json(json!({ "ok": true, "status": "running" })))
}

async fn pause_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    load_task(&st, id)?;
    st.engine.pause_task(id)?;
    Ok(Json(json!({ "ok": true, "status": "paused" })))
}

async fn finish_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    load_task(&st, id)?;
    st.engine.finish_scan(id)?;
    Ok(Json(json!({ "task": load_task(&st, id)? })))
}

#[derive(Deserialize)]
struct UpdateFlagsReq {
    target_gate: Option<bool>,
    turbo_mode: Option<bool>,
    llm_rotate: Option<bool>,
}

async fn update_task_flags(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpdateFlagsReq>,
) -> Result<Json<Value>, ApiError> {
    st.db
        .update_task_flags(id, req.target_gate, req.turbo_mode, req.llm_rotate)?;
    let task = load_task(&st, id)?;
    Ok(Json(json!({ "task": task })))
}

async fn get_task_graph(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let nodes = st.db.list_nodes(id, None)?;
    let edges = st.db.list_edges(id)?;
    let overview = st.db.build_graph_overview(id)?;
    Ok(Json(json!({
        "nodes": nodes,
        "edges": edges,
        "overview": overview
    })))
}

/// Dugaan statis foxguard untuk sebuah scan: fakta peta + daftar dugaan +
/// ringkasan hitungan. Dipakai panel "Petunjuk statis".
async fn get_task_static_leads(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let lead_nodes = st.db.list_static_leads(id)?;
    let map = st
        .db
        .list_nodes(id, Some("fact"))?
        .into_iter()
        .find(|n| {
            n.payload.get("source").and_then(|v| v.as_str()) == Some("static_analysis")
                && n.payload.get("kind").and_then(|v| v.as_str()) != Some("lead")
        })
        .map(|n| n.payload);
    let total = lead_nodes.len();
    let terbukti = lead_nodes
        .iter()
        .filter(|n| n.payload.get("status").and_then(|v| v.as_str()) == Some("terbukti"))
        .count();
    let leads: Vec<Value> = lead_nodes
        .into_iter()
        .map(|n| {
            let p = &n.payload;
            json!({
                "id": n.id,
                "status": p.get("status"),
                "vuln_class": p.get("vuln_class"),
                "route": p.get("route"),
                "file": p.get("file"),
                "line": p.get("line"),
                "rule_id": p.get("rule_id"),
                "severity": p.get("severity"),
                "summary": p.get("summary"),
                "confirmed_by": p.get("confirmed_by"),
            })
        })
        .collect();
    Ok(Json(json!({
        "map": map,
        "leads": leads,
        "counts": { "total": total, "terbukti": terbukti, "belum_terbukti": total - terbukti }
    })))
}

async fn get_task_activity(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let items = st.db.list_activity(id, 200)?;
    let total = st.db.count_activity(id).unwrap_or(items.len() as i64);
    Ok(Json(json!({ "activity": items, "total": total })))
}

#[derive(Deserialize)]
struct HintReq {
    text: String,
}

async fn add_task_hint(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<HintReq>,
) -> Result<Json<Value>, ApiError> {
    let node = st.db.add_node(
        id,
        "hint",
        json!({ "text": req.text }),
        0,
        "active",
        Some("human"),
    )?;
    st.engine.wake_task(id);
    Ok(Json(json!({ "hint": node })))
}

#[derive(Deserialize)]
struct ReportQuery {
    format: Option<String>,
}

async fn get_task_report(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<ReportQuery>,
) -> Result<Response, ApiError> {
    let task = load_task(&st, id)?;
    let findings = st.db.list_findings(Some(id))?;
    let coverage = st.db.coverage_summary(id)?;
    let compared = compare_with_previous(&st.db, &task)?;
    match q.format.as_deref().unwrap_or("md") {
        "json" => Ok(Json(json!({
            "task": task,
            "findings": findings,
            "coverage": coverage,
            "comparison": compared
        }))
        .into_response()),
        "csv" => {
            let csv = render_csv(&findings, &compared);
            Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response())
        }
        _ => {
            let md = render_markdown(&task, &findings, &coverage, &compared);
            Ok(([(header::CONTENT_TYPE, "text/markdown; charset=utf-8")], md).into_response())
        }
    }
}

#[derive(Deserialize)]
struct AssetQuery {
    #[serde(rename = "type")]
    asset_type: Option<String>,
    limit: Option<usize>,
}

async fn list_assets(
    State(st): State<AppState>,
    Query(q): Query<AssetQuery>,
) -> Result<Json<Value>, ApiError> {
    let assets = st
        .db
        .list_assets(q.asset_type.as_deref(), q.limit.unwrap_or(200))?;
    Ok(Json(json!({ "assets": assets })))
}

async fn upsert_asset(
    State(st): State<AppState>,
    Json(req): Json<NewAsset>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let asset = st.db.upsert_asset(&req, None)?;
    Ok((StatusCode::CREATED, Json(json!({ "asset": asset }))))
}

#[derive(Deserialize)]
struct FindingQuery {
    task_id: Option<i64>,
}

async fn list_findings(
    State(st): State<AppState>,
    Query(q): Query<FindingQuery>,
) -> Result<Json<Value>, ApiError> {
    let findings = st.db.list_findings(q.task_id)?;
    let verifications = match q.task_id {
        Some(tid) => st.db.list_finding_verifications(tid)?,
        None => Vec::new(),
    };
    let fixes = match q.task_id {
        Some(tid) => st.db.list_fix_jobs(tid)?,
        None => Vec::new(),
    };
    let enriched: Vec<Value> = findings
        .iter()
        .map(|f| {
            let recs: Vec<Value> = verifications
                .iter()
                .filter(|v| v.finding_id == f.id)
                .map(|v| {
                    json!({
                        "outcome": v.outcome,
                        "role_label": v.role_label,
                        "notes": v.notes,
                        "evidence_url": v.evidence_url,
                        "created_at": v.created_at
                    })
                })
                .collect();
            let mut obj = serde_json::to_value(f).unwrap_or_else(|_| json!({}));
            if let Some(m) = obj.as_object_mut() {
                m.insert("verifications".into(), json!(recs));
                m.insert("fix".into(), json!(fixes.iter().find(|j| j.finding_id == f.id)));
            }
            obj
        })
        .collect();
    Ok(Json(json!({ "findings": enriched })))
}

#[derive(Deserialize)]
struct UpdateFindingStatusReq {
    status: String,
    verification_status: Option<String>,
}

async fn update_finding_status(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpdateFindingStatusReq>,
) -> Result<Json<Value>, ApiError> {
    st.db
        .update_finding_status(id, &req.status, req.verification_status.as_deref())?;
    let finding = load_finding(&st, id)?;
    st.engine.start_fixer(finding.exploration_id); // a reopened finding may still be queued
    Ok(Json(json!({ "finding": finding })))
}

fn load_finding(st: &AppState, id: i64) -> Result<FindingRecord, ApiError> {
    st.db
        .get_finding(id)?
        .ok_or_else(|| ApiError::not_found(tr!("Temuan tidak ditemukan.", "Finding not found.")))
}

async fn ask_for_fix(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let finding = load_finding(&st, id)?;
    refuse_old_scan(&st, finding.exploration_id)?;
    resolve_code_source(&st.db, finding.exploration_id).map_err(|e| ApiError { status: StatusCode::CONFLICT, message: e.to_string() })?;
    st.db.ask_for_fix(id)?;
    let queued = st.db.get_fix_job(id)?;
    st.engine.start_fixer(finding.exploration_id);
    Ok((StatusCode::ACCEPTED, Json(json!({ "fix": queued }))))
}

fn refuse_old_scan(st: &AppState, scan_id: i64) -> Result<(), ApiError> {
    if st.db.has_newer_scan(scan_id)? {
        return Err(ApiError { status: StatusCode::CONFLICT, message: old_scan_text() });
    }
    Ok(())
}

/// What is new, still there, or no longer seen since the previous scan of the same kind.
async fn scan_comparison(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<ScanComparison>, ApiError> {
    Ok(Json(compare_with_previous(&st.db, &load_task(&st, id)?)?))
}

async fn pause_fixes(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load_task(&st, id)?;
    st.engine.pause_fixes(id)?;
    Ok(Json(json!({ "task": load_task(&st, id)? })))
}

async fn resume_fixes(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load_task(&st, id)?;
    refuse_old_scan(&st, id)?;
    st.engine.resume_fixes(id)?;
    Ok(Json(json!({ "task": load_task(&st, id)? })))
}

/// Where the code of a website is, as far as it is set.
fn code_place(st: &AppState, website_id: i64) -> Result<impl PartialEq, ApiError> {
    let folder = st.db.get_website_local_code(website_id)?.map(|l| l.app_root_path);
    let server = st.db.get_website_ssh(website_id)?.map(|s| (s.host, s.port, s.username, s.auth_type, s.secret, s.app_root_path));
    Ok((folder, server))
}

/// After the code source was saved: the newest scan prepares the fixes it missed,
/// and tries the failed ones again when the source is now another one.
fn start_missing_fixes(st: &AppState, website_id: i64, moved: bool) -> Result<(), ApiError> {
    if let Some(scan) = st.db.newest_scan(website_id)? {
        if moved {
            st.db.requeue_failed_fixes(scan)?;
        }
        st.db.enqueue_missing_fixes(scan)?;
        st.engine.start_fixer(scan);
    }
    Ok(())
}

#[derive(Deserialize)]
struct TrafficQuery {
    task_id: Option<i64>,
    host: Option<String>,
    q: Option<String>,
    limit: Option<usize>,
}

async fn search_traffic(
    State(st): State<AppState>,
    Query(q): Query<TrafficQuery>,
) -> Result<Json<Value>, ApiError> {
    let items = st.db.search_traffic(
        q.task_id,
        q.host.as_deref(),
        q.q.as_deref(),
        q.limit.unwrap_or(100),
    )?;
    Ok(Json(json!({ "exchanges": items })))
}

async fn get_traffic_detail(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let ex = st
        .db
        .get_traffic_exchange(&id)?
        .ok_or_else(|| ApiError::not_found(tr!("Rekaman tidak ditemukan.", "Recording not found.")))?;
    let req_body = String::from_utf8_lossy(&st.traffic.read_blob(&ex.req_hash)?).to_string();
    let resp_body = String::from_utf8_lossy(&st.traffic.read_blob(&ex.resp_hash)?).to_string();
    Ok(Json(json!({
        "exchange": ex,
        "request_body": req_body,
        "response_body": resp_body
    })))
}

async fn replay_traffic(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let replayed = st.traffic.replay(&id).await?;
    Ok(Json(json!({ "replayed": replayed })))
}

async fn list_intercept_rules(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rules = st.db.list_intercept_rules()?;
    Ok(Json(json!({ "rules": rules })))
}

#[derive(Deserialize)]
struct CreateRuleReq {
    name: String,
    #[serde(default = "default_star")]
    tool_name: String,
    match_type: String,
    pattern: String,
    action: String,
    #[serde(default = "default_prio")]
    priority: i32,
}

fn default_star() -> String {
    "*".to_string()
}

fn default_prio() -> i32 {
    100
}

async fn create_intercept_rule(
    State(st): State<AppState>,
    Json(req): Json<CreateRuleReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let rule = st.db.create_intercept_rule(
        &req.name,
        &req.tool_name,
        &req.match_type,
        &req.pattern,
        &req.action,
        req.priority,
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "rule": rule }))))
}

#[derive(Deserialize)]
struct PendingQuery {
    task_id: Option<i64>,
    all: Option<bool>,
}

async fn list_pending(
    State(st): State<AppState>,
    Query(q): Query<PendingQuery>,
) -> Result<Json<Value>, ApiError> {
    let items = st.db.list_pending_approvals(q.task_id, !q.all.unwrap_or(false))?;
    Ok(Json(json!({ "pending": items })))
}

#[derive(Deserialize)]
struct DecideReq {
    approved: bool,
    note: Option<String>,
}

async fn decide_pending(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<DecideReq>,
) -> Result<Json<Value>, ApiError> {
    st.interceptor
        .decide(id, req.approved, "operator", req.note.as_deref())?;
    Ok(Json(json!({ "ok": true, "approved": req.approved })))
}

async fn list_llm_profiles(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let profiles = st.db.list_llm_profiles()?;
    Ok(Json(json!({ "profiles": profiles })))
}

#[derive(Deserialize)]
struct UpsertLlmReq {
    name: String,
    format: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    proxy: String,
    model: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    is_default: bool,
    #[serde(default = "default_cwk")]
    context_window_k: i32,
    #[serde(default = "default_mt")]
    max_tokens: i32,
}

fn default_cwk() -> i32 {
    200
}

fn default_mt() -> i32 {
    4096
}

async fn upsert_llm_profile(
    State(st): State<AppState>,
    Json(req): Json<UpsertLlmReq>,
) -> Result<Json<Value>, ApiError> {
    let profile = st.db.upsert_llm_profile(
        &req.name,
        &req.format,
        &req.base_url,
        &req.proxy,
        &req.model,
        &req.api_key,
        req.priority,
        req.is_default,
        req.context_window_k,
        req.max_tokens,
    ).map_err(websites::bad_request)?;
    Ok(Json(json!({ "profile": profile })))
}

async fn update_llm_profile(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpsertLlmReq>,
) -> Result<Json<Value>, ApiError> {
    let profile = st.db.update_llm_profile(
        id,
        &req.name,
        &req.format,
        &req.base_url,
        &req.proxy,
        &req.model,
        &req.api_key,
        req.priority,
        req.is_default,
        req.context_window_k,
        req.max_tokens,
    ).map_err(websites::bad_request)?;
    Ok(Json(json!({ "profile": profile })))
}

async fn delete_llm_profile(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_llm_profile(id)?;
    if !deleted {
        return Err(ApiError::not_found(tr!("Layanan AI tidak ditemukan.", "AI service not found.")));
    }
    Ok(Json(json!({ "ok": true, "deleted_id": id })))
}

async fn test_llm_profile(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let prof = st
        .db
        .list_llm_profiles()?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| ApiError::not_found(tr!("Layanan AI tidak ditemukan.", "AI service not found.")))?;
    let reply = st.llm.test_profile(&prof).await?;
    Ok(Json(json!({ "ok": true, "reply": reply })))
}

#[derive(Deserialize)]
struct FetchModelsReq {
    format: String,
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    profile_name: Option<String>,
}

async fn fetch_llm_models(
    State(st): State<AppState>,
    Json(req): Json<FetchModelsReq>,
) -> Result<Json<Value>, ApiError> {
    let mut api_key = req.api_key;
    if api_key.trim().is_empty() {
        if let Some(ref pname) = req.profile_name {
            if let Some(p) = st
                .db
                .list_llm_profiles()?
                .into_iter()
                .find(|p| p.name == *pname)
            {
                api_key = p.key_for(&req.format, &req.base_url).map_err(websites::bad_request)?;
            }
        }
    }
    let models = st
        .llm
        .fetch_remote_models(&req.format, &req.base_url, &api_key)
        .await?;
    Ok(Json(json!({ "models": models })))
}

async fn get_egress_profile(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "profile": st.egress.profile(),
        "stats": st.egress.stats()
    }))
}

#[derive(Deserialize)]
struct SetEgressReq {
    name: String,
    user_agent: Option<String>,
}

async fn set_egress_profile(
    State(st): State<AppState>,
    Json(req): Json<SetEgressReq>,
) -> Json<Value> {
    let prof = NoiseProfile::by_name(&req.name, req.user_agent);
    st.egress.set_profile(prof.clone());
    Json(json!({ "profile": prof }))
}

async fn exec_raw_http(
    State(st): State<AppState>,
    Json(req): Json<RawHttpRequest>,
) -> Result<Json<Value>, ApiError> {
    let res = send_raw_http(&req).await?;
    let ex = st.traffic.record_exchange(
        None,
        &req.method,
        &req.url,
        res.status_code as i32,
        "",
        &res.raw_request,
        &res.raw_response_head,
        req.body.as_bytes(),
        res.body.as_bytes(),
        res.duration_ms as i64,
    )?;
    Ok(Json(json!({ "traffic_id": ex.id, "result": res })))
}

async fn exec_race_http(Json(req): Json<RaceHttpRequest>) -> Result<Json<Value>, ApiError> {
    let res = run_race_http(&req).await?;
    Ok(Json(json!({ "result": res })))
}

#[derive(Deserialize)]
struct OobAllocReq {
    task_id: i64,
    label: Option<String>,
}

async fn oob_allocate(
    State(st): State<AppState>,
    Json(req): Json<OobAllocReq>,
) -> Result<Json<Value>, ApiError> {
    let probe = st
        .oob
        .allocate(req.task_id, None, req.label.as_deref().unwrap_or("probe"))?;
    Ok(Json(json!({ "probe": probe })))
}

async fn oob_poll(
    State(st): State<AppState>,
    AxumPath(task_id): AxumPath<i64>,
) -> Json<Value> {
    Json(json!({ "interactions": st.oob.poll_task(task_id, None) }))
}

// -----------------------------------------------------------------------------
// Skills / Playbooks Manager
// -----------------------------------------------------------------------------
async fn list_skills(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let skills = st.db.list_skills()?;
    Ok(Json(json!({ "skills": skills })))
}

#[derive(Deserialize)]
struct UpsertSkillReq {
    slug: String,
    name: String,
    #[serde(default = "default_skill_cat")]
    category: String,
    content: String,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_skill_cat() -> String {
    "Custom".to_string()
}

async fn upsert_skill(
    State(st): State<AppState>,
    Json(req): Json<UpsertSkillReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let skill = st
        .db
        .upsert_skill(&req.slug, &req.name, &req.category, &req.content, req.enabled)?;
    Ok((StatusCode::CREATED, Json(json!({ "skill": skill }))))
}

#[derive(Deserialize)]
struct UpdateSkillReq {
    name: String,
    #[serde(default = "default_skill_cat")]
    category: String,
    content: String,
    #[serde(default = "default_true")]
    enabled: bool,
}

async fn update_skill(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpdateSkillReq>,
) -> Result<Json<Value>, ApiError> {
    let skill = st
        .db
        .update_skill_by_id(id, &req.name, &req.category, &req.content, req.enabled)?;
    Ok(Json(json!({ "skill": skill })))
}

async fn delete_skill(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_skill(id)?;
    if !deleted {
        return Err(ApiError::not_found(tr!("Panduan tidak ditemukan.", "Playbook not found.")));
    }
    Ok(Json(json!({ "ok": true, "deleted_id": id })))
}

// -----------------------------------------------------------------------------
// Task Credentials Vault & Identity Diff
// -----------------------------------------------------------------------------
async fn list_task_credentials(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let creds = st.db.list_credentials_for_task(id)?;
    Ok(Json(json!({ "credentials": creds })))
}

#[derive(Deserialize)]
struct CreateCredReq {
    role_label: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    login_url: String,
    #[serde(default)]
    auth_header: String,
    #[serde(default)]
    cookies: String,
    #[serde(default)]
    notes: String,
}

async fn create_task_credential(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<CreateCredReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let cred = st.db.add_website_credential(
        st.db.website_id_of_task(id)?,
        &req.role_label,
        &req.username,
        &req.password,
        &req.login_url,
        &req.auth_header,
        &req.cookies,
        &req.notes,
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "credential": cred }))))
}

async fn delete_task_credential(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_credential(id)?;
    if !deleted {
        return Err(ApiError::not_found(tr!("Akun uji tidak ditemukan.", "Test account not found.")));
    }
    Ok(Json(json!({ "ok": true, "deleted_id": id })))
}

#[derive(Deserialize)]
struct IdentityDiffReq {
    url: String,
    #[serde(default = "default_get")]
    method: String,
    #[serde(default)]
    body: String,
}

fn default_get() -> String {
    "GET".to_string()
}

async fn run_task_identity_diff(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<IdentityDiffReq>,
) -> Result<Json<Value>, ApiError> {
    let result = run_identity_diff_for_task(
        &st.db,
        &st.egress,
        &st.traffic,
        id,
        &req.url,
        &req.method,
        &req.body,
    )
    .await?;
    Ok(Json(result))
}

// -----------------------------------------------------------------------------
// Live Playwright Browser Agent API
// -----------------------------------------------------------------------------
#[derive(Deserialize, Default)]
struct BrowserStateQuery {
    #[serde(default)]
    refresh: Option<u8>,
}

async fn get_browser_state(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<BrowserStateQuery>,
) -> Result<Json<Value>, ApiError> {
    let state = st.browser.state(id, q.refresh == Some(1)).await?;
    Ok(Json(serde_json::to_value(state).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct BrowserNavReq {
    url: String,
}

async fn browser_navigate_api(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<BrowserNavReq>,
) -> Result<Json<Value>, ApiError> {
    let res = st.browser.navigate_operator(id, &req.url).await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct BrowserTakeoverReq {
    takeover: bool,
}

async fn browser_takeover_api(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<BrowserTakeoverReq>,
) -> Result<Json<Value>, ApiError> {
    let res = st.browser.set_takeover(id, req.takeover).await?;
    Ok(Json(res))
}

async fn browser_interact_api(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let res = st.browser.interact(id, payload).await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct BrowserHeadedReq {
    headed: bool,
}

async fn browser_headed_api(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<BrowserHeadedReq>,
) -> Result<Json<Value>, ApiError> {
    let res = st.browser.set_headed(id, req.headed).await?;
    Ok(Json(res))
}

// -----------------------------------------------------------------------------
// Remote Dev Server SSH & GitLab-Style Code Remediation Patches
// -----------------------------------------------------------------------------
async fn get_task_ssh(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let cfg = st.db.get_website_ssh(st.db.website_id_of_task(id)?)?;
    Ok(Json(json!({ "ssh": cfg })))
}

#[derive(Deserialize)]
struct UpsertSshReq {
    host: String,
    #[serde(default = "default_ssh_port")]
    port: i32,
    username: String,
    #[serde(default = "default_ssh_auth")]
    auth_type: String,
    #[serde(default)]
    secret: String,
    app_root_path: String,
    #[serde(default = "default_true")]
    auto_git_branch: bool,
}

fn default_ssh_port() -> i32 {
    22
}

fn default_ssh_auth() -> String {
    "password".to_string()
}

async fn upsert_task_ssh(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpsertSshReq>,
) -> Result<Json<Value>, ApiError> {
    let cfg = st.db.upsert_website_ssh(
        st.db.website_id_of_task(id)?,
        &req.host,
        req.port,
        &req.username,
        &req.auth_type,
        &req.secret,
        &req.app_root_path,
        req.auto_git_branch,
    )?;
    Ok(Json(json!({ "ssh": cfg })))
}

async fn delete_task_ssh(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let _ = st.db.delete_website_ssh(st.db.website_id_of_task(id)?)?;
    Ok(Json(json!({ "ok": true })))
}

async fn test_task_ssh(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let cfg = st
        .db
        .get_website_ssh(st.db.website_id_of_task(id)?)?
        .ok_or_else(|| ApiError::not_found(tr!("SSH belum diatur untuk website ini.", "SSH is not set up for this website.")))?;
    let info = ssh::test_connection(&cfg).await?;
    Ok(Json(json!({ "ok": true, "message": info })))
}

async fn get_task_local_code(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let cfg = st.db.get_website_local_code(st.db.website_id_of_task(id)?)?;
    Ok(Json(json!({ "local_code": cfg })))
}

/// Resolved code source for a task (which backend a patch would write to).
async fn get_task_code_source(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    match resolve_code_source(&st.db, id) {
        Ok(src) => Ok(Json(json!({
            "configured": true,
            "kind": src.kind(),
            "root": src.root_label(),
        }))),
        Err(_) => Ok(Json(json!({ "configured": false, "kind": "none", "root": "" }))),
    }
}

#[derive(Deserialize)]
struct UpsertLocalCodeReq {
    app_root_path: String,
    #[serde(default)]
    auto_git_branch: bool,
}

async fn upsert_task_local_code(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpsertLocalCodeReq>,
) -> Result<Json<Value>, ApiError> {
    crate::localfs::validate_root(&req.app_root_path)?;
    let cfg = st
        .db
        .upsert_website_local_code(st.db.website_id_of_task(id)?, &req.app_root_path, req.auto_git_branch)?;
    Ok(Json(json!({ "local_code": cfg })))
}

async fn delete_task_local_code(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let _ = st.db.delete_website_local_code(st.db.website_id_of_task(id)?)?;
    Ok(Json(json!({ "ok": true })))
}

async fn validate_task_local_code(
    State(_st): State<AppState>,
    AxumPath(_id): AxumPath<i64>,
    Json(req): Json<UpsertLocalCodeReq>,
) -> Result<Json<Value>, ApiError> {
    let root = crate::localfs::validate_root(&req.app_root_path)?;
    let mut entries: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten().take(25) {
            entries.push(e.file_name().to_string_lossy().to_string());
        }
    }
    entries.sort();
    Ok(Json(json!({ "ok": true, "root": root.to_string_lossy(), "entries": entries })))
}

async fn list_finding_patches(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let patches = st.db.list_finding_patches(id)?;
    let enriched: Vec<Value> = patches
        .into_iter()
        .map(|p| {
            let (_u, lines) = ssh::build_diff(&p.file_path, &p.original_code, &p.patched_code);
            let mut v = serde_json::to_value(&p).unwrap_or(json!({}));
            if let Some(m) = v.as_object_mut() {
                m.insert("diff_lines".into(), serde_json::to_value(lines).unwrap_or(json!([])));
            }
            v
        })
        .collect();
    Ok(Json(json!({ "patches": enriched })))
}

async fn generate_finding_patch(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let patch = generate_patch_for_finding(&st.db, &st.llm, id, false).await?;
    let (_u, lines) = ssh::build_diff(&patch.file_path, &patch.original_code, &patch.patched_code);
    let mut v = serde_json::to_value(&patch).unwrap_or(json!({}));
    if let Some(m) = v.as_object_mut() {
        m.insert("diff_lines".into(), serde_json::to_value(lines).unwrap_or(json!([])));
    }
    Ok(Json(json!({ "patch": v })))
}

/// A closed tab cancels its request; a confirmed file change must still complete
/// and be recorded.
async fn finish_even_if_disconnected<T, E>(
    work: impl std::future::Future<Output = std::result::Result<T, E>> + Send + 'static,
) -> std::result::Result<T, ApiError>
where
    T: Send + 'static,
    E: Into<ApiError> + Send + 'static,
{
    tokio::spawn(work)
        .await
        .map_err(|e| anyhow::anyhow!(tr!("Proses terhenti: {}", "The work stopped: {}", e)))?
        .map_err(Into::into)
}

async fn apply_finding_patch(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let p = finish_even_if_disconnected(async move {
        let applied = apply_patch(&st.db, &st.patch_lock, id).await?;
        st.engine.start_fixer(applied.exploration_id); // other proposals may need a new one
        Ok::<_, PatchActionError>(applied)
    })
    .await?;
    Ok(Json(json!({ "ok": true, "status": p.status, "backup_path": p.backup_path })))
}

async fn reject_finding_patch(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let p = reject_patch(&st.db, &st.patch_lock, id).await?;
    Ok(Json(json!({ "ok": true, "status": p.status })))
}

/// Repeat the attack in the background; the patch carries the outcome.
async fn retest_finding_patch(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let patch = st
        .db
        .get_finding_patch(id)?
        .ok_or_else(|| ApiError::not_found(tr!("Perbaikan tidak ditemukan.", "Fix not found.")))?;
    st.engine.start_retest(&patch)?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true, "retest_state": "running" }))))
}

async fn rollback_finding_patch(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let p = finish_even_if_disconnected(async move {
        let undone = undo_patch(&st.db, &st.patch_lock, id).await?;
        st.engine.stop_retest_of(id);
        if let Some(scan) = st.db.newest_scan(st.db.website_id_of_task(undone.exploration_id)?)? {
            st.engine.start_fixer(scan);
        }
        Ok::<_, PatchActionError>(undone)
    })
    .await?;
    Ok(Json(json!({ "ok": true, "status": p.status })))
}

async fn sse_events(
    State(st): State<AppState>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let rx = st.engine.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
            Some(Ok(Event::default().event("engine").data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

// -----------------------------------------------------------------------------
// Error mapping
// -----------------------------------------------------------------------------
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn not_found(message: String) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message,
        }
    }
}

impl From<PatchActionError> for ApiError {
    fn from(err: PatchActionError) -> Self {
        match err {
            PatchActionError::NotFound => ApiError::not_found(tr!("Perbaikan tidak ditemukan.", "Fix not found.")),
            PatchActionError::Conflict(message) => Self {
                status: StatusCode::CONFLICT,
                message,
            },
            PatchActionError::Other(e) => e.into(),
        }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        let status = if err.is::<Conflict>() { StatusCode::CONFLICT } else { StatusCode::INTERNAL_SERVER_ERROR };
        Self {
            status,
            message: err.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

#[cfg(test)]
mod exit_tests {
    use super::*;
    use axum::body::Body;

    fn test_state() -> (AppState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = AppConfig {
            data_dir: dir.path().join("data").to_string_lossy().into(),
            key_dir: dir.path().join("keys").to_string_lossy().into(),
            ..Default::default()
        };
        (crate::bootstrap_runtime(&cfg).unwrap(), dir)
    }

    async fn post_exit(router: Router, origin: Option<&str>, nonce: Option<&str>) -> StatusCode {
        let mut rb = Request::builder().method("POST").uri("/api/exit");
        if let Some(o) = origin {
            rb = rb.header("origin", o);
        }
        if let Some(n) = nonce {
            rb = rb.header("x-huntr-takeover", n);
        }
        let req = rb.body(Body::empty()).unwrap();
        router.oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn exit_request_from_foreign_origin_is_refused() {
        let (state, _dir) = test_state();
        let router = build_router(state, None);
        assert_eq!(
            post_exit(router, Some("http://evil.example"), None).await,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn exit_request_without_token_is_refused() {
        let (state, _dir) = test_state();
        let router = build_router(state, None);
        // Non-browser caller (no Origin), no nonce: refused, server stays up.
        assert_eq!(post_exit(router, None, None).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn exit_request_with_valid_nonce_is_accepted() {
        let (state, _dir) = test_state();
        let nonce = state.takeover_nonce.to_string();
        let router = build_router(state, None);
        assert_eq!(post_exit(router, None, Some(&nonce)).await, StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn health_reports_the_full_build_string() {
        // Takeover tells builds apart by /health's version, so it must carry the
        // commit (version_string), not the bare Cargo version (spec §8).
        let (state, _dir) = test_state();
        let router = build_router(state, None);
        let req = Request::builder().method("GET").uri("/api/health").body(Body::empty()).unwrap();
        let res = router.oneshot(req).await.unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["version"], json!(crate::pack::version_string()));
    }

    #[tokio::test]
    async fn root_health_identifies_huntr_for_a_second_launch() {
        // pack::shell::probe and pack::port ask /health, not /api/health. When it
        // falls through to the UI they take HUNTR for a foreign program and start
        // a second instance on the same data.
        let (state, _dir) = test_state();
        let router = build_router(state, None);
        let req = Request::builder().method("GET").uri("/health").body(Body::empty()).unwrap();
        let res = router.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["name"], json!("HUNTR"));
        assert_eq!(body["version"], json!(crate::pack::version_string()));
    }
}
