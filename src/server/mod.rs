use crate::agent::engine::Engine;
use crate::config::AppConfig;
use crate::crypto::JwtSigner;
use crate::db::{Database, NewAsset};
use crate::egress::{EgressGovernor, NoiseProfile};
use crate::llm::LlmPool;
use crate::oob::OobStore;
use crate::report::{render_csv, render_markdown};
use crate::security::intercept::Interceptor;
use crate::traffic::TrafficManager;
use crate::wire::{run_race_http, send_raw_http, RaceHttpRequest, RawHttpRequest};
use anyhow::Result;
use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post, put},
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
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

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
    pub jwt: JwtSigner,
}

pub fn build_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        // Tasks & Dual Graph
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/{id}", get(get_task))
        .route("/tasks/{id}/start", post(start_task))
        .route("/tasks/{id}/pause", post(pause_task))
        .route("/tasks/{id}/flags", put(update_task_flags))
        .route("/tasks/{id}/graph", get(get_task_graph))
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
        // Live SSE Stream
        .route("/events", get(sse_events));

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let mut router = Router::new()
        .nest("/api", api)
        .with_state(state)
        .layer(cors);

    if let Some(dir) = static_dir {
        if dir.exists() {
            let index = dir.join("index.html");
            tracing::info!("Serving Angular UI static bundle from {}", dir.display());
            let service = ServeDir::new(dir).not_found_service(ServeFile::new(index));
            router = router.fallback_service(service);
        }
    }

    router
}

pub async fn serve(state: AppState, static_dir: Option<PathBuf>) -> Result<()> {
    let addr = state.cfg.listen_addr.clone();
    let app = build_router(state, static_dir);
    let listener = TcpListener::bind(&addr).await?;
    tracing::info!("AptiScan server listening on http://{}", addr);
    axum::serve(listener, app).await?;
    Ok(())
}

// -----------------------------------------------------------------------------
// Handlers
// -----------------------------------------------------------------------------
async fn health(State(st): State<AppState>) -> Json<Value> {
    let tasks = st.db.list_tasks().map(|v| v.len()).unwrap_or(0);
    let findings = st.db.list_findings(None).map(|v| v.len()).unwrap_or(0);
    let assets = st.db.list_assets(None, 5000).map(|v| v.len()).unwrap_or(0);
    let pending = st.db.list_pending_approvals(true).map(|v| v.len()).unwrap_or(0);
    Json(json!({
        "status": "ok",
        "name": "AptiScan",
        "version": env!("CARGO_PKG_VERSION"),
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
    Ok(Json(json!({ "tasks": tasks })))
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
        let _ = st.engine.start_task(task.id);
    }
    Ok((StatusCode::CREATED, Json(json!({ "task": task }))))
}

async fn get_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let task = st
        .db
        .get_task(id)?
        .ok_or_else(|| ApiError::not_found("task not found"))?;
    let scope = st.db.list_task_scope(id)?;
    let constraints = st.db.list_constraints(id)?;
    let coverage = st.db.coverage_summary(id)?;
    let (tokens, turns, cost_micros) = st.db.task_usage_totals(id)?;
    Ok(Json(json!({
        "task": task,
        "scope": scope,
        "constraints": constraints,
        "coverage": coverage,
        "usage": { "tokens": tokens, "turns": turns, "cost_micros": cost_micros }
    })))
}

async fn start_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    st.engine.start_task(id)?;
    Ok(Json(json!({ "ok": true, "status": "running" })))
}

async fn pause_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    st.engine.pause_task(id)?;
    Ok(Json(json!({ "ok": true, "status": "paused" })))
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
    let task = st
        .db
        .get_task(id)?
        .ok_or_else(|| ApiError::not_found("task not found"))?;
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

async fn get_task_activity(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let items = st.db.list_activity(id, 200)?;
    Ok(Json(json!({ "activity": items })))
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
    let task = st
        .db
        .get_task(id)?
        .ok_or_else(|| ApiError::not_found("task not found"))?;
    let findings = st.db.list_findings(Some(id))?;
    let coverage = st.db.coverage_summary(id)?;
    match q.format.as_deref().unwrap_or("md") {
        "json" => Ok(Json(json!({
            "task": task,
            "findings": findings,
            "coverage": coverage
        }))
        .into_response()),
        "csv" => {
            let csv = render_csv(&findings);
            Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response())
        }
        _ => {
            let md = render_markdown(&task, &findings, &coverage);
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
    Ok(Json(json!({ "findings": findings })))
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
    let finding = st
        .db
        .get_finding(id)?
        .ok_or_else(|| ApiError::not_found("finding not found"))?;
    Ok(Json(json!({ "finding": finding })))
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
        .ok_or_else(|| ApiError::not_found("exchange not found"))?;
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
    all: Option<bool>,
}

async fn list_pending(
    State(st): State<AppState>,
    Query(q): Query<PendingQuery>,
) -> Result<Json<Value>, ApiError> {
    let items = st.db.list_pending_approvals(!q.all.unwrap_or(false))?;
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
    )?;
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
    )?;
    Ok(Json(json!({ "profile": profile })))
}

async fn delete_llm_profile(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_llm_profile(id)?;
    if !deleted {
        return Err(ApiError::not_found("profile not found"));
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
        .ok_or_else(|| ApiError::not_found("profile not found"))?;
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
                api_key = p.api_key;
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
    fn not_found(msg: &str) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.to_string(),
        }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: err.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}
