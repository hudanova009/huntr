use crate::tr;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Barrier;
use tokio::time::timeout;
use url::Url;

const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawHeader {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawHttpRequest {
    #[serde(default = "default_method", deserialize_with = "null_method")]
    pub method: String,
    #[serde(deserialize_with = "null_default")]
    pub url: String,
    #[serde(default, deserialize_with = "null_default")]
    pub headers: Vec<RawHeader>,
    #[serde(default, deserialize_with = "null_default")]
    pub body: String,
    /// When set, sent verbatim on the wire (for HTTP request smuggling / ambiguous framing tests).
    #[serde(default)]
    pub raw_wire: Option<String>,
    #[serde(default = "default_timeout_ms", deserialize_with = "null_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_method() -> String {
    "GET".to_string()
}

fn default_timeout_ms() -> u64 {
    10_000
}

/// Deserialize a value that may be JSON `null`, falling back to `T::default()`.
/// LLM tool calls sometimes emit explicit nulls for optional fields; without this
/// serde rejects them with "invalid type: null, expected a string".
fn null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Like `null_default` but a null/absent method falls back to "GET".
fn null_method<'de, D>(d: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_else(default_method))
}

/// Like `null_default` but a null timeout falls back to the standard timeout.
fn null_timeout_ms<'de, D>(d: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<u64>::deserialize(d)?.unwrap_or_else(default_timeout_ms))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawHttpResult {
    pub status_line: String,
    pub status_code: u16,
    pub headers: Vec<RawHeader>,
    pub body: String,
    pub raw_request: String,
    pub raw_response_head: String,
    pub duration_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceHttpRequest {
    pub single: Option<RawHttpRequest>,
    #[serde(default)]
    pub requests: Vec<RawHttpRequest>,
    #[serde(default = "default_race_count")]
    pub count: usize,
}

fn default_race_count() -> usize {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceHttpResult {
    pub mode: String,
    pub count: usize,
    pub status_distribution: BTreeMap<u16, usize>,
    pub time_window_ms: u64,
    pub attempts: Vec<RawHttpResult>,
}

fn build_wire_bytes(req: &RawHttpRequest) -> Result<(String, u16, Vec<u8>)> {
    let parsed = Url::parse(req.url.trim())?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(anyhow!(tr!("Alamat harus diawali http:// atau https://.", "The address must start with http:// or https://.")));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow!(tr!("Alamat tidak punya nama host.", "The address has no host.")))?
        .to_string();
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| anyhow!(tr!("Alamat tidak punya port.", "The address has no port.")))?;

    if let Some(ref raw) = req.raw_wire {
        return Ok((host, port, raw.as_bytes().to_vec()));
    }

    let path_and_query = match parsed.query() {
        Some(q) => format!("{}?{}", parsed.path(), q),
        None => parsed.path().to_string(),
    };
    let path_and_query = if path_and_query.is_empty() {
        "/".to_string()
    } else {
        path_and_query
    };

    let mut wire = format!("{} {} HTTP/1.1\r\n", req.method.trim(), path_and_query);
    let has_host = req
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("host"));
    if !has_host {
        let host_hdr = if (scheme == "http" && port == 80) || (scheme == "https" && port == 443) {
            host.clone()
        } else {
            format!("{}:{}", host, port)
        };
        wire.push_str(&format!("Host: {}\r\n", host_hdr));
    }
    for h in &req.headers {
        wire.push_str(&format!("{}: {}\r\n", h.name, h.value));
    }
    let has_cl = req
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("content-length"));
    let has_te = req
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("transfer-encoding"));
    if !req.body.is_empty() && !has_cl && !has_te {
        wire.push_str(&format!("Content-Length: {}\r\n", req.body.len()));
    }
    let has_conn = req
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("connection"));
    if !has_conn {
        wire.push_str("Connection: close\r\n");
    }
    wire.push_str("\r\n");
    wire.push_str(&req.body);

    Ok((host, port, wire.into_bytes()))
}

fn parse_raw_http_response(raw: &[u8], raw_request: String, duration_ms: u64) -> RawHttpResult {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = match text.split_once("\r\n\r\n") {
        Some((h, b)) => (h, b),
        None => match text.split_once("\n\n") {
            Some((h, b)) => (h, b),
            None => (text.as_ref(), ""),
        },
    };
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("").trim().to_string();
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            headers.push(RawHeader {
                name: name.trim().to_string(),
                value: val.trim().to_string(),
            });
        }
    }
    RawHttpResult {
        status_line,
        status_code,
        headers,
        body: body.chars().take(65_536).collect(),
        raw_request,
        raw_response_head: head.to_string(),
        duration_ms,
        error: None,
    }
}

/// Sends a byte-preserving raw HTTP/1.1 request over TCP without header normalization.
pub async fn send_raw_http(req: &RawHttpRequest) -> Result<RawHttpResult> {
    let (host, port, wire) = build_wire_bytes(req)?;
    let raw_request = String::from_utf8_lossy(&wire).to_string();
    let start = Instant::now();
    let dur = Duration::from_millis(req.timeout_ms.clamp(500, 60_000));

    let addr = format!("{}:{}", host, port);
    let mut stream = timeout(dur, TcpStream::connect(&addr)).await??;
    let _ = stream.set_nodelay(true);
    timeout(dur, stream.write_all(&wire)).await??;
    timeout(dur, stream.flush()).await??;

    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match timeout(Duration::from_millis(3000), stream.read(&mut chunk)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() >= MAX_READ_BYTES {
                    break;
                }
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }
    let elapsed = start.elapsed().as_millis() as u64;
    Ok(parse_raw_http_response(&buf, raw_request, elapsed))
}

/// Last-Byte Sync (`last_byte_h1`) synchronized race condition engine (ported from ARTEX `wire/race.go`).
/// Pre-connects N TCP sockets with `TCP_NODELAY`, writes all bytes except the final byte,
/// synchronizes all tasks on a `tokio::sync::Barrier`, then releases the final byte simultaneously.
pub async fn run_race_http(req: &RaceHttpRequest) -> Result<RaceHttpResult> {
    let list: Vec<RawHttpRequest> = if !req.requests.is_empty() {
        req.requests.clone()
    } else if let Some(ref single) = req.single {
        let n = req.count.clamp(2, 32);
        vec![single.clone(); n]
    } else {
        return Err(anyhow!(tr!("Isi permintaan yang ingin dikirim serempak.", "Enter the request to send in parallel.")));
    };

    if list.len() < 2 || list.len() > 32 {
        return Err(anyhow!(tr!("Jumlah permintaan serempak harus 2 sampai 32, bukan {}.", "Parallel requests must be 2 to 32, not {}.", list.len())));
    }

    let count = list.len();
    let barrier = Arc::new(Barrier::new(count));
    let mut handles = Vec::with_capacity(count);
    let burst_start = Instant::now();

    for item in list {
        let b = barrier.clone();
        handles.push(tokio::spawn(async move {
            let built = build_wire_bytes(&item);
            let (host, port, wire) = match built {
                Ok(v) if !v.2.is_empty() => v,
                Ok(_) => {
                    b.wait().await;
                    return RawHttpResult {
                        status_line: String::new(),
                        status_code: 0,
                        headers: vec![],
                        body: String::new(),
                        raw_request: String::new(),
                        raw_response_head: String::new(),
                        duration_ms: 0,
                        error: Some("empty wire request".into()),
                    };
                }
                Err(e) => {
                    b.wait().await;
                    return RawHttpResult {
                        status_line: String::new(),
                        status_code: 0,
                        headers: vec![],
                        body: String::new(),
                        raw_request: String::new(),
                        raw_response_head: String::new(),
                        duration_ms: 0,
                        error: Some(e.to_string()),
                    };
                }
            };

            let raw_request = String::from_utf8_lossy(&wire).to_string();
            let addr = format!("{}:{}", host, port);
            let dur = Duration::from_millis(item.timeout_ms.clamp(500, 30_000));
            let mut stream = match timeout(dur, TcpStream::connect(&addr)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    b.wait().await;
                    return RawHttpResult {
                        status_line: String::new(),
                        status_code: 0,
                        headers: vec![],
                        body: String::new(),
                        raw_request,
                        raw_response_head: String::new(),
                        duration_ms: 0,
                        error: Some(format!("connect failed: {}", e)),
                    };
                }
                Err(_) => {
                    b.wait().await;
                    return RawHttpResult {
                        status_line: String::new(),
                        status_code: 0,
                        headers: vec![],
                        body: String::new(),
                        raw_request,
                        raw_response_head: String::new(),
                        duration_ms: 0,
                        error: Some("connect timeout".into()),
                    };
                }
            };
            let _ = stream.set_nodelay(true);

            // Stage N-1 bytes before barrier
            let (prefix, last_byte) = wire.split_at(wire.len() - 1);
            if !prefix.is_empty() {
                let _ = stream.write_all(prefix).await;
                let _ = stream.flush().await;
            }

            // Synchronized release!
            b.wait().await;
            let t0 = Instant::now();
            if let Err(e) = stream.write_all(last_byte).await {
                return RawHttpResult {
                    status_line: String::new(),
                    status_code: 0,
                    headers: vec![],
                    body: String::new(),
                    raw_request,
                    raw_response_head: String::new(),
                    duration_ms: t0.elapsed().as_millis() as u64,
                    error: Some(format!("write last byte failed: {}", e)),
                };
            }
            let _ = stream.flush().await;

            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match timeout(Duration::from_millis(3000), stream.read(&mut chunk)).await {
                    Ok(Ok(0)) => break,
                    Ok(Ok(n)) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.len() >= 1024 * 1024 {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            parse_raw_http_response(&buf, raw_request, t0.elapsed().as_millis() as u64)
        }));
    }

    let mut attempts = Vec::with_capacity(count);
    let mut status_distribution = BTreeMap::new();
    for h in handles {
        if let Ok(res) = h.await {
            *status_distribution.entry(res.status_code).or_insert(0) += 1;
            attempts.push(res);
        }
    }

    Ok(RaceHttpResult {
        mode: "last_byte_h1".to_string(),
        count,
        status_distribution,
        time_window_ms: burst_start.elapsed().as_millis() as u64,
        attempts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn raw_http_request_tolerates_null_string_fields() {
        // The LLM sometimes emits explicit nulls for optional fields. These must
        // fall back to defaults instead of failing deserialization.
        let v = json!({
            "url": "http://example.test/",
            "method": null,
            "body": null,
            "headers": null,
            "timeout_ms": null,
            "raw_wire": null
        });
        let req: RawHttpRequest = serde_json::from_value(v).expect("null fields should deserialize");
        assert_eq!(req.method, "GET");
        assert_eq!(req.body, "");
        assert!(req.headers.is_empty());
        assert_eq!(req.timeout_ms, 10_000);
        assert!(req.raw_wire.is_none());
    }

    #[test]
    fn raw_http_request_tolerates_null_header_value() {
        let v = json!({
            "url": "http://example.test/",
            "headers": [{ "name": "X-Test", "value": null }]
        });
        let req: RawHttpRequest = serde_json::from_value(v).expect("null header value should deserialize");
        assert_eq!(req.headers[0].name, "X-Test");
        assert_eq!(req.headers[0].value, "");
    }
}
