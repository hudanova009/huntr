//! Serve the Angular UI and read playbooks from bytes embedded in the exe, so the
//! single-exe needs no `web/dist` or `skills/` folder beside it (spec §5). Only
//! compiled under the `packaged` feature. The assets are read from memory, never
//! unpacked to disk.

use axum::{
    body::Body,
    extract::Request,
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use rust_embed::RustEmbed;
use std::collections::BTreeMap;

use crate::db::{parse_playbook, Playbook};
use crate::i18n::Lang;

#[derive(RustEmbed)]
#[folder = "web/dist/web/browser"]
struct WebAssets;

#[derive(RustEmbed)]
#[folder = "skills"]
struct SkillAssets;

/// A `Router` that serves the embedded Angular bundle with the same SPA rule as
/// the disk `ui_service`: an existing file is served with its MIME type; a
/// missing path whose last segment contains a `.` is 404 (so an old page notices
/// an update); any other path returns `index.html`.
pub fn embedded_ui_router() -> Router {
    Router::new().fallback(serve_embedded)
}

async fn serve_embedded(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    if let Some(resp) = asset_response(path) {
        return resp;
    }
    // Not an existing file. A dotted last segment is a missing asset → 404 (so an
    // old page notices an update); anything else is an SPA deep link → index.html.
    let last = path.rsplit('/').next().unwrap_or("");
    if last.contains('.') {
        return StatusCode::NOT_FOUND.into_response();
    }
    asset_response("index.html").unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
}

/// An existing embedded file as a response, or `None` if there is no such file.
fn asset_response(path: &str) -> Option<Response> {
    let path = if path.is_empty() { "index.html" } else { path };
    let file = WebAssets::get(path)?;
    let mime = file.metadata.mimetype();
    let ctype = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let mut resp = (
        [(header::CONTENT_TYPE, ctype)],
        Body::from(file.data.into_owned()),
    )
        .into_response();
    if mime.starts_with("text/html") {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        );
    }
    Some(resp)
}

/// Built-in playbooks of one language, read from the embedded `skills/<lang>/`
/// bundle — same shape `read_playbooks` returns from disk.
pub fn embedded_playbooks(lang: Lang) -> BTreeMap<String, Playbook> {
    let mut out = BTreeMap::new();
    let prefix = format!("{}/", lang.code());
    for rel in SkillAssets::iter() {
        let Some(name) = rel.strip_prefix(&prefix) else { continue };
        // Only direct `.md` children of the language folder, like the disk reader.
        if name.contains('/') || !name.ends_with(".md") {
            continue;
        }
        let Some(file) = SkillAssets::get(&rel) else { continue };
        let slug = name.trim_end_matches(".md");
        let raw = String::from_utf8_lossy(&file.data);
        out.insert(slug.to_string(), parse_playbook(slug, &raw, lang));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::Request as HttpRequest;
    use std::collections::BTreeSet;
    use tower::ServiceExt;

    async fn fetch(path: &str) -> (StatusCode, Vec<u8>) {
        let resp = embedded_ui_router()
            .oneshot(HttpRequest::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec();
        (status, body)
    }

    #[tokio::test]
    async fn embedded_index_is_served_for_a_spa_path() {
        let (status, body) = fetch("/website/3/scan/5").await;
        assert_eq!(status, StatusCode::OK);
        let index = WebAssets::get("index.html").unwrap().data.into_owned();
        assert_eq!(body, index, "a deep link must return the embedded index.html");
    }

    #[tokio::test]
    async fn missing_dotted_asset_is_404() {
        let (status, _) = fetch("/does-not-exist.js").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[test]
    fn embedded_playbooks_match_the_skills_folder() {
        for lang in [Lang::Id, Lang::En] {
            let embedded: BTreeSet<String> = embedded_playbooks(lang).into_keys().collect();
            let dir = std::path::Path::new("skills").join(lang.code());
            let disk: BTreeSet<String> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().is_some_and(|x| x == "md") {
                        p.file_stem().and_then(|s| s.to_str()).map(String::from)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                embedded, disk,
                "embedded playbooks for {} must match skills/{}",
                lang.code(),
                lang.code()
            );
        }
    }
}
