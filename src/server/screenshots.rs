//! Pictures of websites, taken by the browser agent in the background.

use super::websites::{bad_request, load};
use super::{ApiError, AppState};
use crate::tr;
use axum::{
    extract::{Path as AxumPath, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/websites/{id}/screenshot", get(picture).post(retake))
}

async fn picture(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Response, ApiError> {
    let png = st
        .db
        .get_website_screenshot(id)?
        .ok_or_else(|| ApiError::not_found(tr!("Website ini belum punya gambar.", "This website has no picture yet.")))?;
    Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-cache")], png).into_response())
}

async fn retake(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<StatusCode, ApiError> {
    if load(&st, id)?.url.is_empty() {
        return Err(bad_request(tr!("Isi alamat website ini dulu.", "Enter this website's address first.")));
    }
    start_capture(&st, id);
    Ok(StatusCode::ACCEPTED)
}

pub(super) fn is_pending(st: &AppState, id: i64) -> bool {
    st.screenshot_jobs.lock().unwrap().contains(&id)
}

/// Take the picture in the background, one job per website. A job that finds the
/// address changed takes the new one too, so callers never have to wait or retry.
pub(super) fn start_capture(st: &AppState, id: i64) {
    if !st.screenshot_jobs.lock().unwrap().insert(id) {
        return;
    }
    let st = st.clone();
    tokio::spawn(async move {
        while let Ok(Some(site)) = st.db.get_website(id) {
            if site.url.is_empty() {
                break;
            }
            let result = st.browser.capture(&site.url).await;
            // Held while saving: a new address either makes this save fail or
            // finds the job gone and starts its own.
            let mut jobs = st.screenshot_jobs.lock().unwrap();
            let saved = match result {
                Ok(png) => st.db.save_website_screenshot(id, &site.url, &png),
                Err(e) => st.db.save_website_screenshot_error(id, &site.url, &format!("{e:#}")),
            };
            if let Err(e) = &saved {
                tracing::warn!("could not save the picture of website #{}: {}", id, e);
            }
            if !matches!(saved, Ok(false)) {
                jobs.remove(&id);
                return;
            }
        }
        st.screenshot_jobs.lock().unwrap().remove(&id);
    });
}

/// What a failed capture means for the person who added the website.
pub(super) fn screenshot_reason(url: &str, raw: &str) -> String {
    let has = |parts: &[&str]| parts.iter().any(|p| raw.contains(p));
    if raw.is_empty() {
        String::new()
    } else if has(&["ERR_CONNECTION_", "ERR_ADDRESS_UNREACHABLE"]) {
        tr!(
            "Tidak ada jawaban di {}. Periksa alamat dan nomor port-nya, dan pastikan aplikasinya menyala.",
            "No answer at {}. Check the address and its port number, and that the application is running.",
            url
        )
    } else if has(&["ERR_NAME_NOT_RESOLVED"]) {
        tr!(
            "Nama domain tidak ditemukan. Periksa penulisan alamatnya.",
            "The domain name was not found. Check the spelling of the address."
        )
    } else if has(&["Timeout", "timed out"]) {
        tr!("Website terlalu lama menjawab.", "The website took too long to answer.")
    } else if has(&["npm install"]) {
        tr!(
            "Browser HUNTR belum terpasang. Jalankan npm install di folder browser-agent.",
            "HUNTR's browser is not installed. Run npm install in the browser-agent folder."
        )
    } else if has(&["Node.js", "[browser-agent]"]) {
        tr!(
            "Browser HUNTR tidak bisa menyala. Pastikan Node.js terpasang, lalu lihat baris [browser-agent] pada log.",
            "HUNTR's browser could not start. Make sure Node.js is installed, then see the [browser-agent] lines in the log."
        )
    } else if has(&["unknown route"]) {
        tr!(
            "Browser HUNTR masih versi lama. Tutup HUNTR dan browser-agent, lalu jalankan lagi.",
            "HUNTR's browser is an older version. Close HUNTR and browser-agent, then start them again."
        )
    } else {
        let line: String = raw.lines().next().unwrap_or_default().chars().take(160).collect();
        tr!("Gambar tidak bisa diambil: {}", "The picture could not be taken: {}", line)
    }
}

#[cfg(test)]
mod tests {
    use super::super::websites::tests::{app_with_browser, App};
    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{Request, StatusCode};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::Semaphore;
    use tower::ServiceExt;

    /// Stands in for the browser agent: the "picture" is the requested address.
    #[derive(Clone)]
    struct Sidecar {
        calls: Arc<AtomicUsize>,
        gate: Arc<Semaphore>,
        error: Arc<Mutex<Option<&'static str>>>,
    }

    async fn capture(State(s): State<Sidecar>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
        s.calls.fetch_add(1, Ordering::SeqCst);
        s.gate.acquire().await.unwrap().forget();
        let error = *s.error.lock().unwrap();
        match error {
            Some(error) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error }))),
            None => (StatusCode::OK, Json(json!({ "screenshot_b64": STANDARD.encode(body["url"].as_str().unwrap()) }))),
        }
    }

    async fn setup(permits: usize) -> (App, Sidecar) {
        let sidecar = Sidecar {
            calls: Default::default(),
            gate: Arc::new(Semaphore::new(permits)),
            error: Default::default(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/capture", post(capture))
            .with_state(sidecar.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (app_with_browser(port), sidecar)
    }

    async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
        for _ in 0..250 {
            if done().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never happened: {what}");
    }

    async fn settled(a: &App, id: i64) -> Value {
        until("capture finished", async || a.get(&format!("/websites/{id}")).await["website"]["screenshot_pending"] == false).await;
        a.get(&format!("/websites/{id}")).await["website"].clone()
    }

    async fn picture(a: &App, id: i64) -> (StatusCode, String, Vec<u8>) {
        let req = Request::get(format!("/api/websites/{id}/screenshot")).body(Body::empty()).unwrap();
        let res = a.router.clone().oneshot(req).await.unwrap();
        let kind = res.headers()["content-type"].to_str().unwrap().to_string();
        (res.status(), kind, res.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    #[tokio::test]
    async fn picture_follows_after_adding() {
        let (a, sidecar) = setup(0).await;
        let (status, body) = a.call("POST", "/websites", json!({"name": "A", "url": "http://a.id"})).await;
        assert_eq!((status, &body["website"]["screenshot_pending"]), (StatusCode::CREATED, &json!(true)));
        let id = body["website"]["id"].as_i64().unwrap();
        assert_eq!(picture(&a, id).await.0, StatusCode::NOT_FOUND);

        sidecar.gate.add_permits(1);
        let site = settled(&a, id).await;
        assert_eq!(picture(&a, id).await, (StatusCode::OK, "image/png".into(), b"http://a.id/".to_vec()));
        assert_eq!((&site["has_screenshot"], &site["screenshot_error"]), (&json!(true), &json!("")));
        assert!(site["screenshot_at"].is_string());
        assert_eq!(a.get("/websites").await["websites"][0]["screenshot_pending"], false);
    }

    #[tokio::test]
    async fn dead_site_is_still_saved() {
        let (a, sidecar) = setup(100).await;
        *sidecar.error.lock().unwrap() = Some("page.goto: net::ERR_CONNECTION_REFUSED at http://a.id:3000/\nCall log:");
        let id = a.add(json!({"name": "A", "url": "http://a.id:3000"})).await;
        let site = settled(&a, id).await;
        assert_eq!(site["has_screenshot"], false);
        // The owner may have opened the application at another port, so the address is named.
        assert_eq!(site["screenshot_error"], "Tidak ada jawaban di http://a.id:3000/. Periksa alamat dan nomor port-nya, dan pastikan aplikasinya menyala.");
        // The stored reason is translated when read.
        a.call("PUT", "/language", json!({"language": "en"})).await;
        let site = settled(&a, id).await;
        assert!(site["screenshot_error"].as_str().unwrap().starts_with("No answer at http://a.id:3000/."), "{site}");
    }

    #[tokio::test]
    async fn new_address_wins() {
        let (a, sidecar) = setup(0).await;
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        until("first capture", async || sidecar.calls.load(Ordering::SeqCst) == 1).await;
        let (status, _) = a.call("PUT", &format!("/websites/{id}"), json!({"name": "A", "url": "http://b.id"})).await;
        assert_eq!(status, StatusCode::OK);
        sidecar.gate.add_permits(100);
        settled(&a, id).await;
        assert_eq!(picture(&a, id).await.2, b"http://b.id/");
        assert_eq!(sidecar.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn changing_only_the_name_keeps_the_picture() {
        let (a, sidecar) = setup(1).await;
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        settled(&a, id).await;
        let path = format!("/websites/{id}");
        a.call("PUT", &path, json!({"name": "Baru", "url": "http://a.id/"})).await;
        let site = settled(&a, id).await;
        assert_eq!((&site["name"], &site["has_screenshot"]), (&json!("Baru"), &json!(true)));
        assert_eq!(sidecar.calls.load(Ordering::SeqCst), 1);

        // A new address must not keep showing the old site, even before the new picture arrives.
        let (_, body) = a.call("PUT", &path, json!({"name": "Baru", "url": "http://b.id"})).await;
        assert_eq!((&body["website"]["has_screenshot"], &body["website"]["screenshot_pending"]), (&json!(false), &json!(true)));
        assert_eq!(picture(&a, id).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn failed_retake_keeps_old_picture() {
        let (a, sidecar) = setup(100).await;
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        settled(&a, id).await;
        *sidecar.error.lock().unwrap() = Some("page.goto: Timeout 20000ms exceeded.");
        assert_eq!(a.call("POST", &format!("/websites/{id}/screenshot"), Value::Null).await.0, StatusCode::ACCEPTED);
        let site = settled(&a, id).await;
        assert_eq!((&site["has_screenshot"], &site["screenshot_error"]), (&json!(true), &json!("Website terlalu lama menjawab.")));
        assert_eq!(picture(&a, id).await.2, b"http://a.id/");
    }

    #[tokio::test]
    async fn one_job_per_website() {
        let (a, sidecar) = setup(0).await;
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        for _ in 0..2 {
            assert_eq!(a.call("POST", &format!("/websites/{id}/screenshot"), Value::Null).await.0, StatusCode::ACCEPTED);
        }
        sidecar.gate.add_permits(100);
        settled(&a, id).await;
        assert_eq!(sidecar.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn deleted_site_is_left_alone() {
        let (a, sidecar) = setup(0).await;
        let id = a.add(json!({"name": "A", "url": "http://a.id"})).await;
        until("first capture", async || sidecar.calls.load(Ordering::SeqCst) == 1).await;
        a.call("DELETE", &format!("/websites/{id}"), Value::Null).await;
        sidecar.gate.add_permits(100);
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(sidecar.calls.load(Ordering::SeqCst), 1);
        assert_eq!(picture(&a, id).await.0, StatusCode::NOT_FOUND);
        assert_eq!(a.call("POST", &format!("/websites/{id}/screenshot"), Value::Null).await.0, StatusCode::NOT_FOUND);
    }
}
