//! Website endpoints: the site itself, its scans, code source and test accounts.

use super::screenshots::{is_pending, screenshot_reason, start_capture};
use super::{code_place, default_true, start_missing_fixes, start_new_scan, ApiError, AppState, CreateCredReq, UpsertLocalCodeReq, UpsertSshReq};
use crate::db::{SshTargetRecord, TaskRecord, WebsiteRecord};
use crate::tr;
use crate::website::parse_site_url;
use crate::{localfs, ssh};
use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

const SEVERITIES: [&str; 5] = ["Critical", "High", "Medium", "Low", "Info"];

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/active-scans", get(active_scans))
        .route("/scan-limit", get(get_scan_limit).put(put_scan_limit))
        .route("/websites", get(list).post(create))
        .route("/websites/{id}", get(detail).put(update).delete(remove))
        .route("/websites/{id}/scans", post(create_scan))
        .route("/websites/{id}/ssh", get(get_ssh).put(put_ssh).delete(delete_ssh))
        .route(
            "/websites/{id}/local-code",
            get(get_local_code).put(put_local_code).delete(delete_local_code),
        )
        .route("/websites/{id}/credentials", get(list_credentials).post(add_credential))
        .route("/code-source/check", post(check_code_source))
}

pub(super) fn bad_request(message: impl ToString) -> ApiError {
    ApiError { status: StatusCode::BAD_REQUEST, message: message.to_string() }
}

pub(super) fn load(st: &AppState, id: i64) -> Result<WebsiteRecord, ApiError> {
    st.db
        .get_website(id)?
        .ok_or_else(|| ApiError::not_found(tr!("Website tidak ditemukan.", "Website not found.")))
}

/// 409 reply naming the website that already uses `url`, unless it is `own`.
fn address_taken(st: &AppState, url: &str, own: Option<i64>) -> Result<Option<Response>, ApiError> {
    let address = parse_site_url(url).map_err(bad_request)?;
    Ok(st
        .db
        .find_website_by_url(url)?
        .filter(|w| Some(w.id) != own)
        .map(|w| {
            let error = tr!("Alamat {} sudah terdaftar sebagai '{}'.", "Address {} is already registered as '{}'.", address.url, w.name);
            (StatusCode::CONFLICT, Json(json!({ "error": error, "website_id": w.id }))).into_response()
        }))
}

fn check_ssh(req: &UpsertSshReq) -> Result<(), ApiError> {
    if req.host.trim().is_empty() || req.username.trim().is_empty() || req.app_root_path.trim().is_empty() {
        return Err(bad_request(tr!("Isi host, username, dan folder aplikasi untuk SSH.", "Enter the host, username and application folder for SSH.")));
    }
    if !matches!(req.auth_type.as_str(), "password" | "private_key") {
        return Err(bad_request(tr!("Jenis login SSH harus 'password' atau 'private_key'.", "The SSH login type must be 'password' or 'private_key'.")));
    }
    if !(1..=65535).contains(&req.port) {
        return Err(bad_request(tr!("Port SSH harus 1 sampai 65535.", "The SSH port must be 1 to 65535.")));
    }
    ssh::sanitize_remote_path(&req.app_root_path, "").map_err(bad_request)?;
    Ok(())
}

fn check_credential(req: &CreateCredReq) -> Result<(), ApiError> {
    if req.role_label.trim().is_empty() {
        return Err(bad_request(tr!("Isi peran akun uji, misalnya Admin.", "Enter the role of the test account, for example Admin.")));
    }
    Ok(())
}

fn save_ssh(st: &AppState, id: i64, req: &UpsertSshReq) -> anyhow::Result<SshTargetRecord> {
    st.db.upsert_website_ssh(
        id,
        &req.host,
        req.port,
        &req.username,
        &req.auth_type,
        &req.secret,
        &req.app_root_path,
        req.auto_git_branch,
    )
}

fn save_credential(st: &AppState, id: i64, req: &CreateCredReq) -> anyhow::Result<crate::db::TaskCredentialRecord> {
    st.db.add_website_credential(
        id,
        &req.role_label,
        &req.username,
        &req.password,
        &req.login_url,
        &req.auth_header,
        &req.cookies,
        &req.notes,
    )
}

fn scan_json(st: &AppState, scan: &TaskRecord) -> Result<Value, ApiError> {
    let mut value = json!(scan);
    value["progress"] = json!(st.db.compute_task_progress(scan.id)?);
    value["fixes"] = json!(st.db.count_fixes(scan.id)?);
    value["applied_patches"] = json!(st.db.count_applied_patches(scan.id)?);
    value["pending_approvals"] = json!(st.db.list_pending_approvals(Some(scan.id), true)?.len());
    Ok(value)
}

/// Website plus what a card needs: scans, open findings and code source.
fn summary(st: &AppState, site: &WebsiteRecord, scans: &[TaskRecord]) -> Result<Value, ApiError> {
    // A scan in progress has not found everything yet, so prefer the last finished one.
    let counted = scans.iter().find(|s| s.status == "achieved").or(scans.first());
    let findings = match counted {
        Some(scan) => st.db.list_findings(Some(scan.id))?,
        None => vec![],
    };
    let open: Map<String, Value> = SEVERITIES
        .iter()
        .map(|severity| {
            let n = findings
                .iter()
                .filter(|f| matches!(f.status.as_str(), "open" | "confirmed"))
                .filter(|f| f.severity.eq_ignore_ascii_case(severity))
                .count();
            (severity.to_string(), json!(n))
        })
        .collect();
    let code_source = if let Some(local) = st.db.get_website_local_code(site.id)? {
        json!({ "configured": true, "kind": "local", "root": local.app_root_path })
    } else if let Some(remote) = st.db.get_website_ssh(site.id)? {
        json!({ "configured": true, "kind": "ssh", "root": remote.app_root_path })
    } else {
        json!({ "configured": false, "kind": "none", "root": "" })
    };
    let mut value = json!(site);
    value["screenshot_pending"] = json!(is_pending(st, site.id));
    value["screenshot_error"] = json!(screenshot_reason(&site.url, &site.screenshot_error));
    value["scan_count"] = json!(scans.len());
    value["last_scan"] = match scans.first() {
        Some(scan) => scan_json(st, scan)?,
        None => Value::Null,
    };
    value["open_findings"] = Value::Object(open);
    value["code_source"] = code_source;
    Ok(value)
}

async fn list(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let scans = st.db.list_tasks()?;
    let mut websites = Vec::new();
    for site in st.db.list_websites()? {
        let own: Vec<TaskRecord> = scans.iter().filter(|s| s.website_id == site.id).cloned().collect();
        websites.push(summary(&st, &site, &own)?);
    }
    Ok(Json(json!({ "websites": websites })))
}

#[derive(Deserialize)]
struct CreateWebsiteReq {
    #[serde(default)]
    name: String,
    url: String,
    #[serde(default)]
    extra_scope: Vec<String>,
    local_code: Option<UpsertLocalCodeReq>,
    ssh: Option<UpsertSshReq>,
    #[serde(default)]
    credentials: Vec<CreateCredReq>,
}

async fn create(State(st): State<AppState>, Json(req): Json<CreateWebsiteReq>) -> Result<Response, ApiError> {
    // Check everything before saving anything.
    if let Some(taken) = address_taken(&st, &req.url, None)? {
        return Ok(taken);
    }
    if let Some(local) = &req.local_code {
        localfs::validate_root(&local.app_root_path).map_err(bad_request)?;
    }
    if let Some(remote) = &req.ssh {
        check_ssh(remote)?;
    }
    req.credentials.iter().try_for_each(check_credential)?;

    let site = st.db.create_website(&req.name, &req.url, &req.extra_scope)?;
    let configure = || -> anyhow::Result<()> {
        if let Some(local) = &req.local_code {
            st.db
                .upsert_website_local_code(site.id, &local.app_root_path, local.auto_git_branch)?;
        }
        if let Some(remote) = &req.ssh {
            save_ssh(&st, site.id, remote)?;
        }
        for credential in &req.credentials {
            save_credential(&st, site.id, credential)?;
        }
        Ok(())
    };
    if let Err(e) = configure() {
        st.db.delete_website(site.id)?;
        return Err(e.into());
    }
    start_capture(&st, site.id);
    let website = summary(&st, &site, &[])?;
    Ok((StatusCode::CREATED, Json(json!({ "website": website }))).into_response())
}

async fn detail(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    let site = load(&st, id)?;
    let scans = st.db.list_website_scans(id)?;
    let website = summary(&st, &site, &scans)?;
    let scans = scans.iter().map(|s| scan_json(&st, s)).collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "website": website, "scans": scans })))
}

#[derive(Deserialize)]
struct UpdateWebsiteReq {
    #[serde(default)]
    name: String,
    url: String,
    #[serde(default)]
    extra_scope: Vec<String>,
}

async fn update(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpdateWebsiteReq>,
) -> Result<Response, ApiError> {
    let old = load(&st, id)?;
    if let Some(taken) = address_taken(&st, &req.url, Some(id))? {
        return Ok(taken);
    }
    let site = st.db.update_website(id, &req.name, &req.url, &req.extra_scope)?;
    if site.url != old.url {
        start_capture(&st, id);
    }
    let website = summary(&st, &site, &st.db.list_website_scans(id)?)?;
    Ok(Json(json!({ "website": website })).into_response())
}

async fn remove(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    for scan in st.db.list_website_scans(id)? {
        st.engine.stop_task_for_delete(scan.id);
    }
    st.db.delete_website(id)?;
    Ok(Json(json!({ "ok": true, "deleted_id": id })))
}

#[derive(Deserialize)]
struct CreateScanReq {
    title: String,
    goal: String,
    #[serde(default)]
    description: String,
    scan_type: String,
    #[serde(default = "default_true")]
    target_gate: bool,
    #[serde(default)]
    turbo_mode: bool,
    #[serde(default)]
    llm_rotate: bool,
    #[serde(default = "default_true")]
    auto_start: bool,
}

async fn create_scan(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<CreateScanReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if load(&st, id)?.url.is_empty() {
        return Err(bad_request(tr!("Isi alamat website ini sebelum memulai scan.", "Enter this website's address before starting a scan.")));
    }
    if req.auto_start {
        st.engine.ensure_can_start(id)?;
    }
    let task = st.db.create_website_scan(
        id,
        &req.title,
        &req.description,
        &req.goal,
        &req.scan_type,
        req.target_gate,
        req.turbo_mode,
        req.llm_rotate,
    )?;
    if req.auto_start {
        start_new_scan(&st, task.id)?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "task": task }))))
}

/// Everything that works now: active scans, then finished ones that prepare fixes.
async fn active_scans(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let active = st.engine.active_scans()?;
    let mut preparing = st.db.scans_preparing_fixes()?;
    preparing.retain(|scan| active.iter().all(|a| a.id != scan.id));
    let mut scans = Vec::new();
    for (scan, is_active) in active.iter().map(|s| (s, true)).chain(preparing.iter().map(|s| (s, false))) {
        let Some(site) = st.db.get_website(scan.website_id)? else {
            continue; // just deleted
        };
        let mut row = scan_json(&st, scan)?;
        row["website_name"] = json!(site.name);
        row["active"] = json!(is_active);
        scans.push(row);
    }
    Ok(Json(json!({ "limit": st.db.scan_limit(), "scans": scans })))
}

async fn get_scan_limit(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "limit": st.db.scan_limit() }))
}

#[derive(Deserialize)]
struct ScanLimitReq {
    limit: i64,
}

async fn put_scan_limit(State(st): State<AppState>, Json(req): Json<ScanLimitReq>) -> Result<Json<Value>, ApiError> {
    st.db.set_scan_limit(req.limit.try_into().unwrap_or(0)).map_err(bad_request)?;
    Ok(get_scan_limit(State(st)).await)
}

async fn get_ssh(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    Ok(Json(json!({ "ssh": st.db.get_website_ssh(id)? })))
}

async fn put_ssh(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpsertSshReq>,
) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    check_ssh(&req)?;
    let before = code_place(&st, id)?;
    let saved = save_ssh(&st, id, &req).map_err(bad_request)?;
    start_missing_fixes(&st, id, code_place(&st, id)? != before)?;
    Ok(Json(json!({ "ssh": saved })))
}

async fn delete_ssh(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    st.db.delete_website_ssh(id)?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_local_code(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    Ok(Json(json!({ "local_code": st.db.get_website_local_code(id)? })))
}

async fn put_local_code(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<UpsertLocalCodeReq>,
) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    localfs::validate_root(&req.app_root_path).map_err(bad_request)?;
    let before = code_place(&st, id)?;
    let saved = st
        .db
        .upsert_website_local_code(id, &req.app_root_path, req.auto_git_branch)?;
    start_missing_fixes(&st, id, code_place(&st, id)? != before)?;
    Ok(Json(json!({ "local_code": saved })))
}

async fn delete_local_code(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    st.db.delete_website_local_code(id)?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_credentials(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, ApiError> {
    load(&st, id)?;
    Ok(Json(json!({ "credentials": st.db.list_website_credentials(id)? })))
}

async fn add_credential(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    Json(req): Json<CreateCredReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    load(&st, id)?;
    check_credential(&req)?;
    let saved = save_credential(&st, id, &req)?;
    Ok((StatusCode::CREATED, Json(json!({ "credential": saved }))))
}

#[derive(Deserialize)]
struct CheckReq {
    /// Lets an empty SSH secret mean "the one already saved for this website".
    website_id: Option<i64>,
    local_code: Option<UpsertLocalCodeReq>,
    ssh: Option<UpsertSshReq>,
}

/// Try a code source from the form without saving it. A source that cannot be
/// reached is a normal answer (`ok: false`), not a server error.
async fn check_code_source(State(st): State<AppState>, Json(req): Json<CheckReq>) -> Result<Json<Value>, ApiError> {
    let result = match (req.local_code, req.ssh) {
        (Some(local), _) => local_entries(&local.app_root_path),
        (None, Some(remote)) => {
            check_ssh(&remote)?;
            let secret = match req.website_id.filter(|_| remote.secret.is_empty()) {
                Some(id) => st.db.saved_ssh_secret(id, &remote.host, remote.port, &remote.username, &remote.auth_type),
                None => Ok(remote.secret),
            };
            let secret = match secret {
                Ok(secret) => secret,
                Err(e) => return Ok(Json(json!({ "ok": false, "message": e.to_string(), "entries": [] }))),
            };
            let target = SshTargetRecord {
                website_id: 0,
                host: remote.host.trim().to_string(),
                port: remote.port,
                username: remote.username.trim().to_string(),
                auth_type: remote.auth_type,
                has_secret: !secret.is_empty(),
                secret,
                app_root_path: remote.app_root_path,
                auto_git_branch: remote.auto_git_branch,
                updated_at: String::new(),
            };
            ssh::list_root(&target).await
        }
        (None, None) => return Err(bad_request(tr!("Isi folder lokal atau data SSH yang ingin dicek.", "Enter the local folder or SSH details to check."))),
    };
    Ok(Json(match result {
        Ok(entries) => json!({ "ok": true, "message": tr!("Folder kode bisa dibaca.", "The code folder can be read."), "entries": entries }),
        Err(e) => json!({ "ok": false, "message": e.to_string(), "entries": [] }),
    }))
}

fn local_entries(root: &str) -> anyhow::Result<Vec<String>> {
    let root = localfs::validate_root(root)?;
    let mut entries: Vec<String> = std::fs::read_dir(root)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    entries.truncate(25);
    Ok(entries)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{build_router, AppState};
    use crate::browser::BrowserClient;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::Router;
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    pub(in crate::server) struct App {
        pub router: Router,
        pub state: AppState,
        dir: tempfile::TempDir,
    }

    fn app() -> App {
        app_with_browser(1) // nothing listens there
    }

    /// The browser agent is never started from here: its folder does not exist.
    pub(in crate::server) fn app_with_browser(port: u16) -> App {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::config::AppConfig {
            data_dir: dir.path().join("data").to_string_lossy().into(),
            key_dir: dir.path().join("keys").to_string_lossy().into(),
            ..Default::default()
        };
        let mut state = crate::bootstrap_runtime(&cfg).unwrap();
        state.browser = BrowserClient::new(port, dir.path().join("no-browser"), None).unwrap();
        App { router: build_router(state.clone(), None), state, dir }
    }

    impl App {
        pub(in crate::server) async fn call(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api{path}"))
                .header("content-type", "application/json")
                .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
                .unwrap();
            let res = self.router.clone().oneshot(req).await.unwrap();
            let status = res.status();
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
        }
        pub(in crate::server) async fn get(&self, path: &str) -> Value {
            let (status, body) = self.call("GET", path, Value::Null).await;
            assert_eq!(status, StatusCode::OK, "{path}: {body}");
            body
        }
        pub(in crate::server) async fn add(&self, body: Value) -> i64 {
            let (status, body) = self.call("POST", "/websites", body).await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
            body["website"]["id"].as_i64().unwrap()
        }
        fn folder(&self) -> String {
            self.dir.path().to_string_lossy().into()
        }
    }

    #[tokio::test]
    async fn website_crud_and_conflict() {
        let a = app();
        let id = a.add(json!({"name": "SP-Lapor", "url": "http://127.0.0.1:3000/"})).await;
        let (status, body) = a.call("POST", "/websites", json!({"name": "x", "url": "HTTP://127.0.0.1:3000"})).await;
        assert_eq!((status, body["website_id"].as_i64()), (StatusCode::CONFLICT, Some(id)));
        assert_eq!(a.get("/websites").await["websites"].as_array().unwrap().len(), 1);

        let other = a.add(json!({"name": "B", "url": "http://b.id"})).await;
        let path = format!("/websites/{other}");
        let (status, _) = a.call("PUT", &path, json!({"name": "B", "url": "http://127.0.0.1:3000"})).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (status, body) = a.call("PUT", &path, json!({"name": "B2", "url": "http://b.id", "extra_scope": ["cdn.b.id"]})).await;
        assert_eq!((status, body["website"]["name"].as_str()), (StatusCode::OK, Some("B2")));
        assert_eq!(a.get(&path).await["website"]["extra_scope"], json!(["cdn.b.id"]));

        assert_eq!(a.call("DELETE", &path, Value::Null).await.0, StatusCode::OK);
        for method in ["GET", "DELETE"] {
            assert_eq!(a.call(method, &path, Value::Null).await.0, StatusCode::NOT_FOUND);
        }
        assert_eq!(a.call("POST", "/websites", json!({"name": "x", "url": "ftp://x"})).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn invalid_setup_saves_nothing() {
        let a = app();
        for extra in [
            json!({"local_code": {"app_root_path": "Z:/tidak/ada"}}),
            json!({"ssh": {"host": "", "username": "u", "app_root_path": "/srv"}}),
            json!({"ssh": {"host": "h", "username": "u", "app_root_path": "/srv", "auth_type": "aneh"}}),
            json!({"credentials": [{"role_label": " "}]}),
        ] {
            let mut body = json!({"name": "A", "url": "http://a.id"});
            body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let (status, reply) = a.call("POST", "/websites", body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{extra}");
            assert!(!reply["error"].as_str().unwrap().is_empty());
        }
        assert_eq!(a.get("/websites").await["websites"], json!([]));
    }

    #[tokio::test]
    async fn secrets_never_leave_the_api() {
        let a = app();
        let id = a
            .add(json!({
                "name": "A", "url": "http://a.id",
                "local_code": {"app_root_path": a.folder()},
                "ssh": {"host": "h", "username": "u", "secret": "RAHASIA-1", "app_root_path": "/srv"},
                "credentials": [{"role_label": "Admin", "username": "adm", "password": "RAHASIA-2", "cookies": "RAHASIA-3", "auth_header": "RAHASIA-4"}]
            }))
            .await;
        let mut all = String::new();
        for path in ["", "/ssh", "/local-code", "/credentials"] {
            all += &a.get(&format!("/websites/{id}{path}")).await.to_string();
        }
        all += &a.get("/websites").await.to_string();
        assert!(all.contains("adm") && all.contains("has_password"));
        assert!(!all.contains("RAHASIA"), "{all}");
        let site = &a.get("/websites").await["websites"][0];
        assert_eq!(site["code_source"]["kind"], "local");
    }

    #[tokio::test]
    async fn summary_uses_last_finished_scan() {
        let a = app();
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let scan_path = format!("/websites/{id}/scans");
        let body = json!({"title": "S", "goal": "g", "scan_type": "web-owasp", "auto_start": false});
        let (status, first) = a.call("POST", &scan_path, body.clone()).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(first["task"]["scan_type"], "web-owasp");
        let first = first["task"]["id"].as_i64().unwrap();
        for (name, severity, status) in [("a", "High", "open"), ("b", "Low", "confirmed"), ("c", "High", "fixed")] {
            let f = a.state.db
                .create_finding(first, None, name, "sqli", severity, "high", "executed-live", "s", "p", "", "")
                .unwrap();
            a.state.db.update_finding_status(f.id, status, None).unwrap();
        }
        a.state.db.update_task_status(first, "achieved").unwrap();
        let second = a.call("POST", &scan_path, body).await.1["task"]["id"].as_i64().unwrap();
        a.state.db.update_task_status(second, "running").unwrap();

        let site = &a.get("/websites").await["websites"][0];
        assert_eq!(site["scan_count"], 2);
        assert_eq!(site["last_scan"]["id"], second);
        assert_eq!(site["open_findings"], json!({"Critical": 0, "High": 1, "Medium": 0, "Low": 1, "Info": 0}));
        let detail = a.get(&format!("/websites/{id}")).await;
        assert_eq!(detail["scans"][0]["id"], second);
        assert!(detail["scans"][1]["progress"]["percent"].is_number());
    }

    #[tokio::test]
    async fn refused_scan_leaves_nothing_behind() {
        let a = app();
        let mut ids = Vec::new();
        for name in ["a", "b", "c"] {
            ids.push(a.add(json!({"name": name, "url": format!("http://{name}.id")})).await);
        }
        let start = json!({"title": "S", "goal": "g", "scan_type": "custom"});
        let paths = [0, 1, 2].map(|i| format!("/websites/{}/scans", ids[i]));
        assert_eq!(a.call("POST", &paths[0], start.clone()).await.0, StatusCode::CREATED);
        // Two clicks for the last place.
        let (b, c) = tokio::join!(a.call("POST", &paths[1], start.clone()), a.call("POST", &paths[2], start.clone()));
        let mut codes = [b.0, c.0];
        codes.sort();
        assert_eq!(codes, [StatusCode::CREATED, StatusCode::CONFLICT]);
        assert_eq!(a.get("/tasks").await["tasks"].as_array().unwrap().len(), 2);
        // The older address refuses the same way.
        let old = json!({"title": "S", "goal": "g", "auto_start": true, "scope": [{"kind": "url", "value": "http://d.id"}]});
        let (status, said) = a.call("POST", "/tasks", old).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(said["error"].as_str().unwrap().contains("a (Scan #"), "{said}");
        assert_eq!(a.get("/tasks").await["tasks"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn active_scans_lists_running_verifying_and_preparing() {
        let a = app();
        let db = &a.state.db;
        let mut scans = Vec::new();
        for (name, status, verification) in [
            ("finished", "achieved", "done"),
            ("preparing", "achieved", "done"),
            ("stopped queue", "achieved", "done"),
            ("nobody needs it", "achieved", "done"),
            ("verifying", "achieved", "running"),
            ("paused", "paused", "pending"),
            ("running", "running", "pending"),
        ] {
            let site = a.add(json!({"name": name, "url": format!("http://{}.id", name.replace(' ', "-")), "local_code": {"app_root_path": a.folder()}})).await;
            let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
            db.update_task_status(scan, status).unwrap();
            db.set_task_verification(scan, verification, None).unwrap();
            if name != "finished" {
                let hole = db.create_finding(scan, None, "x", "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
                db.enqueue_fix(hole).unwrap();
                if name == "nobody needs it" {
                    db.update_finding_status(hole, "ignored", None).unwrap();
                }
            }
            scans.push(scan);
        }
        db.set_fixes_paused(scans[2], true).unwrap();
        db.next_fix(scans[1]).unwrap().unwrap(); // being prepared, none waits
        db.create_pending_approval(Some(scans[6]), "worker-1", "bash_exec", "{}", "r").unwrap();

        let all = a.get("/active-scans").await;
        assert_eq!(all["limit"], 2);
        let rows: Vec<_> = all["scans"].as_array().unwrap().iter().map(|s| (s["website_name"].as_str().unwrap(), s["active"].as_bool().unwrap())).collect();
        assert_eq!(rows, [("running", true), ("verifying", true), ("preparing", false)]);
        let first = &all["scans"][0];
        assert_eq!((&first["id"], &first["pending_approvals"], &first["fixes"]["pending"]), (&json!(scans[6]), &json!(1), &json!(1)));
        assert!(first["progress"]["phase"].is_string() && first["website_id"].is_number());
    }

    #[tokio::test]
    async fn scan_limit_is_read_and_set() {
        let a = app();
        assert_eq!(a.get("/scan-limit").await, json!({"limit": 2}));
        assert_eq!(a.call("PUT", "/scan-limit", json!({"limit": 3})).await, (StatusCode::OK, json!({"limit": 3})));
        for wrong in [json!(0), json!(5), json!(-1)] {
            let (status, said) = a.call("PUT", "/scan-limit", json!({"limit": wrong})).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{said}");
        }
        assert_eq!(a.get("/scan-limit").await, json!({"limit": 3}));
    }

    #[tokio::test]
    async fn legacy_task_routes_still_work() {
        let a = app();
        let body = json!({"title": "S", "goal": "g", "auto_start": false, "scope": [{"kind": "url", "value": "http://a.id"}]});
        let task = a.call("POST", "/tasks", body).await.1["task"].clone();
        let folder = json!({"app_root_path": a.folder(), "auto_git_branch": false});
        let (status, _) = a.call("PUT", &format!("/tasks/{}/local-code", task["id"]), folder).await;
        assert_eq!(status, StatusCode::OK);
        let cfg = a.get(&format!("/websites/{}/local-code", task["website_id"])).await;
        assert_eq!(cfg["local_code"]["app_root_path"], a.folder());
    }

    #[tokio::test]
    async fn code_source_check_reads_without_saving() {
        let a = app();
        std::fs::write(a.dir.path().join("server.js"), "x").unwrap();
        let (status, ok) = a.call("POST", "/code-source/check", json!({"local_code": {"app_root_path": a.folder()}})).await;
        assert_eq!((status, &ok["ok"]), (StatusCode::OK, &json!(true)));
        assert!(ok["entries"].as_array().unwrap().contains(&json!("server.js")));
        let (_, bad) = a.call("POST", "/code-source/check", json!({"local_code": {"app_root_path": "Z:/tidak/ada"}})).await;
        assert_eq!(bad["ok"], false);
        assert!(bad["message"].as_str().unwrap().contains("tidak ditemukan"));
        assert_eq!(a.call("POST", "/code-source/check", json!({})).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(a.get("/websites").await["websites"], json!([]));
    }

    #[tokio::test]
    async fn unknown_website_is_404_everywhere() {
        let a = app();
        for path in ["", "/ssh", "/local-code", "/credentials"] {
            let (status, body) = a.call("GET", &format!("/websites/99{path}"), Value::Null).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["error"], "Website tidak ditemukan.");
        }
        let scan = json!({"title": "S", "goal": "g", "scan_type": "custom", "auto_start": false});
        assert_eq!(a.call("POST", "/websites/99/scans", scan).await.0, StatusCode::NOT_FOUND);
        let folder = json!({"app_root_path": a.folder()});
        assert_eq!(a.call("PUT", "/websites/99/local-code", folder).await.0, StatusCode::NOT_FOUND);
    }

    /// A website whose folder holds `server.js` with one proposed patch.
    async fn proposed_patch(a: &App) -> i64 {
        std::fs::write(a.dir.path().join("server.js"), "a = 1\n").unwrap();
        let id = a.add(json!({"name": "A", "url": "http://a.id", "local_code": {"app_root_path": a.folder()}})).await;
        let scan = a.state.db.create_website_scan(id, "S", "", "g", "custom", true, false, false).unwrap().id;
        let finding = a.state.db
            .create_finding(scan, None, "x", "sqli", "High", "high", "executed-live", "s", "p", "", "")
            .unwrap();
        a.state.db
            .create_finding_patch(finding.id, scan, "server.js", "r", "a = 1\n", "a = 2\n", "d", "a = 1", "a = 2")
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn other_sites_cannot_press_buttons_or_read_answers() {
        let a = app();
        let patch = proposed_patch(&a).await;
        let send = |method: &'static str, path: String, origin: &'static str| {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api{path}"))
                .header("host", "127.0.0.1:8787")
                .header("origin", origin)
                .body(Body::empty())
                .unwrap();
            a.router.clone().oneshot(req)
        };
        let apply = format!("/patches/{patch}/apply");
        for origin in ["http://situs-jahat.id", "null", "http://127.0.0.1:3000", "https://127.0.0.1:8787.jahat.id"] {
            let res = send("POST", apply.clone(), origin).await.unwrap();
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{origin}");
            let res = send("GET", "/websites".into(), origin).await.unwrap();
            assert!(res.headers().get("access-control-allow-origin").is_none(), "{origin}");
        }
        assert_eq!(std::fs::read_to_string(a.dir.path().join("server.js")).unwrap(), "a = 1\n");

        let dev = send("GET", "/websites".into(), "http://localhost:4200").await.unwrap();
        assert_eq!(dev.headers()["access-control-allow-origin"], "http://localhost:4200");
        assert_eq!(send("POST", apply, "http://127.0.0.1:8787").await.unwrap().status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn confirmed_patch_finishes_even_if_the_tab_closes() {
        let a = app();
        let patch = proposed_patch(&a).await;
        let busy = a.state.patch_lock.clone().lock_owned().await;
        let path = format!("/patches/{patch}/apply");
        let request = a.call("POST", &path, Value::Null);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(100), request).await.is_err());
        drop(busy);
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if a.state.db.get_finding_patch(patch).unwrap().unwrap().status == "applied" {
                break;
            }
        }
        assert_eq!(a.state.db.get_finding_patch(patch).unwrap().unwrap().status, "applied");
        assert_eq!(std::fs::read_to_string(a.dir.path().join("server.js")).unwrap(), "a = 2\n");
    }

    #[tokio::test]
    async fn only_applied_fixes_are_retested() {
        let a = app();
        let patch = proposed_patch(&a).await;
        let retest = format!("/patches/{patch}/retest");
        assert_eq!(a.call("POST", "/patches/99/retest", Value::Null).await.0, StatusCode::NOT_FOUND);
        let (status, reply) = a.call("POST", &retest, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(reply["error"].as_str().unwrap().contains("belum diterapkan"), "{reply}");
        a.state.db.update_patch_status(patch, "applied", None, None).unwrap();
        let (status, reply) = a.call("POST", &retest, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(reply["error"].as_str().unwrap().contains("Layanan AI"), "{reply}");

        crate::agent::testing::use_ai(&a.state.db, |_| crate::agent::testing::text("nothing")).await;
        let (status, reply) = a.call("POST", &retest, Value::Null).await;
        assert_eq!((status, &reply["retest_state"]), (StatusCode::ACCEPTED, &json!("running")));
    }

    #[tokio::test]
    async fn retest_waits_for_the_running_scan() {
        let a = app();
        let patch = proposed_patch(&a).await;
        let db = &a.state.db;
        db.update_patch_status(patch, "applied", None, None).unwrap();
        crate::agent::testing::use_ai(db, |_| crate::agent::testing::text("nothing")).await;
        let old = db.get_finding_patch(patch).unwrap().unwrap().exploration_id;
        let site = db.website_id_of_task(old).unwrap();
        let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        db.update_task_status(scan, "running").unwrap();
        let (status, reply) = a.call("POST", &format!("/patches/{patch}/retest"), Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(reply["error"].as_str().unwrap().contains("Tunggu"), "{reply}");
    }

    #[tokio::test]
    async fn pending_approvals_are_per_scan() {
        let a = app();
        let mut scans = vec![];
        for url in ["http://a.id", "http://b.id"] {
            let site = a.add(json!({"name": url, "url": url})).await;
            let scan = a.state.db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
            a.state.db.create_pending_approval(Some(scan), "worker-1", "bash_exec", "{}", "r").unwrap();
            scans.push((site, scan));
        }
        let (site, scan) = scans[0];
        let own = a.get(&format!("/intercept/pending?task_id={scan}")).await["pending"].clone();
        assert_eq!((own.as_array().unwrap().len(), &own[0]["exploration_id"]), (1, &json!(scan)));
        assert_eq!(a.get("/intercept/pending").await["pending"].as_array().unwrap().len(), 2);
        assert_eq!(a.get(&format!("/websites/{site}")).await["website"]["last_scan"]["pending_approvals"], 1);

        a.state.db.decide_pending_approval(own[0]["id"].as_i64().unwrap(), true, "operator", None).unwrap();
        assert_eq!(a.get(&format!("/intercept/pending?task_id={scan}")).await["pending"], json!([]));
        let history = a.get(&format!("/intercept/pending?task_id={scan}&all=true")).await;
        assert_eq!(history["pending"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn scan_reports_applied_patches() {
        let a = app();
        let applied = proposed_patch(&a).await;
        let p = a.state.db.get_finding_patch(applied).unwrap().unwrap();
        a.state.db
            .create_finding_patch(p.finding_id, p.exploration_id, "x.js", "r", "a", "b", "d", "a", "b")
            .unwrap();
        a.state.db.update_patch_status(applied, "applied", None, None).unwrap();
        let scan = a.get("/websites").await["websites"][0]["last_scan"].clone();
        assert_eq!(scan["applied_patches"], 1);
    }

    #[tokio::test]
    async fn scan_reports_how_far_its_fixes_are() {
        let a = app();
        let applied = proposed_patch(&a).await;
        let p = a.state.db.get_finding_patch(applied).unwrap().unwrap();
        let scan = p.exploration_id;
        let more = |name: &str| {
            let id = a.state.db.create_finding(scan, None, name, "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
            a.state.db.enqueue_fix(id).unwrap();
            id
        };
        let fixes = || async { a.get("/websites").await["websites"][0]["last_scan"]["fixes"].clone() };
        a.state.db.enqueue_fix(p.finding_id).unwrap();
        let (waiting, dismissed) = (more("a"), more("b"));
        a.state.db.update_finding_status(dismissed, "ignored", None).unwrap();
        assert_eq!(fixes().await, json!({"total": 2, "ready": 0, "failed": 0, "pending": 2, "retesting": 0}));
        let first = a.state.db.next_fix(scan).unwrap().unwrap();
        a.state.db.finish_fix(first.id, Ok(())).unwrap();
        let second = a.state.db.next_fix(scan).unwrap().unwrap();
        assert_eq!(second.finding_id, waiting);
        a.state.db.finish_fix(second.id, Err("x".into())).unwrap();
        a.state.db.update_patch_status(applied, "applied", None, None).unwrap();
        a.state.db.begin_retest(applied).unwrap();
        assert_eq!(fixes().await, json!({"total": 2, "ready": 1, "failed": 1, "pending": 0, "retesting": 1}));
    }

    #[tokio::test]
    async fn deep_links_open_the_app() {
        let a = app();
        let ui = a.dir.path().join("ui");
        std::fs::create_dir(&ui).unwrap();
        std::fs::write(ui.join("index.html"), "<app-root>").unwrap();
        std::fs::write(ui.join("main.js"), "x").unwrap();
        let router = build_router(a.state.clone(), Some(ui));
        let get = |path: &'static str| router.clone().oneshot(Request::get(path).body(Body::empty()).unwrap());

        for path in ["/", "/website/3/scan/5/temuan", "/pengaturan?tab=ai"] {
            let res = get(path).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{path}");
            assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/html"), "{path}");
            assert_eq!(res.headers()["cache-control"], "no-cache", "{path}");
            assert_eq!(res.into_body().collect().await.unwrap().to_bytes(), "<app-root>");
        }
        let script = get("/main.js").await.unwrap();
        assert_eq!(script.status(), StatusCode::OK);
        assert!(script.headers().get("cache-control").is_none());
        assert_eq!(get("/main-lama.js").await.unwrap().status(), StatusCode::NOT_FOUND);

        let (status, body) = a.call("GET", "/tidak-ada", Value::Null).await;
        assert_eq!((status, &body["error"]), (StatusCode::NOT_FOUND, &json!("Alamat API tidak dikenal.")));
        assert_eq!(get("/api/tidak-ada").await.unwrap().status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn saved_ssh_secret_only_for_same_server() {
        let a = app();
        let ssh = |host: &str, secret: &str| {
            json!({"host": host, "port": 1, "username": "u", "secret": secret, "app_root_path": "/srv"})
        };
        let id = a.add(json!({"name": "A", "url": "http://a.id", "ssh": ssh("127.0.0.1", "RAHASIA")})).await;
        let check = |host: &str| json!({"website_id": id, "ssh": ssh(host, "")});
        let (_, other) = a.call("POST", "/code-source/check", check("127.0.0.2")).await;
        assert_eq!(other["ok"], false);
        assert!(other["message"].as_str().unwrap().contains("Isi ulang sandi"), "{other}");
        let (_, same) = a.call("POST", "/code-source/check", check("127.0.0.1")).await;
        assert!(!same["message"].as_str().unwrap().contains("sandi"), "{same}");

        // Saving follows the same rule: the old secret never goes to another server.
        let path = format!("/websites/{id}/ssh");
        let (status, body) = a.call("PUT", &path, ssh("127.0.0.2", "")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(a.state.db.get_website_ssh(id).unwrap().unwrap().host, "127.0.0.1");
        assert_eq!(a.call("PUT", &path, ssh("127.0.0.1", "")).await.0, StatusCode::OK);
        assert_eq!(a.state.db.get_website_ssh(id).unwrap().unwrap().secret, "RAHASIA");
    }

    #[tokio::test]
    async fn saved_ai_key_only_for_same_server() {
        let a = app();
        let service = |url: &str, format: &str, key: &str| {
            json!({"name": "S", "format": format, "base_url": url, "model": "m", "api_key": key})
        };
        let (home, other) = ("http://127.0.0.1:1/v1", "http://127.0.0.2:1/v1");
        let (_, made) = a.call("POST", "/llm/profiles", service(home, "openai", "RAHASIA")).await;
        let path = format!("/llm/profiles/{}", made["profile"]["id"]);
        let stored = || {
            let p = a.state.db.list_llm_profiles().unwrap().remove(0);
            (p.base_url, p.api_key)
        };

        let models = |url: &str| json!({"format": "openai", "base_url": url, "profile_name": "S"});
        let (status, body) = a.call("POST", "/llm/models", models(other)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("Isi ulang kunci API"), "{body}");
        let (_, body) = a.call("POST", "/llm/models", models(home)).await;
        assert!(!body["error"].as_str().unwrap().contains("kunci"), "{body}");

        for (method, path) in [("PUT", path.as_str()), ("POST", "/llm/profiles")] {
            for url in [other, "http://127.0.0.1:2/v1", "https://127.0.0.1:1/v1", ""] {
                let (status, body) = a.call(method, path, service(url, "openai", "")).await;
                assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {url}: {body}");
            }
            assert_eq!(stored(), (home.to_string(), "RAHASIA".to_string()));
        }
        // Another path or format on the same server keeps the key; a new key may go anywhere.
        assert_eq!(a.call("PUT", &path, service("http://127.0.0.1:1", "openai-responses", "")).await.0, StatusCode::OK);
        assert_eq!(stored().1, "RAHASIA");
        assert_eq!(a.call("PUT", &path, service(other, "openai", "BARU")).await.0, StatusCode::OK);
        assert_eq!(stored(), (other.to_string(), "BARU".to_string()));
        // Ollama asks for no key, so the old one is dropped instead of being sent along.
        assert_eq!(a.call("PUT", &path, service("http://127.0.0.1:11434", "ollama", "")).await.0, StatusCode::OK);
        assert_eq!(stored().1, "");
        assert_eq!(a.state.db.list_llm_profiles().unwrap()[0].api_key_hint, "");
    }

    #[tokio::test]
    async fn language_is_saved_and_changes_messages() {
        let a = app();
        assert_eq!(a.get("/language").await["language"], "id");
        assert_eq!(a.call("GET", "/tasks/999", Value::Null).await.1["error"], "Scan tidak ditemukan.");

        let (status, body) = a.call("PUT", "/language", json!({"language": "en"})).await;
        assert_eq!((status, &body["language"]), (StatusCode::OK, &json!("en")));
        assert_eq!(a.get("/language").await["language"], "en");
        assert_eq!(a.call("GET", "/tasks/999", Value::Null).await.1["error"], "Scan not found.");
        assert_eq!(a.call("GET", "/websites/999", Value::Null).await.1["error"], "Website not found.");
        let (_, bad) = a.call("POST", "/websites", json!({"name": "x", "url": "abc"})).await;
        assert!(bad["error"].as_str().unwrap().contains("Start it with http://"), "{bad}");
        let skills = a.get("/skills").await["skills"].to_string();
        assert!(skills.contains("Objective:") && !skills.contains("Tujuan:"));

        assert_eq!(a.call("PUT", "/language", json!({"language": "fr"})).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(a.get("/language").await["language"], "en");
        a.call("PUT", "/language", json!({"language": "id"})).await;
        assert!(a.get("/skills").await["skills"].to_string().contains("Tujuan:"));
    }

    #[tokio::test]
    async fn language_survives_a_restart() {
        let a = app();
        a.call("PUT", "/language", json!({"language": "en"})).await;
        crate::i18n::set_current(crate::i18n::Lang::Id);
        crate::bootstrap_runtime(&a.state.cfg).unwrap();
        assert_eq!(crate::i18n::current(), crate::i18n::Lang::En);
    }

    #[tokio::test]
    async fn owner_can_finish_a_scan() {
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let body = json!({"title": "S", "goal": "g", "scan_type": "web-owasp"});
        let (status, reply) = a.call("POST", &format!("/websites/{site}/scans"), body.clone()).await;
        assert_eq!(status, StatusCode::CREATED);
        let scan = reply["task"]["id"].as_i64().unwrap();

        // A second scan is refused before anything is saved.
        let (status, reply) = a.call("POST", &format!("/websites/{site}/scans"), body).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(reply["error"], format!("Scan #{scan} website ini masih berjalan."));
        assert_eq!(a.get(&format!("/websites/{site}")).await["scans"].as_array().unwrap().len(), 1);

        let (status, reply) = a.call("POST", &format!("/tasks/{scan}/finish"), Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        assert_eq!((&reply["task"]["status"], &reply["task"]["end_reason"]), (&json!("achieved"), &json!("owner")));
        assert_eq!(a.call("POST", &format!("/tasks/{scan}/finish"), Value::Null).await.0, StatusCode::CONFLICT);
        assert_eq!(a.call("POST", "/tasks/99/finish", Value::Null).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn pause_only_stops_a_running_scan() {
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let body = json!({"title": "S", "goal": "g", "scan_type": "web-owasp", "auto_start": false});
        let scan = a.call("POST", &format!("/websites/{site}/scans"), body).await.1["task"]["id"].as_i64().unwrap();
        let pause = format!("/tasks/{scan}/pause");
        assert_eq!(a.call("POST", &pause, Value::Null).await.0, StatusCode::CONFLICT);
        assert_eq!(a.call("POST", &format!("/tasks/{scan}/start"), Value::Null).await.0, StatusCode::OK);
        assert_eq!(a.call("POST", &pause, Value::Null).await.0, StatusCode::OK);
        a.state.db.update_task_status(scan, "achieved").unwrap();
        assert_eq!(a.call("POST", &pause, Value::Null).await.0, StatusCode::CONFLICT);
        assert_eq!(a.state.db.get_task(scan).unwrap().unwrap().status, "achieved");
        for action in ["start", "pause"] {
            assert_eq!(a.call("POST", &format!("/tasks/99/{action}"), Value::Null).await.0, StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn static_leads_endpoint_lists_map_and_leads() {
        use crate::foxguard::normalize::{FactSeed, LeadSeed, Seeds};
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let scan = a.state.db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let seeds = Seeds {
            map_fact: FactSeed {
                summary: "34 route; 8 tanpa penjaga".into(),
                detail: "GET /api/admin/users (server.js:1)".into(),
            },
            leads: vec![
                LeadSeed {
                    summary: "route".into(),
                    vuln_class: "otorisasi".into(),
                    route: Some("GET /api/admin/users".into()),
                    file: "server.js".into(),
                    line: 1,
                    rule_id: "missing-guard".into(),
                    severity: "HIGH".into(),
                },
                LeadSeed {
                    summary: "md5".into(),
                    vuln_class: "kripto-lemah".into(),
                    route: None,
                    file: "db.js".into(),
                    line: 3,
                    rule_id: "js/x".into(),
                    severity: "MEDIUM".into(),
                },
            ],
        };
        crate::foxguard::seed_into_graph(&a.state.db, scan, &seeds).unwrap();

        let body = a.get(&format!("/tasks/{scan}/static-leads")).await;
        assert_eq!(body["leads"].as_array().unwrap().len(), 2, "{body}");
        assert_eq!(body["counts"]["total"], 2);
        assert_eq!(body["counts"]["belum_terbukti"], 2);
        assert!(body["map"]["summary"].as_str().unwrap().contains("tanpa penjaga"));
        let routes: Vec<_> = body["leads"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["rule_id"] == "missing-guard")
            .collect();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0]["status"], "belum_terbukti");
        assert_eq!(routes[0]["route"], "GET /api/admin/users");
    }

    #[tokio::test]
    async fn fixes_are_asked_for_and_shown() {
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let scan = a.state.db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let finding = a.state.db.create_finding(scan, None, "x", "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
        let list = format!("/findings?task_id={scan}");
        let ask = format!("/findings/{finding}/fix");
        assert_eq!(a.get(&list).await["findings"][0]["fix"], Value::Null);
        assert_eq!(a.call("POST", "/findings/99/fix", Value::Null).await.0, StatusCode::NOT_FOUND);
        let (status, reply) = a.call("POST", &ask, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(reply["error"].as_str().unwrap().contains("Sumber kode"), "{reply}");

        // Setting the code folder starts the queue of the newest scan.
        assert_eq!(a.call("POST", &format!("/tasks/{scan}/fixes/pause"), Value::Null).await.0, StatusCode::OK);
        let folder = json!({"app_root_path": a.folder()});
        assert_eq!(a.call("PUT", &format!("/websites/{site}/local-code"), folder.clone()).await.0, StatusCode::OK);
        assert_eq!(a.get(&list).await["findings"][0]["fix"]["state"], "queued");
        let (status, reply) = a.call("POST", &ask, Value::Null).await;
        assert_eq!((status, &reply["fix"]["state"]), (StatusCode::ACCEPTED, &json!("queued")));

        // Without an AI service the reason is kept, and saving the folder again changes nothing.
        assert_eq!(a.call("POST", &format!("/tasks/{scan}/fixes/resume"), Value::Null).await.0, StatusCode::OK);
        crate::agent::testing::until("the fix fails", || a.state.db.list_fix_jobs(scan).unwrap()[0].state == "failed").await;
        assert_eq!(a.call("PUT", &format!("/websites/{site}/local-code"), folder).await.0, StatusCode::OK);
        let fix = &a.get(&list).await["findings"][0]["fix"];
        assert_eq!(fix["state"], "failed");
        assert!(!fix["error"].as_str().unwrap().is_empty());
        assert_eq!(a.call("POST", "/tasks/99/fixes/pause", Value::Null).await.0, StatusCode::NOT_FOUND);
    }

    /// Two proposals for the same line: confirming one prepares the other again.
    #[tokio::test]
    async fn overlapping_proposal_is_prepared_again() {
        use crate::agent::testing::{tool, until, use_ai};
        let a = app();
        let first = proposed_patch(&a).await;
        let db = &a.state.db;
        let scan = db.get_finding_patch(first).unwrap().unwrap().exploration_id;
        let finding = db.create_finding(scan, None, "y", "xss", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
        let old = db.create_finding_patch(finding, scan, "server.js", "r", "a = 1\n", "a = 3\n", "d", "a = 1", "a = 3").unwrap().id;
        use_ai(db, |_| tool("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 2", "replace_block": "a = 4"}))).await;

        assert_eq!(a.call("POST", &format!("/patches/{first}/apply"), Value::Null).await.0, StatusCode::OK);
        until("a new proposal is there", || db.list_fix_jobs(scan).unwrap().iter().any(|j| j.finding_id == finding && j.state == "ready")).await;
        let patches = a.get(&format!("/findings/{finding}/patches")).await["patches"].clone();
        assert_eq!((&patches[0]["status"], &patches[0]["stale"], &patches[0]["replace_block"]), (&json!("proposed"), &json!(false), &json!("a = 4")));
        assert_eq!((&patches[1]["id"], &patches[1]["stale"]), (&json!(old), &json!(true)));
        assert_eq!(std::fs::read_to_string(a.dir.path().join("server.js")).unwrap(), "a = 2\n", "the new proposal waits for a click");
        let (status, reply) = a.call("POST", &format!("/patches/{old}/apply"), Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT, "{reply}");
    }

    #[tokio::test]
    async fn old_scan_fixes_can_only_be_undone() {
        let a = app();
        let patch = proposed_patch(&a).await;
        let db = &a.state.db;
        let p = db.get_finding_patch(patch).unwrap().unwrap();
        let site = db.website_id_of_task(p.exploration_id).unwrap();
        let apply = format!("/patches/{patch}/apply");
        assert_eq!(a.call("POST", &apply, Value::Null).await.0, StatusCode::OK);
        // A scan that was only created does not count yet.
        let new = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        assert_eq!(a.call("POST", &format!("/patches/{patch}/rollback"), Value::Null).await.0, StatusCode::OK);
        assert_eq!(a.call("POST", &apply, Value::Null).await.0, StatusCode::OK);
        db.update_task_status(new, "paused").unwrap();
        assert_eq!(a.call("POST", &format!("/patches/{patch}/rollback"), Value::Null).await.0, StatusCode::OK);
        for path in [apply, format!("/findings/{}/fix", p.finding_id), format!("/tasks/{}/fixes/resume", p.exploration_id)] {
            let (status, reply) = a.call("POST", &path, Value::Null).await;
            assert_eq!(status, StatusCode::CONFLICT, "{path}");
            assert!(reply["error"].as_str().unwrap().contains("scan lama"), "{reply}");
        }
        assert_eq!(std::fs::read_to_string(a.dir.path().join("server.js")).unwrap(), "a = 1\n");
    }

    #[tokio::test]
    async fn comparison_shows_what_changed() {
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let db = &a.state.db;
        let scan = || db.create_website_scan(site, "S", "", "g", "quick", true, false, false).unwrap().id;
        let finding = |scan, poc| db.create_finding(scan, None, "SQLi", "sqli", "High", "high", "executed-live", "s", poc, "", "").unwrap().id;
        let finish = |scan| {
            db.update_task_status(scan, "achieved").unwrap();
            db.set_task_verification(scan, "done", None).unwrap();
        };
        let old = scan();
        finding(old, "GET /a?q=1");
        let gone = finding(old, "GET /b?q=1");
        let judged = finding(old, "GET /c?q=1");
        db.update_finding_status(judged, "false_positive", None).unwrap();
        finish(old);
        let new = scan();
        let (still, fresh) = (finding(new, "GET /a?q=2"), finding(new, "GET /d?q=1"));
        db.update_task_status(new, "running").unwrap();

        assert_eq!(a.get(&format!("/tasks/{old}/comparison")).await, json!({"base": null, "finished": true, "labels": {}, "gone": []}));
        let path = format!("/tasks/{new}/comparison");
        let during = a.get(&path).await;
        assert_eq!((&during["base"]["id"], &during["finished"], &during["gone"]), (&json!(old), &json!(false), &json!([])));
        assert_eq!(during["labels"], json!({still.to_string(): "still", fresh.to_string(): "new"}));
        finish(new);
        let after = a.get(&path).await;
        let ids: Vec<_> = after["gone"].as_array().unwrap().iter().map(|f| f["id"].clone()).collect();
        assert_eq!((ids, &after["finished"]), (vec![json!(gone)], &json!(true)), "what was judged harmless is not listed");
        assert_eq!(a.get(&format!("/tasks/{new}/report?format=json")).await["comparison"], after);
        assert_eq!(a.call("GET", "/tasks/99/comparison", Value::Null).await.0, StatusCode::NOT_FOUND);
    }

    /// The newest scan relied on the fix, and one of its own proposals was made on top of it.
    #[tokio::test]
    async fn undoing_an_old_fix_checks_the_newest_scan() {
        use crate::agent::testing::{tool, until, use_ai};
        let a = app();
        let patch = proposed_patch(&a).await;
        let db = &a.state.db;
        let old = db.get_finding_patch(patch).unwrap().unwrap().exploration_id;
        let site = db.website_id_of_task(old).unwrap();
        let find = |scan, name: &str, class: &str, poc: &str| db.create_finding(scan, None, name, class, "High", "high", "executed-live", "s", poc, "", "").unwrap().id;
        assert!(db.link_patch(patch, find(old, "SQLi", "sqli", "GET /a?q=1")).unwrap());
        assert_eq!(a.call("POST", &format!("/patches/{patch}/apply"), Value::Null).await.0, StatusCode::OK);
        db.update_task_status(old, "achieved").unwrap();
        let new = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        db.update_task_status(new, "achieved").unwrap();
        let (again, other) = (find(new, "SQLi", "sqli", "GET /a?q=2"), find(new, "XSS", "xss", "GET /b?q=2"));
        let on_top = db.create_finding_patch(other, new, "server.js", "r", "", "", "", "a = 2", "a = 3").unwrap().id;
        db.enqueue_fix(again).unwrap();
        use_ai(db, |_| tool("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 4"}))).await;
        a.state.engine.start_fixer(new);
        until("the fix is known", || db.get_fix_job(again).unwrap().unwrap().note == "restart").await;

        assert_eq!(a.call("POST", &format!("/patches/{patch}/rollback"), Value::Null).await.0, StatusCode::OK);
        let has_fix = |id| db.list_finding_patches(id).unwrap().iter().any(|p| !p.stale && p.replace_block == "a = 4");
        until("both have a new proposal", || has_fix(again) && has_fix(other)).await;
        assert!(db.get_finding_patch(on_top).unwrap().unwrap().stale);
        assert_eq!(db.get_fix_job(again).unwrap().unwrap().note, "");
    }

    #[tokio::test]
    async fn another_code_folder_tries_failed_fixes_again() {
        let a = app();
        let wrong = tempfile::tempdir().unwrap();
        let site = a.add(json!({"name": "A", "url": "http://a.id", "local_code": {"app_root_path": wrong.path().to_string_lossy()}})).await;
        let db = &a.state.db;
        let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let finding = db.create_finding(scan, None, "x", "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
        db.enqueue_fix(finding).unwrap();
        let job = db.next_fix(scan).unwrap().unwrap();
        db.finish_fix(job.id, Err("the code is not here".into())).unwrap();
        db.set_fixes_paused(scan, true).unwrap();
        let state = || db.get_fix_job(finding).unwrap().unwrap().state;
        let save = |folder: String| a.call("PUT", Box::leak(format!("/websites/{site}/local-code").into_boxed_str()), json!({"app_root_path": folder}));
        assert_eq!(save(wrong.path().to_string_lossy().into()).await.0, StatusCode::OK);
        assert_eq!(state(), "failed", "the same folder");
        assert_eq!(save(a.folder()).await.0, StatusCode::OK);
        assert_eq!(state(), "queued");
    }

    /// The same for the application folder on a server.
    #[tokio::test]
    async fn another_server_folder_tries_failed_fixes_again() {
        let a = app();
        let site = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        let ssh = |folder: &str| json!({"host": "10.0.0.5", "port": 22, "username": "u", "auth_type": "password", "secret": "s", "app_root_path": folder});
        let path = format!("/websites/{site}/ssh");
        assert_eq!(a.call("PUT", &path, ssh("/var/www/old")).await.0, StatusCode::OK);
        let db = &a.state.db;
        let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let finding = db.create_finding(scan, None, "x", "sqli", "High", "high", "executed-live", "s", "p", "", "").unwrap().id;
        db.enqueue_fix(finding).unwrap();
        let job = db.next_fix(scan).unwrap().unwrap();
        db.finish_fix(job.id, Err("the code is not here".into())).unwrap();
        db.set_fixes_paused(scan, true).unwrap();
        assert_eq!(a.call("PUT", &path, ssh("/var/www/app")).await.0, StatusCode::OK);
        assert_eq!(db.get_fix_job(finding).unwrap().unwrap().state, "queued");
    }
}
