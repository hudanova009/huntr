//! A small AI service for tests: OpenAI format, on this computer, without a key.

use crate::agent::engine::Engine;
use crate::browser::BrowserClient;
use crate::config::AppConfig;
use crate::db::Database;
use crate::egress::{EgressGovernor, NoiseProfile};
use crate::llm::LlmPool;
use crate::oob::OobStore;
use crate::security::intercept::Interceptor;
use crate::traffic::TrafficManager;
use axum::{http::StatusCode, routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Registers a service that answers every request with the message `answer`
/// makes of its JSON body; `None` is a server error, `{"http": 429, "error": "…"}`
/// another status.
pub async fn use_ai(db: &Database, answer: impl FnMut(&Value) -> Option<Value> + Send + 'static) {
    let answer = Arc::new(Mutex::new(answer));
    let reply = move |Json(body): Json<Value>| {
        let message = (answer.lock().unwrap())(&body);
        async move {
            match message {
                Some(busy) if busy["http"].is_u64() => {
                    let status = StatusCode::from_u16(busy["http"].as_u64().unwrap() as u16).unwrap();
                    (status, Json(json!({"error": busy["error"]})))
                }
                Some(message) => (StatusCode::OK, Json(json!({"choices": [{"message": message}]}))),
                None => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "down"}))),
            }
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = Router::new().route("/v1/chat/completions", post(reply));
    tokio::spawn(async move { axum::serve(listener, app).await });
    db.upsert_llm_profile("fake", "openai", &url, "", "m", "", 1, true, 200, 0).unwrap();
}

/// The answer that only says something.
pub fn text(content: &str) -> Option<Value> {
    Some(json!({"content": content}))
}

/// The answer that calls one tool.
pub fn tool(name: &str, args: Value) -> Option<Value> {
    Some(json!({"content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": name, "arguments": args.to_string()}}]}))
}

/// Whether this request comes from the agent with `prompt`, and is its first turn.
pub fn is_first(body: &Value, prompt: &str) -> bool {
    let messages = body["messages"].as_array().unwrap();
    messages[0]["content"].as_str().unwrap().starts_with(prompt) && messages.len() == 2
}

pub async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened: {what}");
}

pub fn test_engine() -> (Engine, Database) {
    let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([7u8; 32])).unwrap();
    let tmp = std::env::temp_dir().join(format!("huntr-eng-{}", uuid::Uuid::new_v4()));
    let mut eng = Engine::new(
        AppConfig::default(),
        db.clone(),
        LlmPool::new(db.clone()).unwrap(),
        Interceptor::new(db.clone()),
        TrafficManager::new(db.clone(), tmp.join("blob"), tmp.join("ev")).unwrap(),
        EgressGovernor::new(NoiseProfile::by_name("quiet", None)),
        OobStore::new(None),
        BrowserClient::new(1, tmp.join("no-browser"), None).unwrap(), // nothing listens there
    );
    eng.idle_wait = Duration::from_millis(5);
    eng.busy_wait = Duration::from_millis(5);
    (eng, db)
}
