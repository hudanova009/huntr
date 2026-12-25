//! Choose the port HUNTR listens on. Packaged: step aside for a foreign program
//! already holding the port (bind any free port instead), but refuse to start a
//! second HUNTR (spec §6). Default build: bind the configured address or error,
//! exactly as before.

use crate::tr;
use anyhow::Result;
use tokio::net::TcpListener;

use super::is_packaged;

/// Bind `addr`, or in the packaged build fall back to a free port when a foreign
/// program holds it. Returns the listener and the address actually bound, so the
/// UI, log and tray can report the real port.
pub async fn bind_or_fallback(addr: &str) -> Result<(TcpListener, String)> {
    if let Ok(listener) = TcpListener::bind(addr).await {
        let real = listener.local_addr()?.to_string();
        return Ok((listener, real));
    }

    // The configured address is taken.
    if !is_packaged() {
        return Err(in_use_error(addr));
    }

    #[cfg(feature = "packaged")]
    {
        // A second HUNTR must not start; a foreign program we step around.
        if health_is_huntr(addr).await {
            return Err(in_use_error(addr));
        }
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| in_use_error(addr))?;
        let real = listener.local_addr()?.to_string();
        return Ok((listener, real));
    }
    #[cfg(not(feature = "packaged"))]
    {
        // Unreachable: the `!is_packaged()` arm above returned. Keeps the default
        // build from referencing the packaged-only `health_is_huntr`.
        Err(in_use_error(addr))
    }
}

/// True when something on `addr` answers `/health` as a HUNTR instance, so we can
/// tell a second HUNTR (refuse) from a foreign program (step aside).
#[cfg(feature = "packaged")]
async fn health_is_huntr(addr: &str) -> bool {
    let url = format!("http://{}/health", addr);
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1500))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(&url).send().await {
        Ok(resp) => match resp.json::<serde_json::Value>().await {
            Ok(v) => v.get("name").and_then(|n| n.as_str()) == Some("HUNTR"),
            Err(_) => false,
        },
        Err(_) => false,
    }
}

/// The message shown when the configured port is already taken by a HUNTR.
fn in_use_error(addr: &str) -> anyhow::Error {
    anyhow::anyhow!(tr!(
        "alamat {} sudah dipakai; mungkin HUNTR lain masih berjalan",
        "address {} is already in use; another HUNTR may be running",
        addr
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "packaged")]
    #[tokio::test]
    async fn packaged_falls_back_to_free_port_when_foreign_holder() {
        // Foreign holder: accept connections and drop them (no HTTP /health).
        let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = occupied.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((sock, _)) = occupied.accept().await {
                drop(sock);
            }
        });

        let (listener, real) = bind_or_fallback(&addr).await.unwrap();
        assert_ne!(real, addr, "a foreign holder must force a fallback port");
        assert!(listener.local_addr().is_ok());
    }

    #[cfg(feature = "packaged")]
    #[tokio::test]
    async fn packaged_refuses_when_holder_is_huntr() {
        use axum::{routing::get, Json, Router};
        use serde_json::json;
        let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = occupied.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let app = Router::new().route("/health", get(|| async { Json(json!({"name": "HUNTR"})) }));
            axum::serve(occupied, app).await.unwrap();
        });
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;

        let err = bind_or_fallback(&addr).await.err().expect("a second HUNTR must be refused");
        assert!(err.to_string().contains("sudah dipakai"), "{err}");
    }

    #[cfg(not(feature = "packaged"))]
    #[tokio::test]
    async fn default_build_keeps_bind_or_error() {
        let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = occupied.local_addr().unwrap().to_string();
        assert!(bind_or_fallback(&addr).await.is_err(), "the dev build must error, never fall back");
    }
}
