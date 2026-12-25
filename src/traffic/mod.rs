use crate::db::{Database, TrafficExchangeRecord};
use crate::tr;
use anyhow::{anyhow, Result};
use bytes::Bytes;
use chrono::Utc;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

/// Content-addressed traffic + evidence store + recording HTTP proxy.
#[derive(Clone)]
pub struct TrafficManager {
    db: Database,
    blob_dir: PathBuf,
    evidence_dir: PathBuf,
    client: reqwest::Client,
}

impl TrafficManager {
    pub fn new(db: Database, blob_dir: PathBuf, evidence_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&blob_dir)?;
        fs::create_dir_all(&evidence_dir)?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            db,
            blob_dir,
            evidence_dir,
            client,
        })
    }

    pub fn write_blob(&self, data: &[u8]) -> Result<String> {
        let mut h = Sha256::new();
        h.update(data);
        let hash = hex::encode(h.finalize());
        let sub = self.blob_dir.join(&hash[..2]);
        fs::create_dir_all(&sub)?;
        let path = sub.join(format!("{}.bin", hash));
        if !path.exists() {
            fs::write(&path, data)?;
        }
        Ok(hash)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>> {
        if hash.len() < 4 {
            return Ok(Vec::new());
        }
        let path = self.blob_dir.join(&hash[..2]).join(format!("{}.bin", hash));
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(fs::read(path)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_exchange(
        &self,
        task_id: Option<i64>,
        method: &str,
        url: &str,
        status_code: i32,
        content_type: &str,
        req_head: &str,
        resp_head: &str,
        req_body: &[u8],
        resp_body: &[u8],
        duration_ms: i64,
    ) -> Result<TrafficExchangeRecord> {
        let id = Uuid::new_v4().to_string();
        let req_hash = self.write_blob(req_body)?;
        let resp_hash = self.write_blob(resp_body)?;
        let host = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let rec = TrafficExchangeRecord {
            id,
            task_id,
            method: method.to_string(),
            url: url.to_string(),
            host,
            status_code,
            content_type: content_type.to_string(),
            req_head: req_head.to_string(),
            resp_head: resp_head.to_string(),
            req_hash,
            resp_hash,
            req_len: req_body.len() as i64,
            resp_len: resp_body.len() as i64,
            duration_ms,
            captured_at: Utc::now().to_rfc3339(),
        };
        self.db.save_traffic_exchange(&rec)?;
        Ok(rec)
    }

    /// Bind a recorded traffic exchange to a finding, archiving bodies into `evidence_dir`
    /// and verifying the verbatim evidence quote against response head + body.
    pub fn bind_evidence_with_quote(
        &self,
        finding_id: i64,
        traffic_id: &str,
        quote: &str,
    ) -> Result<bool> {
        let ex = self
            .db
            .get_traffic_exchange(traffic_id)?
            .ok_or_else(|| anyhow!(tr!("Rekaman '{}' tidak ditemukan.", "Recording '{}' not found.", traffic_id)))?;

        let req_bytes = self.read_blob(&ex.req_hash)?;
        let resp_bytes = self.read_blob(&ex.resp_hash)?;

        // Persist immutable copy under evidence_dir
        let ev_sub = self.evidence_dir.join(&ex.resp_hash[..2.min(ex.resp_hash.len())]);
        fs::create_dir_all(&ev_sub)?;
        if !ex.resp_hash.is_empty() {
            let _ = fs::write(ev_sub.join(format!("{}.bin", ex.resp_hash)), &resp_bytes);
        }

        // Check verbatim quote match (against response head or decoded UTF-8 body)
        let resp_text = String::from_utf8_lossy(&resp_bytes);
        let req_text = String::from_utf8_lossy(&req_bytes);
        let verified = if quote.trim().is_empty() {
            true
        } else {
            ex.resp_head.contains(quote)
                || resp_text.contains(quote)
                || ex.req_head.contains(quote)
                || req_text.contains(quote)
        };

        let snapshot_id = format!("ev_{}", &ex.id[..8.min(ex.id.len())]);
        self.db
            .bind_finding_evidence(finding_id, &snapshot_id, &ex, quote, verified)?;
        Ok(verified)
    }

    /// Replay a recorded traffic exchange and store the fresh response.
    pub async fn replay(&self, traffic_id: &str) -> Result<TrafficExchangeRecord> {
        let ex = self
            .db
            .get_traffic_exchange(traffic_id)?
            .ok_or_else(|| anyhow!(tr!("Rekaman '{}' tidak ditemukan.", "Recording '{}' not found.", traffic_id)))?;
        let req_body = self.read_blob(&ex.req_hash)?;
        let method = reqwest::Method::from_bytes(ex.method.as_bytes())?;
        let mut builder = self.client.request(method, &ex.url).body(req_body.clone());
        for line in ex.req_head.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                if !k.eq_ignore_ascii_case("host") && !k.eq_ignore_ascii_case("content-length") {
                    builder = builder.header(k, v.trim());
                }
            }
        }
        let start = Instant::now();
        let resp = builder.send().await?;
        let status = resp.status().as_u16() as i32;
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let mut resp_head = format!("HTTP/1.1 {}\r\n", resp.status());
        for (k, v) in resp.headers() {
            resp_head.push_str(&format!("{}: {}\r\n", k, v.to_str().unwrap_or("")));
        }
        let resp_bytes = resp.bytes().await?;
        let dur = start.elapsed().as_millis() as i64;
        self.record_exchange(
            ex.task_id,
            &ex.method,
            &ex.url,
            status,
            &ct,
            &ex.req_head,
            &resp_head,
            &req_body,
            &resp_bytes,
            dur,
        )
    }

    /// Run the HTTP recording proxy server (default `:8788`).
    pub async fn serve_proxy(self, addr: &str) -> Result<()> {
        let listener = TcpListener::bind(addr).await?;
        tracing::info!("Recording HTTP proxy listening on http://{}", addr);
        loop {
            let (stream, _) = listener.accept().await?;
            let io = TokioIo::new(stream);
            let mgr = self.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let mgr = mgr.clone();
                    async move { mgr.handle_proxy_request(req).await }
                });
                if let Err(e) = http1::Builder::new()
                    .preserve_header_case(true)
                    .serve_connection(io, svc)
                    .await
                {
                    tracing::debug!("proxy connection closed: {}", e);
                }
            });
        }
    }

    async fn handle_proxy_request(
        &self,
        req: Request<Incoming>,
    ) -> std::result::Result<Response<Full<Bytes>>, hyper::Error> {
        if req.method() == Method::CONNECT {
            return Ok(Response::builder()
                .status(StatusCode::NOT_IMPLEMENTED)
                .body(Full::new(Bytes::from(
                    "HTTPS CONNECT tunneling requires explicit CA MITM; use HUNTR web_fetch/raw_http tools for full TLS capture",
                )))
                .unwrap());
        }
        let method = req.method().as_str().to_string();
        let uri = req.uri().to_string();
        let target_url = if uri.starts_with("http://") || uri.starts_with("https://") {
            uri
        } else if let Some(host) = req.headers().get("host").and_then(|v| v.to_str().ok()) {
            format!("http://{}{}", host, uri)
        } else {
            return Ok(Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .body(Full::new(Bytes::from("Missing Host header")))
                .unwrap());
        };

        let task_id = req
            .headers()
            .get("x-huntr-task-id")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<i64>().ok());

        let mut req_head = format!("{} {} HTTP/1.1\r\n", method, target_url);
        let req_method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut out_req = self.client.request(req_method, &target_url);
        for (k, v) in req.headers() {
            let val = v.to_str().unwrap_or("");
            req_head.push_str(&format!("{}: {}\r\n", k, val));
            if !k.as_str().eq_ignore_ascii_case("proxy-connection")
                && !k.as_str().eq_ignore_ascii_case("host")
            {
                out_req = out_req.header(k.as_str(), val);
            }
        }
        let req_body = req.into_body().collect().await?.to_bytes();
        let start = Instant::now();
        match out_req.body(req_body.clone()).send().await {
            Ok(resp) => {
                let status = resp.status();
                let ct = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let mut resp_head = format!("HTTP/1.1 {}\r\n", status);
                let mut builder = Response::builder().status(status.as_u16());
                for (k, v) in resp.headers() {
                    let val = v.to_str().unwrap_or("");
                    resp_head.push_str(&format!("{}: {}\r\n", k, val));
                    if !k.as_str().eq_ignore_ascii_case("transfer-encoding") {
                        builder = builder.header(k.as_str(), val);
                    }
                }
                let body_bytes = resp.bytes().await.unwrap_or_default();
                let dur = start.elapsed().as_millis() as i64;
                let _ = self.record_exchange(
                    task_id,
                    &method,
                    &target_url,
                    status.as_u16() as i32,
                    &ct,
                    &req_head,
                    &resp_head,
                    &req_body,
                    &body_bytes,
                    dur,
                );
                Ok(builder.body(Full::new(body_bytes)).unwrap())
            }
            Err(e) => Ok(Response::builder()
                .status(StatusCode::BAD_GATEWAY)
                .body(Full::new(Bytes::from(format!("Upstream error: {}", e))))
                .unwrap()),
        }
    }
}
