use crate::db::{Database, NewAsset};
use crate::egress::EgressGovernor;
use crate::llm::ToolDefinition;
use crate::oob::OobStore;
use crate::traffic::TrafficManager;
use crate::wire::{run_race_http, send_raw_http, RaceHttpRequest, RawHeader, RawHttpRequest};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Clone)]
pub struct ToolContext {
    pub db: Database,
    pub traffic: TrafficManager,
    pub egress: EgressGovernor,
    pub oob: OobStore,
    pub exploration_id: i64,
    pub owner_node_id: Option<i64>,
    pub worker_name: String,
    pub todos: Arc<Mutex<HashMap<i64, Vec<String>>>>,
}

pub fn goals_tools() -> Vec<ToolDefinition> {
    vec![def_set_goals(), def_set_constraints()]
}

pub fn planner_tools() -> Vec<ToolDefinition> {
    vec![
        def_graph_overview(),
        def_node_detail(),
        def_add_intent(),
        def_prove_goal(),
        def_add_hint(),
        def_list_assets(),
        def_list_findings(),
        def_todo_write(),
    ]
}

pub fn worker_tools() -> Vec<ToolDefinition> {
    vec![
        def_bash_exec(),
        def_web_fetch(),
        def_raw_http(),
        def_race_http(),
        def_oob_allocate(),
        def_oob_poll(),
        def_traffic_search(),
        def_traffic_get(),
        def_insert_assets(),
        def_list_assets(),
        def_record_fact(),
        def_report_finding(),
        def_list_findings(),
        def_todo_write(),
    ]
}

pub async fn execute_tool(ctx: &ToolContext, name: &str, args: &Value) -> Result<String> {
    match name {
        "graph_overview" => {
            let ov = ctx.db.build_graph_overview(ctx.exploration_id)?;
            Ok(serde_json::to_string_pretty(&ov)?)
        }
        "node_detail" => {
            let id = args
                .get("id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| anyhow!("missing 'id'"))?;
            let node = ctx
                .db
                .get_node(id)?
                .ok_or_else(|| anyhow!("node #{} not found", id))?;
            Ok(serde_json::to_string_pretty(&node)?)
        }
        "set_goals" => {
            let list = args
                .get("goals")
                .and_then(|g| g.as_array())
                .ok_or_else(|| anyhow!("missing 'goals' array"))?;
            let mut ids = Vec::new();
            for item in list {
                let text = item.as_str().unwrap_or("").trim();
                if text.is_empty() {
                    continue;
                }
                let node = ctx.db.add_node(
                    ctx.exploration_id,
                    "goal",
                    json!({"text": text}),
                    10,
                    "open",
                    Some(&ctx.worker_name),
                )?;
                ids.push(node.id);
            }
            Ok(json!({"created_goal_ids": ids}).to_string())
        }
        "set_constraints" => {
            let list = args
                .get("constraints")
                .and_then(|c| c.as_array())
                .ok_or_else(|| anyhow!("missing 'constraints' array"))?;
            let mut count = 0usize;
            for item in list {
                let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("deny");
                let text = item.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !text.is_empty() && (kind == "allow" || kind == "deny") {
                    ctx.db
                        .add_constraint(ctx.exploration_id, kind, text, Some(&ctx.worker_name))?;
                    count += 1;
                }
            }
            Ok(json!({"recorded_constraints": count}).to_string())
        }
        "add_intent" => {
            let summary = args
                .get("summary")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'summary'"))?;
            let instructions = args.get("instructions").and_then(|v| v.as_str()).unwrap_or("");
            let priority = args.get("priority").and_then(|v| v.as_i64()).unwrap_or(50) as i32;
            let asset_ids: Vec<i64> = args
                .get("asset_ids")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
                .unwrap_or_default();
            let parent_id = args.get("parent_id").and_then(|v| v.as_i64());

            let node = ctx.db.add_node(
                ctx.exploration_id,
                "intent",
                json!({
                    "summary": summary,
                    "instructions": instructions,
                    "asset_ids": asset_ids
                }),
                priority,
                "open",
                Some(&ctx.worker_name),
            )?;
            if let Some(pid) = parent_id {
                let _ = ctx.db.add_edge(ctx.exploration_id, pid, node.id, "spawns");
            }
            for aid in asset_ids {
                let _ = ctx.db.link_anchor(node.id, aid);
            }
            Ok(json!({"intent_id": node.id, "state": "open"}).to_string())
        }
        "prove_goal" => {
            let goal_id = args
                .get("goal_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| anyhow!("missing 'goal_id'"))?;
            let reason = args.get("reason").and_then(|v| v.as_str()).unwrap_or("proven");
            let proof_node_id = args.get("proof_node_id").and_then(|v| v.as_i64());
            ctx.db.update_node_state(goal_id, "met", Some(reason))?;
            if let Some(pid) = proof_node_id {
                let _ = ctx.db.add_edge(ctx.exploration_id, pid, goal_id, "proves");
            }
            // Check if all goals are met
            let goals = ctx.db.list_nodes(ctx.exploration_id, Some("goal"))?;
            let all_met = !goals.is_empty()
                && goals
                    .iter()
                    .all(|g| g.state == "met" || g.state == "abandoned");
            if all_met {
                ctx.db.update_task_status(ctx.exploration_id, "achieved")?;
            }
            Ok(json!({"goal_id": goal_id, "state": "met", "task_achieved": all_met}).to_string())
        }
        "add_hint" => {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'text'"))?;
            let node = ctx.db.add_node(
                ctx.exploration_id,
                "hint",
                json!({"text": text}),
                0,
                "active",
                Some(&ctx.worker_name),
            )?;
            Ok(json!({"hint_id": node.id}).to_string())
        }
        "insert_assets" => {
            let items = args
                .get("assets")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow!("missing 'assets' array"))?;
            let mut ids = Vec::new();
            for item in items {
                let asset = NewAsset {
                    asset_type: item
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("endpoint")
                        .to_string(),
                    company_id: None,
                    domain: item.get("domain").and_then(|v| v.as_str()).map(str::to_string),
                    root_domain: item.get("root_domain").and_then(|v| v.as_str()).map(str::to_string),
                    ip: item.get("ip").and_then(|v| v.as_str()).map(str::to_string),
                    port: item.get("port").and_then(|v| v.as_i64()).map(|n| n as i32),
                    url: item.get("url").and_then(|v| v.as_str()).map(str::to_string),
                    method: item.get("method").and_then(|v| v.as_str()).map(str::to_string),
                    service_name: item.get("service_name").and_then(|v| v.as_str()).map(str::to_string),
                    status_code: item.get("status_code").and_then(|v| v.as_i64()).map(|n| n as i32),
                    page_title: item.get("page_title").and_then(|v| v.as_str()).map(str::to_string),
                    technologies: item
                        .get("technologies")
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                        .unwrap_or_default(),
                    extra: item.get("extra").cloned().unwrap_or(json!({})),
                };
                let rec = ctx.db.upsert_asset(&asset, ctx.owner_node_id)?;
                ids.push(rec.id);
            }
            Ok(json!({"upserted_asset_ids": ids}).to_string())
        }
        "list_assets" => {
            let asset_type = args.get("type").and_then(|v| v.as_str());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            let list = ctx.db.list_assets(asset_type, limit)?;
            Ok(serde_json::to_string_pretty(&list)?)
        }
        "record_fact" => {
            let summary = args
                .get("summary")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'summary'"))?;
            let source = args.get("source").and_then(|v| v.as_str()).unwrap_or("inference");
            let detail = args.get("detail").and_then(|v| v.as_str()).unwrap_or("");
            let node = ctx.db.add_node(
                ctx.exploration_id,
                "fact",
                json!({"summary": summary, "source": source, "detail": detail}),
                0,
                "confirmed",
                Some(&ctx.worker_name),
            )?;
            if let Some(owner) = ctx.owner_node_id {
                let _ = ctx.db.add_edge(ctx.exploration_id, owner, node.id, "yields");
            }
            Ok(json!({"fact_id": node.id}).to_string())
        }
        "report_finding" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'name'"))?;
            let vuln_class = args.get("vuln_class").and_then(|v| v.as_str()).unwrap_or("Other");
            let severity = args.get("severity").and_then(|v| v.as_str()).unwrap_or("Medium");
            let confidence = args.get("confidence").and_then(|v| v.as_str()).unwrap_or("high");
            let proof_basis = args
                .get("proof_basis")
                .and_then(|v| v.as_str())
                .unwrap_or("executed-live");
            let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("");
            let poc = args.get("poc").and_then(|v| v.as_str()).unwrap_or("");
            let measured_impact = args
                .get("measured_impact")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let remediation = args.get("remediation").and_then(|v| v.as_str()).unwrap_or("");

            let node = ctx.db.add_node(
                ctx.exploration_id,
                "finding",
                json!({
                    "name": name,
                    "vulnclass": vuln_class,
                    "severity": severity,
                    "summary": summary,
                    "evidence": {"poc": poc}
                }),
                100,
                "confirmed",
                Some(&ctx.worker_name),
            )?;
            if let Some(owner) = ctx.owner_node_id {
                let _ = ctx.db.add_edge(ctx.exploration_id, owner, node.id, "yields");
            }
            let finding = ctx.db.create_finding(
                ctx.exploration_id,
                Some(node.id),
                name,
                vuln_class,
                severity,
                confidence,
                proof_basis,
                summary,
                poc,
                measured_impact,
                remediation,
            )?;

            // Bind any supplied traffic_refs with verbatim quote verification
            let mut verified_refs = 0usize;
            if let Some(refs) = args.get("traffic_refs").and_then(|v| v.as_array()) {
                for r in refs {
                    if let Some(tid) = r.get("traffic_id").and_then(|v| v.as_str()) {
                        let quote = r.get("quote").and_then(|v| v.as_str()).unwrap_or("");
                        if let Ok(true) = ctx.traffic.bind_evidence_with_quote(finding.id, tid, quote) {
                            verified_refs += 1;
                        }
                    }
                }
            }
            Ok(json!({
                "finding_id": finding.id,
                "node_id": node.id,
                "verified_evidence_count": verified_refs
            })
            .to_string())
        }
        "list_findings" => {
            let list = ctx.db.list_findings(Some(ctx.exploration_id))?;
            Ok(serde_json::to_string_pretty(&list)?)
        }
        "bash_exec" => {
            let cmd = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'command'"))?;
            let timeout_secs = args.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(60).min(300);
            run_shell_command(cmd, timeout_secs).await
        }
        "web_fetch" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'url'"))?;
            let method_str = args
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_ascii_uppercase();
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");

            // Check GET cache in egress governor
            let cache_key = format!("{}:{}", method_str, url);
            if method_str == "GET" {
                if let Some(cached) = ctx.egress.cache_get(&cache_key) {
                    return Ok(cached);
                }
            }

            ctx.egress.pace(url).await;
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?;
            let method = reqwest::Method::from_bytes(method_str.as_bytes())?;
            let mut req = client.request(method, url);
            let mut req_head = format!("{} {} HTTP/1.1\r\n", method_str, url);
            if let Some(ua) = ctx.egress.profile().user_agent {
                req = req.header("user-agent", &ua);
                req_head.push_str(&format!("User-Agent: {}\r\n", ua));
            }
            if let Some(hdrs) = args.get("headers").and_then(|v| v.as_object()) {
                for (k, v) in hdrs {
                    if let Some(vs) = v.as_str() {
                        req = req.header(k.as_str(), vs);
                        req_head.push_str(&format!("{}: {}\r\n", k, vs));
                    }
                }
            }
            if !body.is_empty() {
                req = req.body(body.to_string());
            }

            let start = Instant::now();
            let resp = req.send().await?;
            let status = resp.status();
            if status.as_u16() == 429 || status.as_u16() == 503 {
                let ra = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                ctx.egress.record_backoff(url, ra);
            }
            let ct = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let mut resp_head = format!("HTTP/1.1 {}\r\n", status);
            for (k, v) in resp.headers() {
                resp_head.push_str(&format!("{}: {}\r\n", k, v.to_str().unwrap_or("")));
            }
            let resp_bytes = resp.bytes().await?;
            let dur = start.elapsed().as_millis() as i64;

            let ex = ctx.traffic.record_exchange(
                Some(ctx.exploration_id),
                &method_str,
                url,
                status.as_u16() as i32,
                &ct,
                &req_head,
                &resp_head,
                body.as_bytes(),
                &resp_bytes,
                dur,
            )?;

            let body_preview: String = String::from_utf8_lossy(&resp_bytes)
                .chars()
                .take(12_000)
                .collect();
            let result = json!({
                "traffic_id": ex.id,
                "status": status.as_u16(),
                "content_type": ct,
                "headers": resp_head,
                "body": body_preview
            })
            .to_string();
            if method_str == "GET" && status.is_success() {
                ctx.egress.cache_put(cache_key, result.clone());
            }
            Ok(result)
        }
        "raw_http" => {
            let req: RawHttpRequest = serde_json::from_value(args.clone())?;
            let res = send_raw_http(&req).await?;
            let ex = ctx.traffic.record_exchange(
                Some(ctx.exploration_id),
                &req.method,
                &req.url,
                res.status_code as i32,
                "",
                &res.raw_request,
                &res.raw_response_head,
                req.body.as_bytes(),
                res.body.as_bytes(),
                res.duration_ms as i64,
            )?;
            Ok(json!({"traffic_id": ex.id, "result": res}).to_string())
        }
        "race_http" => {
            let req: RaceHttpRequest = serde_json::from_value(args.clone())?;
            let res = run_race_http(&req).await?;
            Ok(serde_json::to_string_pretty(&res)?)
        }
        "oob_allocate" => {
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("probe");
            let probe = ctx
                .oob
                .allocate(ctx.exploration_id, ctx.owner_node_id, label)?;
            Ok(serde_json::to_string_pretty(&probe)?)
        }
        "oob_poll" => {
            let token = args.get("token").and_then(|v| v.as_str());
            let events = ctx.oob.poll_task(ctx.exploration_id, token);
            Ok(serde_json::to_string_pretty(&events)?)
        }
        "traffic_search" => {
            let host = args.get("host").and_then(|v| v.as_str());
            let query = args.get("query").and_then(|v| v.as_str());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(20) as usize;
            let list = ctx
                .db
                .search_traffic(Some(ctx.exploration_id), host, query, limit)?;
            Ok(serde_json::to_string_pretty(&list)?)
        }
        "traffic_get" => {
            let id = args
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'id'"))?;
            let ex = ctx
                .db
                .get_traffic_exchange(id)?
                .ok_or_else(|| anyhow!("traffic exchange '{}' not found", id))?;
            let req_body = String::from_utf8_lossy(&ctx.traffic.read_blob(&ex.req_hash)?)
                .chars()
                .take(8000)
                .collect::<String>();
            let resp_body = String::from_utf8_lossy(&ctx.traffic.read_blob(&ex.resp_hash)?)
                .chars()
                .take(12000)
                .collect::<String>();
            Ok(json!({
                "exchange": ex,
                "request_body": req_body,
                "response_body": resp_body
            })
            .to_string())
        }
        "todo_write" => {
            let items: Vec<String> = args
                .get("items")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            ctx.todos
                .lock()
                .unwrap()
                .insert(ctx.exploration_id, items.clone());
            Ok(json!({"saved_todos": items.len()}).to_string())
        }
        other => Err(anyhow!("unknown tool '{}'", other)),
    }
}

async fn run_shell_command(command: &str, timeout_secs: u64) -> Result<String> {
    #[cfg(windows)]
    let child = Command::new("powershell")
        .args(["-NoProfile", "-Command", command])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    #[cfg(not(windows))]
    let child = Command::new("bash")
        .args(["-c", command])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let output = timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
        .map_err(|_| anyhow!("command timed out after {}s", timeout_secs))??;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut combined = format!("exit_code={}\n", output.status.code().unwrap_or(-1));
    if !stdout.is_empty() {
        combined.push_str("--- stdout ---\n");
        combined.push_str(&stdout.chars().take(12_000).collect::<String>());
    }
    if !stderr.is_empty() {
        combined.push_str("\n--- stderr ---\n");
        combined.push_str(&stderr.chars().take(4_000).collect::<String>());
    }
    Ok(combined)
}

// -----------------------------------------------------------------------------
// Tool JSON Schema definitions
// -----------------------------------------------------------------------------
fn def_graph_overview() -> ToolDefinition {
    ToolDefinition {
        name: "graph_overview".into(),
        description: "Read the current task's exploration graph, goals, intents, facts, scope, and asset coverage.".into(),
        input_schema: json!({"type": "object", "properties": {}}),
    }
}

fn def_node_detail() -> ToolDefinition {
    ToolDefinition {
        name: "node_detail".into(),
        description: "Fetch the full JSON payload and state of an exploration graph node by ID.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"id": {"type": "integer"}},
            "required": ["id"]
        }),
    }
}

fn def_set_goals() -> ToolDefinition {
    ToolDefinition {
        name: "set_goals".into(),
        description: "Create one or more concrete goal nodes for the task.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"goals": {"type": "array", "items": {"type": "string"}}},
            "required": ["goals"]
        }),
    }
}

fn def_set_constraints() -> ToolDefinition {
    ToolDefinition {
        name: "set_constraints".into(),
        description: "Record allow/deny operational constraints for this task.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "constraints": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "kind": {"type": "string", "enum": ["allow", "deny"]},
                            "text": {"type": "string"}
                        },
                        "required": ["kind", "text"]
                    }
                }
            },
            "required": ["constraints"]
        }),
    }
}

fn def_add_intent() -> ToolDefinition {
    ToolDefinition {
        name: "add_intent".into(),
        description: "Dispatch a focused exploration intent into the worker frontier queue.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string"},
                "instructions": {"type": "string"},
                "priority": {"type": "integer"},
                "asset_ids": {"type": "array", "items": {"type": "integer"}},
                "parent_id": {"type": "integer"}
            },
            "required": ["summary"]
        }),
    }
}

fn def_prove_goal() -> ToolDefinition {
    ToolDefinition {
        name: "prove_goal".into(),
        description: "Mark a goal node as met once verified evidence satisfies it.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "goal_id": {"type": "integer"},
                "reason": {"type": "string"},
                "proof_node_id": {"type": "integer"}
            },
            "required": ["goal_id", "reason"]
        }),
    }
}

fn def_add_hint() -> ToolDefinition {
    ToolDefinition {
        name: "add_hint".into(),
        description: "Attach a strategic hint node to the exploration graph.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"]
        }),
    }
}

fn def_insert_assets() -> ToolDefinition {
    ToolDefinition {
        name: "insert_assets".into(),
        description: "Upsert discovered target assets (root_domain, subdomain, ip, service, app, endpoint) into the global asset graph.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "assets": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "type": {"type": "string", "enum": ["root_domain","subdomain","ip","service","app","endpoint"]},
                            "domain": {"type": "string"},
                            "ip": {"type": "string"},
                            "port": {"type": "integer"},
                            "url": {"type": "string"},
                            "method": {"type": "string"},
                            "status_code": {"type": "integer"},
                            "page_title": {"type": "string"},
                            "technologies": {"type": "array", "items": {"type": "string"}}
                        },
                        "required": ["type"]
                    }
                }
            },
            "required": ["assets"]
        }),
    }
}

fn def_list_assets() -> ToolDefinition {
    ToolDefinition {
        name: "list_assets".into(),
        description: "List known assets from the shared asset graph.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "type": {"type": "string"},
                "limit": {"type": "integer"}
            }
        }),
    }
}

fn def_record_fact() -> ToolDefinition {
    ToolDefinition {
        name: "record_fact".into(),
        description: "Record a verified observation or negative test conclusion into the exploration graph.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string"},
                "source": {"type": "string", "enum": ["target_response","tool_output","third_party_intel","operator_input","inference"]},
                "detail": {"type": "string"}
            },
            "required": ["summary", "source"]
        }),
    }
}

fn def_report_finding() -> ToolDefinition {
    ToolDefinition {
        name: "report_finding".into(),
        description: "Report a reproduced vulnerability with PoC, measured impact, and optional traffic_refs.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "vuln_class": {"type": "string"},
                "severity": {"type": "string", "enum": ["Critical","High","Medium","Low"]},
                "confidence": {"type": "string", "enum": ["high","medium","low"]},
                "proof_basis": {"type": "string", "enum": ["executed-live","executed-lab","static-analysis-unexecuted"]},
                "summary": {"type": "string"},
                "poc": {"type": "string"},
                "measured_impact": {"type": "string"},
                "remediation": {"type": "string"},
                "traffic_refs": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "traffic_id": {"type": "string"},
                            "quote": {"type": "string"}
                        },
                        "required": ["traffic_id"]
                    }
                }
            },
            "required": ["name", "severity", "summary", "poc"]
        }),
    }
}

fn def_list_findings() -> ToolDefinition {
    ToolDefinition {
        name: "list_findings".into(),
        description: "List findings already recorded for this task.".into(),
        input_schema: json!({"type": "object", "properties": {}}),
    }
}

fn def_bash_exec() -> ToolDefinition {
    ToolDefinition {
        name: "bash_exec".into(),
        description: "Execute a shell command (subject to interception rules and scope gate).".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "command": {"type": "string"},
                "timeout_secs": {"type": "integer"}
            },
            "required": ["command"]
        }),
    }
}

fn def_web_fetch() -> ToolDefinition {
    ToolDefinition {
        name: "web_fetch".into(),
        description: "Send an HTTP(S) request through the egress noise governor and record the exchange to the traffic store.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "url": {"type": "string"},
                "method": {"type": "string"},
                "headers": {"type": "object"},
                "body": {"type": "string"}
            },
            "required": ["url"]
        }),
    }
}

fn def_raw_http() -> ToolDefinition {
    ToolDefinition {
        name: "raw_http".into(),
        description: "Send a byte-preserving raw HTTP/1.1 request without header normalization (supports raw_wire for desync/smuggling).".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "method": {"type": "string"},
                "url": {"type": "string"},
                "headers": {"type": "array", "items": {"type": "object", "properties": {"name": {"type": "string"}, "value": {"type": "string"}}}},
                "body": {"type": "string"},
                "raw_wire": {"type": "string"}
            },
            "required": ["url"]
        }),
    }
}

fn def_race_http() -> ToolDefinition {
    ToolDefinition {
        name: "race_http".into(),
        description: "Send 2..32 synchronized HTTP/1.1 requests using last-byte barrier synchronization to test race conditions.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "single": {"type": "object"},
                "count": {"type": "integer"},
                "requests": {"type": "array"}
            }
        }),
    }
}

fn def_oob_allocate() -> ToolDefinition {
    ToolDefinition {
        name: "oob_allocate".into(),
        description: "Allocate a task-scoped Out-of-Band HTTP callback URL for blind SSRF/XXE/RCE verification.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"label": {"type": "string"}}
        }),
    }
}

fn def_oob_poll() -> ToolDefinition {
    ToolDefinition {
        name: "oob_poll".into(),
        description: "Check received OOB callbacks for this task.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"token": {"type": "string"}}
        }),
    }
}

fn def_traffic_search() -> ToolDefinition {
    ToolDefinition {
        name: "traffic_search".into(),
        description: "Search recorded HTTP traffic exchanges for this task.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "host": {"type": "string"},
                "query": {"type": "string"},
                "limit": {"type": "integer"}
            }
        }),
    }
}

fn def_traffic_get() -> ToolDefinition {
    ToolDefinition {
        name: "traffic_get".into(),
        description: "Fetch full headers and body preview of a recorded HTTP exchange by ID.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"id": {"type": "string"}},
            "required": ["id"]
        }),
    }
}

fn def_todo_write() -> ToolDefinition {
    ToolDefinition {
        name: "todo_write".into(),
        description: "Save your persistent per-task planning checklist across planner wake-ups.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"items": {"type": "array", "items": {"type": "string"}}},
            "required": ["items"]
        }),
    }
}

#[allow(dead_code)]
fn _unused_raw_header(_: RawHeader) {}
