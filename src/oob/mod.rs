use crate::crypto::random_hex;
use crate::tr;
use anyhow::{anyhow, Result};
use axum::{
    extract::{ConnectInfo, Path as AxumPath, Request, State},
    http::StatusCode,
    response::IntoResponse,
    routing::any,
    Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

const TOKEN_PREFIX: &str = "oob_";
const MAX_TASK_PROBES: usize = 128;
const MAX_INTERACTIONS: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OobProbe {
    pub token: String,
    pub task_id: i64,
    pub intent_id: Option<i64>,
    pub label: String,
    pub callback_url: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OobInteraction {
    pub id: String,
    pub task_id: i64,
    pub token: String,
    pub label: String,
    pub method: String,
    pub path: String,
    pub remote_ip: String,
    pub at: String,
}

#[derive(Clone)]
pub struct OobStore {
    public_base_url: Option<String>,
    inner: Arc<Mutex<OobState>>,
}

struct OobState {
    probes: HashMap<String, OobProbe>,
    interactions: HashMap<String, Vec<OobInteraction>>,
    seq: u64,
}

impl OobStore {
    pub fn new(public_base_url: Option<String>) -> Self {
        let normalized = public_base_url.map(|u| u.trim().trim_end_matches('/').to_string());
        Self {
            public_base_url: normalized,
            inner: Arc::new(Mutex::new(OobState {
                probes: HashMap::new(),
                interactions: HashMap::new(),
                seq: 0,
            })),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.public_base_url.is_some()
    }

    pub fn allocate(&self, task_id: i64, intent_id: Option<i64>, label: &str) -> Result<OobProbe> {
        let base = self
            .public_base_url
            .as_ref()
            .ok_or_else(|| anyhow!(tr!("Penerima OOB belum diatur (isi HUNTR_OOB_PUBLIC_BASE_URL).", "The OOB listener is not set up (set HUNTR_OOB_PUBLIC_BASE_URL).")))?;
        let mut st = self.inner.lock().unwrap();
        let task_count = st.probes.values().filter(|p| p.task_id == task_id).count();
        if task_count >= MAX_TASK_PROBES {
            return Err(anyhow!(tr!("Batas alamat OOB per scan ({}) sudah tercapai.", "The limit of OOB addresses per scan ({}) was reached.", MAX_TASK_PROBES)));
        }
        let token = format!("{}{}", TOKEN_PREFIX, random_hex(16));
        let clean_label: String = label
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let probe = OobProbe {
            token: token.clone(),
            task_id,
            intent_id,
            label: if clean_label.trim().is_empty() {
                "probe".to_string()
            } else {
                clean_label
            },
            callback_url: format!("{}/cb/{}", base, token),
            created_at: Utc::now().to_rfc3339(),
        };
        st.probes.insert(token, probe.clone());
        Ok(probe)
    }

    pub fn record_callback(&self, token: &str, method: &str, path: &str, remote_ip: &str) -> bool {
        let mut st = self.inner.lock().unwrap();
        let Some(probe) = st.probes.get(token).cloned() else {
            return false;
        };
        st.seq += 1;
        let id = format!("cb-{}", st.seq);
        let list = st.interactions.entry(token.to_string()).or_default();
        if list.len() >= MAX_INTERACTIONS {
            list.remove(0);
        }
        list.push(OobInteraction {
            id,
            task_id: probe.task_id,
            token: token.to_string(),
            label: probe.label,
            method: method.chars().take(16).collect(),
            path: path.chars().take(256).collect(),
            remote_ip: remote_ip.to_string(),
            at: Utc::now().to_rfc3339(),
        });
        true
    }

    /// List all OOB interactions strictly scoped to `task_id`.
    pub fn poll_task(&self, task_id: i64, token_filter: Option<&str>) -> Vec<OobInteraction> {
        let st = self.inner.lock().unwrap();
        let mut out = Vec::new();
        for (tok, list) in &st.interactions {
            if let Some(tf) = token_filter {
                if tok != tf {
                    continue;
                }
            }
            for item in list {
                if item.task_id == task_id {
                    out.push(item.clone());
                }
            }
        }
        out
    }

    pub async fn serve(self, addr: &str) -> Result<()> {
        let app = Router::new()
            .route("/cb/{token}", any(handle_cb))
            .route("/cb/{token}/{*rest}", any(handle_cb_rest))
            .with_state(self);
        let listener = TcpListener::bind(addr).await?;
        tracing::info!("OOB callback listener bound on {}", addr);
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await?;
        Ok(())
    }
}

async fn handle_cb(
    State(store): State<OobStore>,
    AxumPath(token): AxumPath<String>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
) -> impl IntoResponse {
    let method = req.method().as_str().to_string();
    let path = req.uri().to_string();
    store.record_callback(&token, &method, &path, &addr.ip().to_string());
    (StatusCode::OK, "ok")
}

async fn handle_cb_rest(
    State(store): State<OobStore>,
    AxumPath((token, _rest)): AxumPath<(String, String)>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
) -> impl IntoResponse {
    let method = req.method().as_str().to_string();
    let path = req.uri().to_string();
    store.record_callback(&token, &method, &path, &addr.ip().to_string());
    (StatusCode::OK, "ok")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oob_task_isolation() {
        let store = OobStore::new(Some("http://oob.local:9000".into()));
        let p1 = store.allocate(1, Some(10), "ssrf-test").unwrap();
        let p2 = store.allocate(2, Some(20), "other-task").unwrap();
        assert!(store.record_callback(&p1.token, "GET", "/cb/x", "1.2.3.4"));
        assert!(store.record_callback(&p2.token, "POST", "/cb/y", "5.6.7.8"));
        assert_eq!(store.poll_task(1, None).len(), 1);
        assert_eq!(store.poll_task(1, None)[0].label, "ssrf-test");
        assert_eq!(store.poll_task(2, None).len(), 1);
    }
}
