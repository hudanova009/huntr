use crate::db::{Database, LlmProfile};
use crate::tr;
use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    /// Preserves provider-specific tool call extensions (e.g. Gemini `extra_content.google.thought_signature`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LlmResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub profile_name: String,
    pub model: String,
}

/// A service that failed is not asked again until `until`.
struct Cooldown {
    until: Instant,
    /// Its error, when it may answer the same request later.
    busy: Option<String>,
}

/// Circuit breaker + multi-provider LLM pool with round-robin worker rotation (`llm_rotate`).
#[derive(Clone)]
pub struct LlmPool {
    db: Database,
    client: Client,
    cooldowns: Arc<Mutex<HashMap<i64, Cooldown>>>,
    rotation_cursor: Arc<AtomicUsize>,
}

impl LlmPool {
    pub fn new(db: Database) -> Result<Self> {
        let client = Client::builder()
            .user_agent("HAVEN/0.1")
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self {
            db,
            client,
            cooldowns: Arc::new(Mutex::new(HashMap::new())),
            rotation_cursor: Arc::new(AtomicUsize::new(0)),
        })
    }

    pub fn has_configured_profile(&self) -> bool {
        self.db
            .list_llm_profiles()
            .map(|list| !list.is_empty())
            .unwrap_or(false)
    }

    /// Pick ordered candidates for this call (with optional round-robin rotation for workers).
    fn select_candidates(&self, rotate: bool) -> Result<Vec<LlmProfile>> {
        let all = self.db.list_llm_profiles()?;
        let active: Vec<LlmProfile> = all.into_iter().filter(|p| !p.pool_exclude).collect();
        if active.is_empty() {
            return Err(anyhow!(tr!(
                "AI belum diatur. Tambahkan layanan AI di Pengaturan.",
                "No AI is set up. Add an AI service in Settings."
            )));
        }
        let now = Instant::now();
        let cd = self.cooldowns.lock().unwrap();
        let mut healthy: Vec<LlmProfile> = active
            .iter()
            .filter(|p| cd.get(&p.id).is_none_or(|c| now >= c.until))
            .cloned()
            .collect();
        drop(cd);
        if healthy.is_empty() {
            healthy = active;
        }
        if rotate && healthy.len() > 1 {
            let offset = self.rotation_cursor.fetch_add(1, Ordering::Relaxed) % healthy.len();
            healthy.rotate_left(offset);
        }
        Ok(healthy)
    }

    pub async fn complete(
        &self,
        exploration_id: Option<i64>,
        role_label: &str,
        system_prompt: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
        rotate: bool,
    ) -> Result<LlmResponse> {
        let mut last_err = anyhow!("no llm candidates");

        // Up to 2 full pool passes: if every profile hits transient 429/503,
        // wait for the shortest advertised retryDelay (capped at 35s) and retry cleanly.
        for pass in 0..2 {
            let candidates = self.select_candidates(rotate)?;
            let mut shortest_retry: Option<u64> = None;

            for profile in candidates {
                match self
                    .call_profile(&profile, system_prompt, messages, tools)
                    .await
                {
                    Ok(mut resp) => {
                        resp.profile_name = profile.name.clone();
                        resp.model = profile.model.clone();
                        let _ = self.db.record_llm_usage(
                            exploration_id,
                            &profile.name,
                            &profile.model,
                            role_label,
                            resp.input_tokens,
                            resp.output_tokens,
                            0,
                        );
                        return Ok(resp);
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let is_429 = msg.contains("HTTP 429");
                        let is_503 = msg.contains("HTTP 503") || msg.contains("HTTP 502");
                        let is_daily_exhausted = msg.contains("requests per day") || msg.contains("RPD");
                        tracing::warn!(
                            "LLM profile '{}' ({}) failed: {} — failing over",
                            profile.name,
                            profile.format,
                            msg
                        );
                        let cooldown_secs = if is_daily_exhausted {
                            600
                        } else if is_429 {
                            let d = parse_retry_delay_secs(&msg).unwrap_or(22).clamp(5, 60);
                            shortest_retry = Some(shortest_retry.map(|cur| cur.min(d)).unwrap_or(d));
                            d
                        } else if is_503 {
                            let d = 8u64;
                            shortest_retry = Some(shortest_retry.map(|cur| cur.min(d)).unwrap_or(d));
                            d
                        } else {
                            60
                        };
                        self.cooldowns.lock().unwrap().insert(
                            profile.id,
                            Cooldown {
                                until: Instant::now() + Duration::from_secs(cooldown_secs),
                                busy: is_temporary(&e).then_some(msg),
                            },
                        );
                        last_err = e;
                    }
                }
            }

            if pass == 0 {
                if let Some(wait_s) = shortest_retry {
                    let sleep_s = wait_s.clamp(3, 35);
                    tracing::info!(
                        "All LLM profiles transiently rate-limited; waiting {}s before retry",
                        sleep_s
                    );
                    tokio::time::sleep(Duration::from_secs(sleep_s)).await;
                    continue;
                }
            }
            break;
        }
        // One service that is only busy makes waiting worthwhile, whatever the others said.
        if !is_temporary(&last_err) {
            if let Some(why) = self.busy_service() {
                return Err(Busy(why).into());
            }
        }
        Err(last_err)
    }

    /// The error of a service in use that rests because it is busy.
    fn busy_service(&self) -> Option<String> {
        let profiles = self.db.list_llm_profiles().ok()?;
        let cooldowns = self.cooldowns.lock().unwrap();
        profiles
            .iter()
            .filter(|p| !p.pool_exclude)
            .filter_map(|p| cooldowns.get(&p.id).filter(|c| Instant::now() < c.until)?.busy.clone())
            .next()
    }

    pub async fn test_profile(&self, profile: &LlmProfile) -> Result<String> {
        let msgs = vec![ChatMessage {
            role: ChatRole::User,
            content: "Reply with the single word OK.".into(),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        }];
        let resp = self
            .call_profile(profile, "You are a connectivity probe.", &msgs, &[])
            .await?;
        Ok(resp.text)
    }

    /// Fetch live model IDs from an OpenAI-compatible / Ollama /v1/models endpoint.
    pub async fn fetch_remote_models(
        &self,
        format: &str,
        base_url: &str,
        api_key: &str,
    ) -> Result<Vec<String>> {
        let is_ollama = format == "ollama";
        let base = if base_url.trim().is_empty() {
            if is_ollama {
                "http://127.0.0.1:11434/v1".to_string()
            } else {
                "https://api.openai.com/v1".to_string()
            }
        } else {
            let b = base_url.trim().trim_end_matches('/');
            if is_ollama && !b.ends_with("/v1") {
                format!("{}/v1", b)
            } else {
                b.to_string()
            }
        };
        let url = format!("{}/models", base);
        let mut req = self.client.get(&url);
        let key = if is_ollama && api_key.trim().is_empty() {
            "ollama"
        } else {
            api_key.trim()
        };
        if !key.is_empty() {
            req = req.header("authorization", format!("Bearer {}", key));
        }
        let resp = req
            .send()
            .await
            .with_context(|| tr!("Gagal mengambil daftar model dari {}", "Could not fetch the model list from {}", url))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(anyhow!(tr!("Daftar model tidak bisa diambil (HTTP {}): {}", "Could not fetch the model list (HTTP {}): {}", status, text)));
        }
        let v: Value = serde_json::from_str(&text)?;
        let mut ids: Vec<String> = v
            .get("data")
            .and_then(|d| d.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("id").and_then(|id| id.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        ids.sort();
        Ok(ids)
    }

    async fn call_profile(
        &self,
        profile: &LlmProfile,
        system_prompt: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse> {
        match profile.format.as_str() {
            "anthropic" => self.call_anthropic(profile, system_prompt, messages, tools).await,
            "openai-responses" => self.call_openai_responses(profile, system_prompt, messages, tools).await,
            "ollama" => self.call_openai_compat(profile, system_prompt, messages, tools, true).await,
            _ => self.call_openai_compat(profile, system_prompt, messages, tools, false).await,
        }
    }

    async fn call_anthropic(
        &self,
        profile: &LlmProfile,
        system_prompt: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse> {
        let base = if profile.base_url.trim().is_empty() {
            "https://api.anthropic.com"
        } else {
            profile.base_url.trim().trim_end_matches('/')
        };
        let url = format!("{}/v1/messages", base);

        let mut anth_msgs = Vec::new();
        for m in messages {
            match m.role {
                ChatRole::System => {}
                ChatRole::User => {
                    anth_msgs.push(json!({"role": "user", "content": m.content}));
                }
                ChatRole::Assistant => {
                    let mut blocks = Vec::new();
                    if !m.content.is_empty() {
                        blocks.push(json!({"type": "text", "text": m.content}));
                    }
                    for tc in &m.tool_calls {
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.name,
                            "input": tc.arguments
                        }));
                    }
                    anth_msgs.push(json!({"role": "assistant", "content": blocks}));
                }
                ChatRole::Tool => {
                    anth_msgs.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": m.content
                        }]
                    }));
                }
            }
        }

        let anth_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input_schema
                })
            })
            .collect();

        let mut body = json!({
            "model": profile.model,
            "max_tokens": profile.max_tokens.max(1024),
            "system": system_prompt,
            "messages": anth_msgs
        });
        if !anth_tools.is_empty() {
            body["tools"] = Value::Array(anth_tools);
        }

        let resp = self
            .client
            .post(&url)
            .header("x-api-key", &profile.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .with_context(|| tr!("Layanan AI Anthropic di {} tidak bisa dihubungi", "Could not reach the Anthropic service at {}", url))?;

        let status = resp.status();
        let raw_text = resp.text().await?;
        if !status.is_success() {
            return Err(http_error("Anthropic", status, &raw_text));
        }

        let v: Value = serde_json::from_str(&raw_text)?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        if let Some(arr) = v.get("content").and_then(|c| c.as_array()) {
            for block in arr {
                match block.get("type").and_then(|t| t.as_str()) {
                    Some("text") => {
                        if let Some(t) = block.get("text").and_then(|s| s.as_str()) {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(t);
                        }
                    }
                    Some("tool_use") => {
                        tool_calls.push(ToolCall {
                            id: block.get("id").and_then(|s| s.as_str()).unwrap_or("call_1").to_string(),
                            name: block.get("name").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                            arguments: block.get("input").cloned().unwrap_or(json!({})),
                            extra_content: None,
                        });
                    }
                    _ => {}
                }
            }
        }
        let in_tok = v.pointer("/usage/input_tokens").and_then(|n| n.as_i64()).unwrap_or(0);
        let out_tok = v.pointer("/usage/output_tokens").and_then(|n| n.as_i64()).unwrap_or(0);

        Ok(LlmResponse {
            text,
            tool_calls,
            input_tokens: in_tok,
            output_tokens: out_tok,
            ..Default::default()
        })
    }

    async fn call_openai_compat(
        &self,
        profile: &LlmProfile,
        system_prompt: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
        is_ollama: bool,
    ) -> Result<LlmResponse> {
        let base = if profile.base_url.trim().is_empty() {
            if is_ollama {
                "http://127.0.0.1:11434/v1".to_string()
            } else {
                "https://api.openai.com/v1".to_string()
            }
        } else {
            let b = profile.base_url.trim().trim_end_matches('/');
            if is_ollama && !b.ends_with("/v1") {
                format!("{}/v1", b)
            } else {
                b.to_string()
            }
        };
        let url = format!("{}/chat/completions", base);

        let oai_msgs = build_openai_messages(system_prompt, messages);

        let oai_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema
                    }
                })
            })
            .collect();

        let mut body = json!({
            "model": profile.model,
            "messages": oai_msgs,
            "stream": false
        });
        if profile.max_tokens > 0 {
            body["max_tokens"] = json!(profile.max_tokens);
        }
        if !oai_tools.is_empty() {
            body["tools"] = Value::Array(oai_tools);
        }

        let bearer = if is_ollama && profile.api_key.trim().is_empty() {
            "ollama"
        } else {
            profile.api_key.as_str()
        };

        let resp = self
            .client
            .post(&url)
            .header("authorization", format!("Bearer {}", bearer))
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .with_context(|| tr!("Layanan AI di {} tidak bisa dihubungi", "Could not reach the AI service at {}", url))?;

        let status = resp.status();
        let raw_text = resp.text().await?;
        if !status.is_success() {
            return Err(http_error("OpenAI", status, &raw_text));
        }
        let v: Value = serde_json::from_str(&raw_text)?;
        refuse_error_inside("OpenAI", &v)?;
        let msg = v.pointer("/choices/0/message").cloned().unwrap_or(json!({}));
        let text = msg
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();

        let mut tool_calls = Vec::new();
        if let Some(arr) = msg.get("tool_calls").and_then(|c| c.as_array()) {
            for tc in arr {
                let id = tc.get("id").and_then(|s| s.as_str()).unwrap_or("call_1").to_string();
                let name = tc
                    .pointer("/function/name")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string();
                let raw_args = tc
                    .pointer("/function/arguments")
                    .and_then(|s| s.as_str())
                    .unwrap_or("{}");
                let arguments = serde_json::from_str(raw_args).unwrap_or(json!({}));
                let extra_content = tc.get("extra_content").cloned();
                tool_calls.push(ToolCall {
                    id,
                    name,
                    arguments,
                    extra_content,
                });
            }
        }
        let in_tok = v.pointer("/usage/prompt_tokens").and_then(|n| n.as_i64()).unwrap_or(0);
        let out_tok = v.pointer("/usage/completion_tokens").and_then(|n| n.as_i64()).unwrap_or(0);

        Ok(LlmResponse {
            text,
            tool_calls,
            input_tokens: in_tok,
            output_tokens: out_tok,
            ..Default::default()
        })
    }

    async fn call_openai_responses(
        &self,
        profile: &LlmProfile,
        system_prompt: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse> {
        let base = if profile.base_url.trim().is_empty() {
            "https://api.openai.com/v1"
        } else {
            profile.base_url.trim().trim_end_matches('/')
        };
        let url = format!("{}/responses", base);

        let mut input = Vec::new();
        for m in messages {
            match m.role {
                ChatRole::System => {}
                ChatRole::User => input.push(json!({"role": "user", "content": m.content})),
                ChatRole::Assistant => {
                    if !m.content.is_empty() {
                        input.push(json!({"role": "assistant", "content": m.content}));
                    }
                    for tc in &m.tool_calls {
                        input.push(json!({
                            "type": "function_call",
                            "call_id": tc.id,
                            "name": tc.name,
                            "arguments": tc.arguments.to_string()
                        }));
                    }
                }
                ChatRole::Tool => {
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": m.tool_call_id.clone().unwrap_or_default(),
                        "output": m.content
                    }));
                }
            }
        }

        let resp_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema
                })
            })
            .collect();

        let mut body = json!({
            "model": profile.model,
            "instructions": system_prompt,
            "input": input
        });
        if !resp_tools.is_empty() {
            body["tools"] = Value::Array(resp_tools);
        }

        let resp = self
            .client
            .post(&url)
            .header("authorization", format!("Bearer {}", profile.api_key))
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await?;

        let status = resp.status();
        let raw_text = resp.text().await?;
        if !status.is_success() {
            return Err(http_error("OpenAI Responses", status, &raw_text));
        }

        let v: Value = serde_json::from_str(&raw_text)?;
        refuse_error_inside("OpenAI Responses", &v)?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        if let Some(outputs) = v.get("output").and_then(|o| o.as_array()) {
            for item in outputs {
                match item.get("type").and_then(|t| t.as_str()) {
                    Some("message") => {
                        if let Some(parts) = item.get("content").and_then(|c| c.as_array()) {
                            for p in parts {
                                if let Some(t) = p.get("text").and_then(|s| s.as_str()) {
                                    text.push_str(t);
                                }
                            }
                        }
                    }
                    Some("function_call") => {
                        let id = item.get("call_id").and_then(|s| s.as_str()).unwrap_or("call_1").to_string();
                        let name = item.get("name").and_then(|s| s.as_str()).unwrap_or("").to_string();
                        let raw_args = item.get("arguments").and_then(|s| s.as_str()).unwrap_or("{}");
                        tool_calls.push(ToolCall {
                            id,
                            name,
                            arguments: serde_json::from_str(raw_args).unwrap_or(json!({})),
                            extra_content: None,
                        });
                    }
                    _ => {}
                }
            }
        }
        let in_tok = v.pointer("/usage/input_tokens").and_then(|n| n.as_i64()).unwrap_or(0);
        let out_tok = v.pointer("/usage/output_tokens").and_then(|n| n.as_i64()).unwrap_or(0);

        Ok(LlmResponse {
            text,
            tool_calls,
            input_tokens: in_tok,
            output_tokens: out_tok,
            ..Default::default()
        })
    }
}

/// Build the `messages` array for an OpenAI-compatible `/chat/completions`
/// request. Extracted so the tool-result encoding stays unit-testable: Gemini's
/// OpenAI-compat layer maps a `tool` message's `name` to
/// `function_response.name` and rejects it when empty.
fn build_openai_messages(system_prompt: &str, messages: &[ChatMessage]) -> Vec<Value> {
    // Map each tool_call id to its function name, taken from the assistant
    // turns that issued the calls. Used to recover a tool-result's name when
    // the message itself carries none (e.g. resumed/legacy conversations).
    let mut id_to_name: HashMap<String, String> = HashMap::new();
    for m in messages {
        if matches!(m.role, ChatRole::Assistant) {
            for tc in &m.tool_calls {
                if !tc.id.is_empty() && !tc.name.is_empty() {
                    id_to_name.insert(tc.id.clone(), tc.name.clone());
                }
            }
        }
    }

    let mut oai_msgs = vec![json!({"role": "system", "content": system_prompt})];
    for m in messages {
        match m.role {
            ChatRole::System => {}
            ChatRole::User => oai_msgs.push(json!({"role": "user", "content": m.content})),
            ChatRole::Assistant => {
                let mut obj = if m.content.is_empty() && !m.tool_calls.is_empty() {
                    json!({"role": "assistant", "content": Value::Null})
                } else {
                    json!({"role": "assistant", "content": m.content})
                };
                if !m.tool_calls.is_empty() {
                    let tcs: Vec<Value> = m
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            let mut item = json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments.to_string()
                                }
                            });
                            if let Some(ref ec) = tc.extra_content {
                                item["extra_content"] = ec.clone();
                            }
                            item
                        })
                        .collect();
                    obj["tool_calls"] = Value::Array(tcs);
                }
                oai_msgs.push(obj);
            }
            ChatRole::Tool => {
                let call_id = m.tool_call_id.clone().unwrap_or_default();
                // Always emit a non-empty name: prefer the message's own
                // tool_name, else recover it from the matching tool_call,
                // else fall back to a placeholder. Gemini's OpenAI-compat
                // layer rejects an empty function_response.name.
                let name = m
                    .tool_name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .or_else(|| id_to_name.get(&call_id).cloned())
                    .unwrap_or_else(|| "tool".to_string());
                oai_msgs.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "name": name,
                    "content": m.content
                }));
            }
        }
    }
    oai_msgs
}

/// The AI service refused for now: it is busy, or used up until later.
#[derive(Debug)]
struct Busy(String);

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Busy {}

fn http_error(service: &str, status: reqwest::StatusCode, answer: &str) -> anyhow::Error {
    let why = format!("{service} HTTP {status}: {answer}");
    let busy = matches!(status.as_u16(), 429 | 502 | 503 | 504 | 529) || ["rate_limit", "UNAVAILABLE"].iter().any(|sign| answer.contains(sign));
    if busy { Busy(why).into() } else { anyhow!(why) }
}

/// Some services answer "200 OK" and write the refusal inside.
fn refuse_error_inside(service: &str, answer: &Value) -> Result<()> {
    let Some(error) = ["/error", "/choices/0/error"].iter().find_map(|at| answer.pointer(at)).filter(|e| !e.is_null()) else {
        return Ok(());
    };
    let code = error.get("code").and_then(|c| c.as_u64().or_else(|| c.as_str()?.parse().ok()));
    let status = code.and_then(|c| reqwest::StatusCode::from_u16(c as u16).ok()).unwrap_or(reqwest::StatusCode::OK);
    Err(http_error(service, status, &error.to_string()))
}

/// Whether the AI service may answer the same request later: it is busy, used up
/// for now, too slow, or not running. Never read from a text: the AI and the
/// tested application write texts too.
pub fn is_temporary(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.is::<Busy>() || cause.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_timeout() || e.is_connect())
    })
}

fn parse_retry_delay_secs(msg: &str) -> Option<u64> {
    if let Some(idx) = msg.find("retry in ") {
        let tail = &msg[idx + 9..];
        let num: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(s) = num.parse::<u64>() {
            return Some(s + 2);
        }
    }
    if let Some(idx) = msg.find("\"retryDelay\"") {
        let tail = &msg[idx..];
        let digits: String = tail
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(s) = digits.parse::<u64>() {
            return Some(s + 2);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: ChatRole, content: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: content.to_string(),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        }
    }

    // A resumed/legacy task deserializes old tool-result messages with
    // `tool_name: None`. Gemini's OpenAI-compat layer rejects an empty
    // `function_response.name`, so the builder must always emit a non-empty
    // name, recovered from the matching assistant tool_call when needed.
    #[test]
    fn tool_result_always_has_nonempty_name() {
        let mut assistant = msg(ChatRole::Assistant, "");
        assistant.tool_calls = vec![ToolCall {
            id: "call_1".into(),
            name: "raw_http".into(),
            arguments: json!({"method": "GET"}),
            extra_content: None,
        }];
        let mut tool_result = msg(ChatRole::Tool, "HTTP/1.1 200 OK");
        tool_result.tool_call_id = Some("call_1".into());
        tool_result.tool_name = None; // legacy / resumed message

        let built = build_openai_messages("sys", &[msg(ChatRole::User, "hi"), assistant, tool_result]);
        let tool_msg = built
            .iter()
            .find(|m| m["role"] == "tool")
            .expect("a tool message should be present");
        let name = tool_msg["name"].as_str().unwrap_or("");
        assert!(!name.is_empty(), "function_response.name must not be empty");
        assert_eq!(name, "raw_http", "name should be recovered from the tool_call id");
    }

    // When tool_name is present it is used directly.
    #[test]
    fn tool_result_uses_explicit_tool_name() {
        let mut tool_result = msg(ChatRole::Tool, "ok");
        tool_result.tool_call_id = Some("call_9".into());
        tool_result.tool_name = Some("browser_navigate".into());
        let built = build_openai_messages("sys", &[tool_result]);
        let tool_msg = built.iter().find(|m| m["role"] == "tool").unwrap();
        assert_eq!(tool_msg["name"].as_str(), Some("browser_navigate"));
    }

    /// Some services answer "200 OK" and write the refusal inside.
    #[tokio::test]
    async fn a_refusal_inside_a_good_answer_is_an_error() {
        use axum::{routing::post, Json, Router};
        for (answer, busy) in [
            (json!({"error": {"code": 429, "message": "requests per day"}}), true),
            (json!({"choices": [{"message": {"content": ""}, "error": {"code": 502, "message": "provider, requests per day"}}]}), true),
            (json!({"error": {"code": "rate_limit_exceeded", "message": "requests per day"}}), true),
            (json!({"error": {"code": 402, "message": "no credits"}}), false),
        ] {
            let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([5u8; 32])).unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1", listener.local_addr().unwrap());
            let said = answer.clone();
            let app = Router::new().route("/v1/chat/completions", post(move || async move { Json(said) }));
            tokio::spawn(async move { axum::serve(listener, app).await });
            db.upsert_llm_profile("main", "openai", &url, "", "m", "", 1, true, 200, 0).unwrap();
            let refused = LlmPool::new(db).unwrap().complete(None, "test", "s", &[], &[], false).await;
            assert_eq!(refused.as_ref().map(|_| ()).map_err(is_temporary), Err(busy), "{answer}");
        }
    }

    /// Used up for today, with a second service that never works.
    #[tokio::test]
    async fn a_broken_second_service_does_not_hide_that_the_first_is_busy() {
        use axum::{http::StatusCode, routing::post, Router};
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([5u8; 32])).unwrap();
        let mut ids = Vec::new();
        for (name, status, why) in [("main", 429, "quota: requests per day reached"), ("spare", 401, "bad key")] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1", listener.local_addr().unwrap());
            let app = Router::new().route("/v1/chat/completions", post(move || async move { (StatusCode::from_u16(status).unwrap(), why) }));
            tokio::spawn(async move { axum::serve(listener, app).await });
            let order = ids.len() as i32 + 1;
            ids.push(db.upsert_llm_profile(name, "openai", &url, "", "m", "", order, order == 1, 200, 0).unwrap().id);
        }
        let pool = LlmPool::new(db).unwrap();
        let ask = || pool.complete(None, "test", "s", &[], &[], false);
        assert!(is_temporary(&ask().await.unwrap_err()));
        // Later the spare is tried again while the main one still rests.
        pool.cooldowns.lock().unwrap().remove(&ids[1]);
        assert!(is_temporary(&ask().await.unwrap_err()));
        // A service that only refuses is not busy.
        pool.db.delete_llm_profile(ids[0]).unwrap();
        assert!(!is_temporary(&ask().await.unwrap_err()));
    }
}
