use crate::poc::Sent;
use crate::security::intercept::own_ports;
use crate::tr;
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrowserState {
    pub active: bool,
    pub url: String,
    pub title: String,
    pub takeover: bool,
    #[serde(default)]
    pub headed: bool,
    pub actions: Vec<Value>,
    pub network: Vec<Value>,
    pub screenshot_b64: String,
}

#[derive(Clone)]
pub struct BrowserClient {
    port: u16,
    base_url: String,
    client: Client,
    sidecar_dir: PathBuf,
    /// The Node binary to launch. `None` uses `node` from PATH (default build);
    /// the packaged build passes the extracted bundle's `node.exe`.
    node_exe: Option<PathBuf>,
    spawn_lock: Arc<Mutex<()>>,
}

impl BrowserClient {
    pub fn new(port: u16, sidecar_dir: PathBuf, node_exe: Option<PathBuf>) -> Result<Self> {
        let client = Client::builder().timeout(Duration::from_secs(45)).build()?;
        Ok(Self {
            port,
            base_url: format!("http://127.0.0.1:{}", port),
            client,
            sidecar_dir,
            node_exe,
            spawn_lock: Arc::new(Mutex::new(())),
        })
    }

    pub async fn ensure_running(&self) -> Result<()> {
        if self.is_healthy().await {
            return Ok(());
        }
        let _guard = self.spawn_lock.lock().await;
        if self.is_healthy().await {
            return Ok(());
        }
        let script = self.sidecar_dir.join("server.mjs");
        if !script.exists() {
            return Err(anyhow!(tr!(
                "Browser HUNTR tidak ditemukan di {}.",
                "HUNTR's browser was not found at {}.",
                script.display()
            )));
        }
        // Most common setup failure: dependencies never installed. Catch it before
        // spawning node so the error names the cause and the fix instead of a vague
        // "did not become ready" after a 7-second timeout.
        if !self.sidecar_dir.join("node_modules").exists() {
            return Err(anyhow!(tr!(
                "Browser HUNTR belum terpasang. Jalankan `npm install` di folder {}, lalu coba lagi.",
                "HUNTR's browser is not installed. Run `npm install` in {}, then try again.",
                self.sidecar_dir.display()
            )));
        }
        tracing::info!(
            "Spawning Playwright browser-agent sidecar from {} on port {}",
            self.sidecar_dir.display(),
            self.port
        );
        let mut cmd = match &self.node_exe {
            Some(node) => Command::new(node),
            None => Command::new("node"),
        };
        cmd.arg("server.mjs")
            .current_dir(&self.sidecar_dir)
            .env("HUNTR_BROWSER_PORT", self.port.to_string())
            .env("HUNTR_OWN_PORTS", own_ports().iter().map(u16::to_string).collect::<Vec<_>>().join(","))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        crate::pack::spawn::hidden(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!(tr!("Browser HUNTR tidak bisa dijalankan ({}). Pastikan Node.js terpasang.", "HUNTR's browser could not start ({}). Make sure Node.js is installed.", e)))?;

        // Forward the sidecar's stderr to our log so startup crashes (missing
        // browser, module load errors, …) are visible instead of swallowed.
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::warn!("[browser-agent] {}", line);
                }
            });
        }

        for _ in 0..30 {
            if self.is_healthy().await {
                tracing::info!("Playwright browser-agent ready on {}", self.base_url);
                return Ok(());
            }
            // If the process already exited, stop waiting and say so.
            if let Ok(Some(status)) = child.try_wait() {
                return Err(anyhow!(tr!(
                    "Browser HUNTR berhenti sebelum siap ({}). Sebabnya ada di baris [browser-agent] pada log.",
                    "HUNTR's browser stopped before it was ready ({}). See the [browser-agent] lines in the log.",
                    status
                )));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err(anyhow!(tr!(
            "Browser HUNTR tidak kunjung siap di {}. Sebabnya ada di baris [browser-agent] pada log.",
            "HUNTR's browser did not become ready on {}. See the [browser-agent] lines in the log.",
            self.base_url
        )))
    }

    pub async fn is_healthy(&self) -> bool {
        self.client
            .get(format!("{}/health", self.base_url))
            .timeout(Duration::from_millis(800))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    async fn post_json(&self, path: &str, body: Value) -> Result<Value> {
        self.ensure_running().await?;
        let resp = self
            .client
            .post(format!("{}{}", self.base_url, path))
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        let val: Value = resp.json().await.unwrap_or(json!({}));
        if !status.is_success() {
            let err_msg = val
                .get("error")
                .and_then(|e| e.as_str())
                .unwrap_or("browser error");
            return Err(anyhow!("Browser HTTP {}: {}", status, err_msg));
        }
        Ok(val)
    }

    /// PNG of a page as a new visitor sees it, without touching any scan's session.
    pub async fn capture(&self, url: &str) -> Result<Vec<u8>> {
        let reply = self.post_json("/capture", json!({ "url": url })).await?;
        let picture = STANDARD.decode(reply["screenshot_b64"].as_str().unwrap_or_default())?;
        if picture.is_empty() {
            return Err(anyhow!("empty picture"));
        }
        Ok(picture)
    }

    pub async fn navigate(&self, task_id: i64, url: &str) -> Result<Value> {
        self.post_json("/navigate", json!({ "task_id": task_id, "url": url }))
            .await
    }

    pub async fn navigate_operator(&self, task_id: i64, url: &str) -> Result<Value> {
        self.post_json(
            "/navigate",
            json!({ "task_id": task_id, "url": url, "operator": true }),
        )
        .await
    }

    pub async fn interact(&self, task_id: i64, mut payload: Value) -> Result<Value> {
        if let Some(m) = payload.as_object_mut() {
            m.insert("task_id".into(), json!(task_id));
            m.insert("operator".into(), json!(true));
        }
        self.post_json("/interact", payload).await
    }

    pub async fn set_headed(&self, task_id: i64, headed: bool) -> Result<Value> {
        self.post_json(
            "/headed",
            json!({ "task_id": task_id, "headed": headed, "operator": true }),
        )
        .await
    }

    pub async fn snapshot(&self, task_id: i64) -> Result<Value> {
        self.post_json("/snapshot", json!({ "task_id": task_id }))
            .await
    }

    pub async fn click(&self, task_id: i64, element_ref: &str) -> Result<Value> {
        self.post_json("/click", json!({ "task_id": task_id, "ref": element_ref }))
            .await
    }

    pub async fn fill(&self, task_id: i64, element_ref: &str, value: &str, secret: bool) -> Result<Value> {
        self.post_json(
            "/fill",
            json!({ "task_id": task_id, "ref": element_ref, "value": value, "secret": secret }),
        )
        .await
    }

    pub async fn cookies(&self, task_id: i64) -> Result<Value> {
        self.post_json("/cookies", json!({ "task_id": task_id }))
            .await
    }

    pub async fn set_takeover(&self, task_id: i64, takeover: bool) -> Result<Value> {
        self.post_json("/takeover", json!({ "task_id": task_id, "takeover": takeover }))
            .await
    }

    /// The pages and data a scan's browser asked for since `start`.
    pub async fn requests_since(&self, task_id: i64, start: DateTime<Utc>) -> Vec<Sent> {
        let address = format!("{}/requests?task_id={}", self.base_url, task_id);
        let reply = match self.client.get(address).timeout(Duration::from_secs(5)).send().await {
            Ok(reply) => reply.json::<Value>().await.unwrap_or_default(),
            Err(_) => return Vec::new(), // no browser was used
        };
        let list = reply["requests"].as_array().cloned().unwrap_or_default();
        list.iter()
            .filter(|r| r["at"].as_str().and_then(|at| at.parse::<DateTime<Utc>>().ok()).is_some_and(|at| at >= start))
            .filter_map(|r| {
                Some(Sent {
                    status: r["status"].as_u64()? as u16,
                    method: r["method"].as_str()?.to_string(),
                    url: r["url"].as_str()?.to_string(),
                    body: r["body"].as_str().map(str::to_string),
                })
            })
            .collect()
    }

    pub async fn state(&self, task_id: i64, refresh: bool) -> Result<BrowserState> {
        if !self.is_healthy().await {
            return Ok(BrowserState::default());
        }
        let q = if refresh { "&refresh=1" } else { "" };
        let resp = self
            .client
            .get(format!("{}/state?task_id={}{}", self.base_url, task_id, q))
            .send()
            .await?;
        let st: BrowserState = resp.json().await.unwrap_or_default();
        Ok(st)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ensure_running_reports_missing_dependencies() {
        // sidecar_dir has server.mjs but no node_modules → the error must name
        // the missing dependencies and how to fix, not just "did not become ready".
        let dir = std::env::temp_dir().join(format!("huntr-browser-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.mjs"), "// stub").unwrap();
        // Make sure there is no node_modules.
        let _ = std::fs::remove_dir_all(dir.join("node_modules"));

        // Port nothing is listening on, so is_healthy() is false and we reach the checks.
        let client = BrowserClient::new(8793, dir.clone(), None).unwrap();
        let err = client.ensure_running().await.expect_err("should fail without deps");
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("npm install") && msg.contains("belum terpasang"),
            "error should explain missing deps + fix, got: {msg}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn requests_come_with_method_and_body() {
        use axum::{routing::get, Json, Router};
        let seen = json!({"requests": [
            {"method": "GET", "url": "http://a.id/old", "status": 200, "at": "2026-01-01T00:00:00Z", "body": null},
            {"method": "POST", "url": "http://a.id/login", "status": 302, "at": "2026-01-03T00:00:00Z", "body": "user=a"},
            {"method": "GET", "url": "http://a.id/", "status": 200, "at": "2026-01-03T00:00:00Z", "body": null},
        ]});
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, Router::new().route("/requests", get(move || async move { Json(seen) }))).await });
        let browser = BrowserClient::new(port, PathBuf::new(), None).unwrap();
        let since = browser.requests_since(1, "2026-01-02T00:00:00Z".parse().unwrap()).await;
        let seen: Vec<_> = since.iter().map(|s| (s.status, s.method.as_str(), s.url.as_str(), s.body.as_deref())).collect();
        assert_eq!(seen, [(302, "POST", "http://a.id/login", Some("user=a")), (200, "GET", "http://a.id/", None)]);
    }
}
