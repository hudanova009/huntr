//! A small AI service for tests: OpenAI format, on this computer, without a key.

use crate::db::Database;
use axum::{http::StatusCode, routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Registers a service that answers every request with the message `answer`
/// makes of its JSON body; `None` is a server error.
pub async fn use_ai(db: &Database, answer: impl FnMut(&Value) -> Option<Value> + Send + 'static) {
    let answer = Arc::new(Mutex::new(answer));
    let reply = move |Json(body): Json<Value>| {
        let message = (answer.lock().unwrap())(&body);
        async move {
            match message {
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
