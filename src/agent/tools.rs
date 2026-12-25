use crate::agent::retest::RetestClaim;
use crate::browser::BrowserClient;
use crate::compare::carry_judgement;
use crate::db::{Database, NewAsset, NewFindingVerification};
use crate::egress::EgressGovernor;
use crate::llm::ToolDefinition;
use crate::oob::OobStore;
use crate::security::intercept::{is_haven, target_matches_scope, target_of};
use crate::tr;
use crate::traffic::TrafficManager;
use crate::wire::{run_race_http, send_raw_http, RaceHttpRequest, RawHeader, RawHttpRequest};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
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
    pub browser: BrowserClient,
    pub exploration_id: i64,
    pub owner_node_id: Option<i64>,
    pub worker_name: String,
    pub todos: Arc<Mutex<HashMap<i64, Vec<String>>>>,
    /// Answers of retests, by scan.
    pub claims: Arc<Mutex<HashMap<i64, RetestClaim>>>,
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
        def_list_task_credentials(),
        def_read_skill(),
        def_todo_write(),
    ]
}

pub fn verify_tools() -> Vec<ToolDefinition> {
    vec![
        def_list_task_credentials(),
        def_auth_login(),
        def_browser_navigate(),
        def_browser_snapshot(),
        def_browser_click(),
        def_browser_fill(),
        def_identity_diff(),
        def_list_findings(),
        def_traffic_get(),
        def_verify_finding(),
    ]
}

pub fn retest_tools() -> Vec<ToolDefinition> {
    vec![
        def_list_task_credentials(),
        def_auth_login(),
        def_browser_navigate(),
        def_browser_snapshot(),
        def_browser_click(),
        def_browser_fill(),
        def_identity_diff(),
        def_web_fetch(),
        def_raw_http(),
        def_traffic_get(),
        def_report_retest(),
    ]
}

pub fn worker_tools() -> Vec<ToolDefinition> {
    vec![
        def_web_fetch(),
        def_browser_navigate(),
        def_browser_snapshot(),
        def_browser_click(),
        def_browser_fill(),
        def_list_task_credentials(),
        def_auth_login(),
        def_identity_diff(),
        def_read_skill(),
        def_bash_exec(),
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

/// Tahap peta-uji otonom (Fase 4): set browser untuk login per-role, plus KEDUA
/// tool pelaporan agar satu agen bisa memunculkan Kerentanan (report_finding) dan
/// Bug Fungsional (report_functional_bug) di bawah identitas yang sama.
pub fn functional_tools() -> Vec<ToolDefinition> {
    vec![
        def_list_task_credentials(),
        def_auth_login(),
        def_browser_navigate(),
        def_browser_snapshot(),
        def_browser_click(),
        def_browser_fill(),
        def_identity_diff(),
        def_raw_http(),
        def_traffic_get(),
        def_list_findings(),
        def_report_finding(),
        def_report_functional_bug(),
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
                ctx.db.finish_task(ctx.exploration_id, "goals_met")?;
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
            let list = ctx.db.list_website_assets(ctx.exploration_id, asset_type, limit)?;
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

            carry_judgement(&ctx.db, &finding)?;
            ctx.db.enqueue_fix(finding.id)?;

            // Verifikasi empiris: promosikan dugaan statis foxguard yang
            // tereproduksi oleh Temuan hidup ini (belum_terbukti → terbukti).
            let ftext = format!("{name} {vuln_class} {summary} {poc} {measured_impact} {remediation}");
            let _ = crate::foxguard::correlate::confirm_leads(
                &ctx.db,
                ctx.exploration_id,
                node.id,
                &ftext,
            );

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
            run_shell_command(cmd, timeout_secs, &shell_folder(ctx.exploration_id)).await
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
            let cache_key = answer_key(ctx.exploration_id, url, args.get("headers"));
            if method_str == "GET" {
                if let Some(cached) = ctx.egress.cache_get(&cache_key) {
                    return Ok(cached);
                }
            }

            ctx.egress.pace(url).await;
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .redirect(redirects_in_scope(ctx)?)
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

            let body_str = String::from_utf8_lossy(&resp_bytes);
            let (body_preview, extracted) = smart_response_preview(url, &ct, &body_str, 3500);
            let mut result_obj = json!({
                "traffic_id": ex.id,
                "status": status.as_u16(),
                "content_type": ct,
                "body_len": resp_bytes.len(),
                "headers": resp_head.chars().take(1200).collect::<String>(),
                "body": body_preview
            });
            if !extracted.is_null() {
                result_obj["extracted"] = extracted;
            }
            let result = result_obj.to_string();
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
        "read_skill" => {
            let slug = args
                .get("slug")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'slug'"))?;
            let list = ctx.db.list_skills()?;
            let found = list
                .into_iter()
                .find(|s| s.slug.eq_ignore_ascii_case(slug) || s.name.to_ascii_lowercase().contains(&slug.to_ascii_lowercase()))
                .ok_or_else(|| anyhow!("skill '{}' not found", slug))?;
            Ok(found.content)
        }
        "list_task_credentials" => {
            let creds = ctx.db.list_credentials_for_task(ctx.exploration_id)?;
            let safe: Vec<Value> = creds
                .into_iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "role_label": c.role_label,
                        "username": c.username,
                        "login_url": c.login_url,
                        "has_password": c.has_password,
                        "has_auth_header": c.has_auth_header,
                        "has_cookies": c.has_cookies,
                        "notes": c.notes
                    })
                })
                .collect();
            Ok(serde_json::to_string_pretty(&safe)?)
        }
        "auth_login" => {
            let cred_id = args
                .get("credential_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| anyhow!("missing 'credential_id'"))?;
            let cred = ctx
                .db
                .credential_for_task(ctx.exploration_id, cred_id)?
                .ok_or_else(|| anyhow!("credential #{} not found", cred_id))?;
            let url = args
                .get("login_url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(cred.login_url.as_str());
            if url.trim().is_empty() {
                return Err(anyhow!("no login_url configured on credential or passed as argument"));
            }
            let u_field = args.get("username_field").and_then(|v| v.as_str()).unwrap_or("email");
            let p_field = args.get("password_field").and_then(|v| v.as_str()).unwrap_or("password");
            let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("json");

            ctx.egress.pace(url).await;
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(25))
                .redirect(reqwest::redirect::Policy::none())
                .build()?;
            let req = if format == "form" {
                client
                    .post(url)
                    .form(&[(u_field, cred.username.as_str()), (p_field, cred.password.as_str())])
            } else {
                client.post(url).json(&json!({ u_field: cred.username, p_field: cred.password }))
            };
            let resp = req.send().await?;
            let status = resp.status().as_u16();
            let mut set_cookies = Vec::new();
            for val in resp.headers().get_all("set-cookie") {
                if let Ok(s) = val.to_str() {
                    if let Some(kv) = s.split(';').next() {
                        set_cookies.push(kv.trim().to_string());
                    }
                }
            }
            let cookie_str = set_cookies.join("; ");
            let body_text = resp.text().await.unwrap_or_default();
            let mut extracted_token = String::new();
            if let Ok(jv) = serde_json::from_str::<Value>(&body_text) {
                for ptr in ["/token", "/access_token", "/data/token", "/data/access_token", "/jwt"] {
                    if let Some(t) = jv.pointer(ptr).and_then(|v| v.as_str()) {
                        extracted_token = format!("Bearer {}", t);
                        break;
                    }
                }
            }
            ctx.db.update_credential_session(
                cred.id,
                if extracted_token.is_empty() { None } else { Some(&extracted_token) },
                if cookie_str.is_empty() { None } else { Some(&cookie_str) },
            )?;
            Ok(json!({
                "credential_id": cred.id,
                "role_label": cred.role_label,
                "status": status,
                "captured_cookies_count": set_cookies.len(),
                "captured_bearer_token": !extracted_token.is_empty(),
                "body_preview": body_text.chars().take(600).collect::<String>()
            })
            .to_string())
        }
        "identity_diff" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'url'"))?;
            let method = args.get("method").and_then(|v| v.as_str()).unwrap_or("GET");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let res = run_identity_diff_for_task(&ctx.db, &ctx.egress, &ctx.traffic, ctx.exploration_id, url, method, body).await?;
            Ok(serde_json::to_string_pretty(&res)?)
        }
        "browser_navigate" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'url'"))?;
            let res = ctx.browser.navigate(ctx.exploration_id, url).await?;
            // Auto-harvest discovered XHR/Fetch URLs into Asset Graph
            if let Some(arr) = res.get("recent_network").and_then(|v| v.as_array()) {
                for item in arr {
                    if let (Some(u), Some(m)) = (
                        item.get("url").and_then(|v| v.as_str()),
                        item.get("method").and_then(|v| v.as_str()),
                    ) {
                        if u.contains("/api") || item.get("resource_type").and_then(|v| v.as_str()) != Some("document") {
                            let _ = ctx.db.upsert_asset(
                                &NewAsset {
                                    asset_type: "endpoint".into(),
                                    company_id: None,
                                    domain: url::Url::parse(u).ok().and_then(|p| p.host_str().map(str::to_string)),
                                    root_domain: None,
                                    ip: None,
                                    port: None,
                                    url: Some(u.to_string()),
                                    method: Some(m.to_string()),
                                    service_name: Some("http".into()),
                                    status_code: item.get("status").and_then(|v| v.as_i64()).map(|n| n as i32),
                                    page_title: None,
                                    technologies: vec![],
                                    extra: json!({"discovered_by": "playwright"}),
                                },
                                ctx.owner_node_id,
                            );
                        }
                    }
                }
            }
            Ok(serde_json::to_string(&res)?)
        }
        "browser_snapshot" => {
            let res = ctx.browser.snapshot(ctx.exploration_id).await?;
            Ok(serde_json::to_string(&res)?)
        }
        "browser_click" => {
            let r = args
                .get("ref")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'ref'"))?;
            let res = ctx.browser.click(ctx.exploration_id, r).await?;
            Ok(serde_json::to_string(&res)?)
        }
        "browser_fill" => {
            let r = args
                .get("ref")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("missing 'ref'"))?;
            let (val, is_secret) = if let Some(cid) = args.get("credential_id").and_then(|v| v.as_i64()) {
                let cred = ctx
                    .db
                    .credential_for_task(ctx.exploration_id, cid)?
                    .ok_or_else(|| anyhow!("credential #{} not found", cid))?;
                let field = args.get("field").and_then(|v| v.as_str()).unwrap_or("username");
                if field == "password" {
                    (cred.password, true)
                } else {
                    (cred.username, false)
                }
            } else {
                (
                    args.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    false,
                )
            };
            let res = ctx.browser.fill(ctx.exploration_id, r, &val, is_secret).await?;
            Ok(serde_json::to_string(&res)?)
        }
        "verify_finding" => {
            let finding_id = args
                .get("finding_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| anyhow!("missing 'finding_id'"))?;
            let outcome = args.get("outcome").and_then(|v| v.as_str()).unwrap_or("");
            if !matches!(outcome, "verified" | "not_reproduced" | "skipped" | "blocked") {
                return Err(anyhow!(
                    "invalid outcome '{}' (expected verified|not_reproduced|skipped|blocked)",
                    outcome
                ));
            }
            let belongs = ctx
                .db
                .list_findings(Some(ctx.exploration_id))?
                .into_iter()
                .any(|f| f.id == finding_id);
            if !belongs {
                return Err(anyhow!("finding #{} not found in this task", finding_id));
            }
            let id = ctx.db.record_finding_verification(&NewFindingVerification {
                finding_id,
                task_id: ctx.exploration_id,
                role_label: args.get("role_label").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                outcome: outcome.to_string(),
                notes: args.get("notes").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                evidence_url: args.get("evidence_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                traffic_id: args.get("traffic_id").and_then(|v| v.as_str()).map(str::to_string),
                screenshot_b64: String::new(),
            })?;
            Ok(json!({"verification_id": id, "finding_id": finding_id, "outcome": outcome}).to_string())
        }
        "report_retest" => {
            let flag = |name: &str| {
                let value = args.get(name).ok_or_else(|| anyhow!("missing '{}'", name))?;
                value
                    .as_bool()
                    .or_else(|| value.as_str().and_then(|s| s.trim().to_lowercase().parse().ok()))
                    .ok_or_else(|| anyhow!("'{}' must be true or false", name))
            };
            let notes = args.get("notes").and_then(|v| v.as_str()).unwrap_or("");
            let claim = RetestClaim {
                poc_works: flag("poc_works")?,
                page_works: flag("page_works")?,
                notes: notes.chars().take(800).collect(),
            };
            ctx.claims.lock().unwrap().insert(ctx.exploration_id, claim);
            Ok(json!({"ok": true}).to_string())
        }
        "report_functional_bug" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| anyhow!("missing 'name'"))?;
            let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("");
            let poc = args.get("poc").and_then(|v| v.as_str()).unwrap_or("");
            let measured_impact = args
                .get("measured_impact")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let remediation = args.get("remediation").and_then(|v| v.as_str()).unwrap_or("");
            let severity = args.get("severity").and_then(|v| v.as_str()).unwrap_or("Medium");

            let node = ctx.db.add_node(
                ctx.exploration_id,
                "finding",
                json!({
                    "name": name,
                    "finding_type": "fungsional",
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
            let finding = ctx.db.create_functional_bug(
                ctx.exploration_id,
                Some(node.id),
                name,
                summary,
                poc,
                measured_impact,
                remediation,
                severity,
            )?;
            carry_judgement(&ctx.db, &finding)?;
            ctx.db.enqueue_fix(finding.id)?;
            Ok(json!({"finding_id": finding.id, "node_id": node.id}).to_string())
        }
        other => Err(anyhow!("unknown tool '{}'", other)),
    }
}

/// Follow a redirect only to where the AI may go without asking. It sees any
/// other redirect as the answer and has to request that address itself.
fn redirects_in_scope(ctx: &ToolContext) -> Result<reqwest::redirect::Policy> {
    let gated = ctx.db.get_task(ctx.exploration_id)?.is_none_or(|t| t.target_gate);
    let scopes = if gated { ctx.db.list_task_scope(ctx.exploration_id)? } else { vec![] };
    Ok(reqwest::redirect::Policy::custom(move |attempt| {
        let (from, to) = (attempt.previous().last().and_then(target_of), target_of(attempt.url()));
        let Some(to) = to else {
            return attempt.stop();
        };
        let known = scopes.is_empty() || from.as_ref() == Some(&to) || target_matches_scope(&to.host, to.port, &scopes);
        if is_haven(&to) || !known || attempt.previous().len() > 10 {
            attempt.stop()
        } else {
            attempt.follow()
        }
    }))
}

/// Under what a GET answer is remembered. Another scan, or the same one with
/// another login, must ask for itself.
pub(super) fn answer_key(exploration_id: i64, url: &str, headers: Option<&Value>) -> String {
    format!("{exploration_id} {url} {}", headers.unwrap_or(&Value::Null))
}

/// Where the shell commands of a scan run, so that files such as a cookie jar
/// are not shared with another scan.
pub(super) fn shell_folder(exploration_id: i64) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("huntr-{}", std::process::id())).join(format!("scan-{exploration_id}"))
}

async fn run_shell_command(command: &str, timeout_secs: u64, folder: &std::path::Path) -> Result<String> {
    std::fs::create_dir_all(folder)?;
    #[cfg(windows)]
    let child = {
        let git_bash_candidates = [
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files\Git\usr\bin\bash.exe",
            r"C:\Program Files (x86)\Git\bin\bash.exe",
        ];
        if let Some(bash_path) = git_bash_candidates
            .iter()
            .find(|p| std::path::Path::new(p).exists())
        {
            let mut cmd = Command::new(bash_path);
            cmd.kill_on_drop(true)
                .current_dir(folder)
                .args(["-c", command])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            crate::pack::spawn::hidden(&mut cmd);
            cmd.spawn()?
        } else {
            let wrapped = format!(
                "Remove-Item Alias:curl -Force -ErrorAction SilentlyContinue; {}",
                command
            );
            let mut cmd = Command::new("powershell");
            cmd.kill_on_drop(true)
                .current_dir(folder)
                .args(["-NoProfile", "-Command", &wrapped])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            crate::pack::spawn::hidden(&mut cmd);
            cmd.spawn()?
        }
    };

    #[cfg(not(windows))]
    let child = {
        let mut cmd = Command::new("bash");
        cmd.kill_on_drop(true)
            .current_dir(folder)
            .args(["-c", command])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::pack::spawn::hidden(&mut cmd);
        cmd.spawn()?
    };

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
                "instructions": {"type": ["string", "null"]},
                "priority": {"type": ["integer", "null"]},
                "asset_ids": {"type": ["array", "null"], "items": {"type": "integer"}},
                "parent_id": {"type": ["integer", "null"]}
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
                "proof_node_id": {"type": ["integer", "null"]}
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
                            "domain": {"type": ["string", "null"]},
                            "ip": {"type": ["string", "null"]},
                            "port": {"type": ["integer", "null"]},
                            "url": {"type": ["string", "null"]},
                            "method": {"type": ["string", "null"]},
                            "status_code": {"type": ["integer", "null"]},
                            "page_title": {"type": ["string", "null"]},
                            "technologies": {"type": ["array", "null"], "items": {"type": "string"}}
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
                "type": {"type": ["string", "null"]},
                "limit": {"type": ["integer", "null"]}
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
                "source": {"type": "string", "enum": ["target_response","tool_output","third_party_intel","operator_input","inference","static_analysis"]},
                "detail": {"type": ["string", "null"]}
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
                "vuln_class": {"type": ["string", "null"]},
                "severity": {"type": "string", "enum": ["Critical","High","Medium","Low"]},
                "confidence": {"type": ["string", "null"], "enum": ["high","medium","low",null]},
                "proof_basis": {"type": ["string", "null"], "enum": ["executed-live","executed-lab","static-analysis-unexecuted",null]},
                "summary": {"type": "string"},
                "poc": {"type": "string", "description": "First line: the request itself, e.g. `GET /search?q=<payload>`. Then the steps and what comes back"},
                "measured_impact": {"type": ["string", "null"]},
                "remediation": {"type": ["string", "null"]},
                "traffic_refs": {
                    "type": ["array", "null"],
                    "items": {
                        "type": "object",
                        "properties": {
                            "traffic_id": {"type": "string"},
                            "quote": {"type": ["string", "null"]}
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
                "timeout_secs": {"type": ["integer", "null"]}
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
                "method": {"type": ["string", "null"]},
                "headers": {"type": ["object", "null"]},
                "body": {"type": ["string", "null"]}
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
                "method": {"type": ["string", "null"]},
                "url": {"type": "string"},
                "headers": {"type": ["array", "null"], "items": {"type": "object", "properties": {"name": {"type": "string"}, "value": {"type": "string"}}}},
                "body": {"type": ["string", "null"]},
                "raw_wire": {"type": ["string", "null"]}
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
                "single": {"type": ["object", "null"]},
                "count": {"type": ["integer", "null"]},
                "requests": {"type": ["array", "null"]}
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
            "properties": {"label": {"type": ["string", "null"]}}
        }),
    }
}

fn def_oob_poll() -> ToolDefinition {
    ToolDefinition {
        name: "oob_poll".into(),
        description: "Check received OOB callbacks for this task.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"token": {"type": ["string", "null"]}}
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
                "host": {"type": ["string", "null"]},
                "query": {"type": ["string", "null"]},
                "limit": {"type": ["integer", "null"]}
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

fn def_read_skill() -> ToolDefinition {
    ToolDefinition {
        name: "read_skill".into(),
        description: "Read the full OWASP/BSSN or custom security playbook checklist by slug.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"slug": {"type": "string"}},
            "required": ["slug"]
        }),
    }
}

fn def_list_task_credentials() -> ToolDefinition {
    ToolDefinition {
        name: "list_task_credentials".into(),
        description: "List operator-supplied test accounts (roles, usernames, login URLs, session readiness) for authenticated & role-bypass testing.".into(),
        input_schema: json!({"type": "object", "properties": {}}),
    }
}

fn def_auth_login() -> ToolDefinition {
    ToolDefinition {
        name: "auth_login".into(),
        description: "Authenticate using a stored task credential ID and save its session cookies/JWT for subsequent identity_diff & authenticated probes.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "credential_id": {"type": "integer"},
                "login_url": {"type": ["string", "null"]},
                "username_field": {"type": ["string", "null"]},
                "password_field": {"type": ["string", "null"]},
                "format": {"type": ["string", "null"]}
            },
            "required": ["credential_id"]
        }),
    }
}

fn def_identity_diff() -> ToolDefinition {
    ToolDefinition {
        name: "identity_diff".into(),
        description: "Deterministically test one endpoint across ALL configured role sessions + Guest (unauthenticated) to detect IDOR / Role Bypass.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "url": {"type": "string"},
                "method": {"type": ["string", "null"]},
                "body": {"type": ["string", "null"]}
            },
            "required": ["url"]
        }),
    }
}

fn def_browser_navigate() -> ToolDefinition {
    ToolDefinition {
        name: "browser_navigate".into(),
        description: "Open a URL in the real Chromium browser (Playwright), render SPA/JS, capture XHR APIs & cookies, and return interactive elements [e1..eN].".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"url": {"type": "string"}},
            "required": ["url"]
        }),
    }
}

fn def_browser_snapshot() -> ToolDefinition {
    ToolDefinition {
        name: "browser_snapshot".into(),
        description: "Inspect interactive elements [e1..eN] and visible text on the current Playwright browser page.".into(),
        input_schema: json!({"type": "object", "properties": {}}),
    }
}

fn def_browser_click() -> ToolDefinition {
    ToolDefinition {
        name: "browser_click".into(),
        description: "Click an interactive element by its snapshot ref (e.g. 'e4') in the live Chromium browser.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"ref": {"type": "string"}},
            "required": ["ref"]
        }),
    }
}

fn def_report_retest() -> ToolDefinition {
    ToolDefinition {
        name: "report_retest".into(),
        description: "Report once whether the attack still works after the fix and whether the page still works for normal use.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "poc_works": {"type": "boolean"},
                "page_works": {"type": "boolean"},
                "notes": {"type": "string", "description": "What you sent and what came back"}
            },
            "required": ["poc_works", "page_works", "notes"]
        }),
    }
}

fn def_verify_finding() -> ToolDefinition {
    ToolDefinition {
        name: "verify_finding".into(),
        description: "Record the browser-verification outcome of a finding after re-confirming it with a real logged-in session. Set outcome to verified only with concrete executed evidence.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "finding_id": {"type": "integer"},
                "outcome": {"type": "string", "enum": ["verified", "not_reproduced", "skipped", "blocked"]},
                "role_label": {"type": ["string", "null"]},
                "notes": {"type": ["string", "null"]},
                "evidence_url": {"type": ["string", "null"]},
                "traffic_id": {"type": ["string", "null"]}
            },
            "required": ["finding_id", "outcome"]
        }),
    }
}

fn def_report_functional_bug() -> ToolDefinition {
    ToolDefinition {
        name: "report_functional_bug".into(),
        description: "Laporkan Bug Fungsional (bukan kerentanan): alur aplikasi yang tak berperilaku sebagaimana diharapkan, dikonfirmasi langsung di browser. summary memuat perilaku diharapkan vs aktual; poc memuat langkah reproduksi.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "summary": {"type": ["string", "null"]},
                "poc": {"type": ["string", "null"], "description": "First line: the request that fails, e.g. `POST /reports`. Then the steps"},
                "measured_impact": {"type": ["string", "null"]},
                "remediation": {"type": ["string", "null"]},
                "severity": {"type": ["string", "null"], "enum": ["Low", "Medium", "High", "Critical", null]}
            },
            "required": ["name"]
        }),
    }
}

fn def_browser_fill() -> ToolDefinition {
    ToolDefinition {
        name: "browser_fill".into(),
        description: "Fill an input field by ref. Pass value OR pass credential_id + field ('username'|'password') to log in safely without exposing passwords.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "ref": {"type": "string"},
                "value": {"type": ["string", "null"]},
                "credential_id": {"type": ["integer", "null"]},
                "field": {"type": ["string", "null"]}
            },
            "required": ["ref"]
        }),
    }
}

/// Deterministic multi-role access control comparison across Guest + all task credentials.
pub async fn run_identity_diff_for_task(
    db: &Database,
    egress: &EgressGovernor,
    traffic: &TrafficManager,
    exploration_id: i64,
    url: &str,
    method: &str,
    body: &str,
) -> Result<Value> {
    let creds = db.list_credentials_for_task(exploration_id)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let req_method = reqwest::Method::from_bytes(method.trim().to_ascii_uppercase().as_bytes())
        .unwrap_or(reqwest::Method::GET);

    let mut roles: Vec<(String, String, String)> = vec![(tr!("Tamu (tanpa login)", "Guest (no login)"), String::new(), String::new())];
    for c in creds {
        if !c.auth_header.is_empty() || !c.cookies.is_empty() {
            roles.push((format!("{} ({})", c.role_label, c.username), c.auth_header, c.cookies));
        }
    }

    let mut matrix = Vec::new();
    for (index, (label, auth_hdr, cookie_hdr)) in roles.into_iter().enumerate() {
        let guest = index == 0;
        egress.pace(url).await;
        let mut req = client.request(req_method.clone(), url);
        let mut req_head = format!("{} {} HTTP/1.1\r\n", req_method, url);
        if !auth_hdr.is_empty() {
            req = req.header("authorization", &auth_hdr);
            req_head.push_str("Authorization: [REDACTED]\r\n");
        }
        if !cookie_hdr.is_empty() {
            req = req.header("cookie", &cookie_hdr);
            req_head.push_str("Cookie: [REDACTED]\r\n");
        }
        if !body.is_empty() {
            req = req.header("content-type", "application/json").body(body.to_string());
        }
        let t0 = Instant::now();
        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let bytes = resp.bytes().await.unwrap_or_default();
                let mut h = Sha256::new();
                h.update(&bytes);
                let hash = hex::encode(h.finalize())[..12].to_string();
                let ex = traffic.record_exchange(
                    Some(exploration_id),
                    req_method.as_str(),
                    url,
                    status as i32,
                    "",
                    &req_head,
                    &format!("HTTP/1.1 {}\r\n", status),
                    body.as_bytes(),
                    &bytes,
                    t0.elapsed().as_millis() as i64,
                )?;
                matrix.push(json!({
                    "role": label,
                    "guest": guest,
                    "status": status,
                    "body_len": bytes.len(),
                    "body_hash": hash,
                    "traffic_id": ex.id,
                    "preview": String::from_utf8_lossy(&bytes).chars().take(220).collect::<String>()
                }));
            }
            Err(e) => {
                matrix.push(json!({
                    "role": label,
                    "guest": guest,
                    "status": 0,
                    "error": e.to_string()
                }));
            }
        }
    }

    // Flag suspicious access when Guest or multiple roles receive identical 200 OK non-empty payload
    let guest_200 = matrix
        .first()
        .and_then(|m| m.get("status").and_then(|s| s.as_u64()))
        .map(|s| (200..300).contains(&s))
        .unwrap_or(false);
    let mut hash_counts: HashMap<String, usize> = HashMap::new();
    for m in &matrix {
        if let (Some(st), Some(bh)) = (
            m.get("status").and_then(|s| s.as_u64()),
            m.get("body_hash").and_then(|s| s.as_str()),
        ) {
            if (200..300).contains(&st) {
                *hash_counts.entry(bh.to_string()).or_insert(0) += 1;
            }
        }
    }
    let identical_cross_role_200 = hash_counts.values().any(|&c| c >= 2);

    Ok(json!({
        "url": url,
        "method": req_method.as_str(),
        "guest_accessible": guest_200,
        "identical_cross_role_200": identical_cross_role_200,
        "matrix": matrix
    }))
}

#[allow(dead_code)]
fn _unused_raw_header(_: RawHeader) {}

/// Compact HTTP response bodies for LLM consumption while keeping full raw bytes in TrafficStore.
/// - HTML: strips bulky `<style>` and `<svg>` blocks (e.g. Angular Beasties inline CSS) and extracts
///   `<script src>`, `<form action>`, and link paths so workers immediately see SPA bundles & forms.
/// - JS: extracts `/api/...`, `/auth/...`, `/login`, and URL endpoints from minified SPA bundles.
fn smart_response_preview(url: &str, content_type: &str, body: &str, max_chars: usize) -> (String, Value) {
    let ct_low = content_type.to_ascii_lowercase();
    let is_html = ct_low.contains("html") || body.trim_start().starts_with("<!") || body.trim_start().starts_with("<html");
    let is_js = ct_low.contains("javascript") || ct_low.contains("ecmascript") || url.to_ascii_lowercase().ends_with(".js");

    if is_html {
        let scripts = extract_attr_values(body, r#"(?i)<script[^>]+src\s*=\s*["']([^"']+)["']"#);
        let forms = extract_attr_values(body, r#"(?i)<form[^>]+action\s*=\s*["']([^"']+)["']"#);
        let api_hints = extract_api_paths(body);

        let cleaned = strip_tag_blocks(body, "style");
        let cleaned = strip_tag_blocks(&cleaned, "svg");
        let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview: String = collapsed.chars().take(max_chars).collect();

        let mut meta = serde_json::Map::new();
        if !scripts.is_empty() {
            meta.insert("scripts".into(), json!(scripts));
        }
        if !forms.is_empty() {
            meta.insert("forms".into(), json!(forms));
        }
        if !api_hints.is_empty() {
            meta.insert("api_paths".into(), json!(api_hints));
        }
        let extracted = if meta.is_empty() { Value::Null } else { Value::Object(meta) };
        return (preview, extracted);
    }

    if is_js {
        let api_paths = extract_api_paths(body);
        let preview: String = body.chars().take(max_chars.min(2000)).collect();
        let extracted = if api_paths.is_empty() {
            Value::Null
        } else {
            json!({ "api_paths": api_paths })
        };
        return (preview, extracted);
    }

    (body.chars().take(max_chars).collect(), Value::Null)
}

fn strip_tag_blocks(input: &str, tag: &str) -> String {
    let pattern = format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}>", tag = tag);
    if let Ok(re) = regex::Regex::new(&pattern) {
        re.replace_all(input, "").into_owned()
    } else {
        input.to_string()
    }
}

fn extract_attr_values(input: &str, pattern: &str) -> Vec<String> {
    let Ok(re) = regex::Regex::new(pattern) else {
        return vec![];
    };
    let mut out = Vec::new();
    for caps in re.captures_iter(input) {
        if let Some(m) = caps.get(1) {
            let v = m.as_str().trim().to_string();
            if !v.is_empty() && !out.contains(&v) {
                out.push(v);
                if out.len() >= 25 {
                    break;
                }
            }
        }
    }
    out
}

fn extract_api_paths(input: &str) -> Vec<String> {
    let Ok(re) = regex::Regex::new(
        r#"["'`]((?:/(?:api|auth|oauth|v[0-9]+|admin|login|logout|register|user|users|profile|reset|token|session|graphql)[a-zA-Z0-9_\-/{}:.?=&]*)|(?:https?://[a-zA-Z0-9.\-:]+/(?:api|auth|v[0-9]+)[a-zA-Z0-9_\-/{}:.?=&]*))["'`]"#,
    ) else {
        return vec![];
    };
    let mut out = Vec::new();
    for caps in re.captures_iter(input) {
        if let Some(m) = caps.get(1) {
            let v = m.as_str().trim().to_string();
            if v.len() >= 3 && v.len() <= 160 && !out.contains(&v) {
                out.push(v);
                if out.len() >= 40 {
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smart_html_strips_style_and_extracts_scripts() {
        let html = r#"<!doctype html><html><head><style>body{color:red; /* huge css */}</style><script src="main-ABC123.js"></script></head><body><h1>KANDA</h1><form action="/api/login"></form></body></html>"#;
        let (preview, ext) = smart_response_preview("http://kandav2.test/", "text/html", html, 3500);
        assert!(!preview.contains("huge css"));
        assert!(preview.contains("KANDA"));
        assert_eq!(ext["scripts"][0], "main-ABC123.js");
        assert_eq!(ext["forms"][0], "/api/login");
    }

    #[test]
    fn test_smart_js_extracts_api_endpoints() {
        let js = r#"const a="/api/v1/auth/login",b="http://api.kandav2.test/api/users",c="/admin/roles";"#;
        let (_preview, ext) = smart_response_preview("http://kandav2.test/main.js", "application/javascript", js, 3500);
        let paths = ext["api_paths"].as_array().unwrap();
        assert!(paths.iter().any(|v| v == "/api/v1/auth/login"));
        assert!(paths.iter().any(|v| v == "http://api.kandav2.test/api/users"));
        assert!(paths.iter().any(|v| v == "/admin/roles"));
    }

    fn mem_tool_ctx() -> ToolContext {
        ctx_for("http://example.com")
    }

    fn ctx_for(address: &str) -> ToolContext {
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([3u8; 32])).unwrap();
        let tmp = std::env::temp_dir().join(format!("huntr-vtest-{}-{}", std::process::id(), rand_suffix()));
        let traffic = TrafficManager::new(db.clone(), tmp.join("blob"), tmp.join("ev")).unwrap();
        let egress = EgressGovernor::new(crate::egress::NoiseProfile::by_name("quiet", None));
        let oob = OobStore::new(None);
        let browser = BrowserClient::new(8789, std::path::PathBuf::from("browser-agent"), None).unwrap();
        let task = db
            .create_task("vt", "", "g", &[("url".into(), address.into())], true, false, false)
            .unwrap();
        ToolContext {
            db,
            traffic,
            egress,
            oob,
            browser,
            exploration_id: task.id,
            owner_node_id: None,
            worker_name: "verifier".into(),
            todos: Default::default(),
            claims: Default::default(),
        }
    }

    /// A second scan in the same HUNTR.
    fn next_to(ctx: &ToolContext, address: &str) -> ToolContext {
        let scan = ctx.db.create_task("next", "", "g", &[("url".into(), address.into())], true, false, false).unwrap();
        ToolContext { exploration_id: scan.id, ..ctx.clone() }
    }

    #[tokio::test]
    async fn stored_answers_belong_to_one_scan_and_one_login() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/users", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(|headers: axum::http::HeaderMap| async move { if headers.contains_key("cookie") { "ADMIN PAGE" } else { "please log in" } });
        tokio::spawn(async move { axum::serve(listener, app).await });
        let one = ctx_for(&url);
        let two = next_to(&one, &url);
        let (guest, admin) = (json!({"url": url}), json!({"url": url, "headers": {"Cookie": "s=admin"}}));
        for _ in 0..2 {
            assert!(execute_tool(&one, "web_fetch", &admin).await.unwrap().contains("ADMIN PAGE"));
        }
        for ctx in [&two, &one] {
            let answer = execute_tool(ctx, "web_fetch", &guest).await.unwrap();
            assert!(answer.contains("please log in"), "{answer}");
        }
        let sent = |ctx: &ToolContext| ctx.db.search_traffic(Some(ctx.exploration_id), None, None, 10).unwrap().len();
        assert_eq!((sent(&one), sent(&two)), (2, 1), "only the same request is answered from memory");
    }

    #[tokio::test]
    async fn shell_commands_of_a_scan_have_their_own_folder() {
        let one = mem_tool_ctx();
        let two = next_to(&one, "http://other.id");
        let run = |ctx: ToolContext, command: &'static str| async move { execute_tool(&ctx, "bash_exec", &json!({"command": command})).await.unwrap() };
        run(one.clone(), "echo session-one > huntr-login.txt").await;
        let other = run(two, "cat huntr-login.txt").await;
        let own = run(one, "cat huntr-login.txt").await;
        assert!(own.contains("session-one"), "{own}");
        assert!(!other.contains("session-one"), "{other}");
    }

    fn rand_suffix() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64
    }

    fn seed_one_finding(ctx: &ToolContext) -> i64 {
        ctx.db
            .create_finding(ctx.exploration_id, None, "XSS", "xss", "High", "high", "executed-live", "s", "poc", "", "")
            .unwrap()
            .id
    }

    #[test]
    fn test_verify_tools_includes_verify_finding() {
        assert!(verify_tools().iter().any(|t| t.name == "verify_finding"));
    }

    #[tokio::test]
    async fn test_verify_finding_writes_record() {
        let ctx = mem_tool_ctx();
        let fid = seed_one_finding(&ctx);
        let out = execute_tool(
            &ctx,
            "verify_finding",
            &json!({"finding_id": fid, "outcome": "verified", "role_label": "Admin", "notes": "re-login ok"}),
        )
        .await
        .unwrap();
        assert!(out.contains("verified"));
        assert_eq!(ctx.db.list_finding_verifications(ctx.exploration_id).unwrap().len(), 1);
        assert_eq!(ctx.db.list_findings(Some(ctx.exploration_id)).unwrap()[0].verification_status, "verified");
    }

    #[tokio::test]
    async fn test_verify_finding_rejects_bad_outcome() {
        let ctx = mem_tool_ctx();
        let fid = seed_one_finding(&ctx);
        let res = execute_tool(&ctx, "verify_finding", &json!({"finding_id": fid, "outcome": "maybe"})).await;
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn test_report_functional_bug_creates_fungsional_finding() {
        let ctx = mem_tool_ctx();
        let out = execute_tool(
            &ctx,
            "report_functional_bug",
            &json!({
                "name": "Tombol approve gagal menyimpan",
                "summary": "Diharapkan status tersimpan; nyatanya HTTP 500",
                "poc": "1. login admin 2. klik approve",
                "severity": "Medium",
                "remediation": "Perbaiki handler approve"
            }),
        )
        .await
        .unwrap();
        assert!(out.contains("finding_id"));
        let f = &ctx.db.list_findings(Some(ctx.exploration_id)).unwrap()[0];
        assert_eq!(f.finding_type, "fungsional");
    }

    #[tokio::test]
    async fn test_report_functional_bug_requires_name() {
        let ctx = mem_tool_ctx();
        assert!(execute_tool(&ctx, "report_functional_bug", &json!({"summary": "x"}))
            .await
            .is_err());
    }

    #[test]
    fn test_functional_tools_has_both_report_tools() {
        let names: Vec<_> = functional_tools().iter().map(|t| t.name.clone()).collect();
        assert!(names.iter().any(|n| n == "report_functional_bug"));
        assert!(names.iter().any(|n| n == "report_finding"));
    }

    /// A target must not lead the AI out of the approved addresses.
    #[tokio::test]
    async fn redirect_out_of_scope_is_not_followed() {
        use axum::{response::Redirect, routing::get, Router};
        let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let outside = format!("http://{}/secret", other.local_addr().unwrap());
        let inside = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", inside.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(other, Router::new().route("/secret", get(|| async { "secret" }))).await });
        let away = outside.clone();
        let pages = Router::new()
            .route("/away", get(move || std::future::ready(Redirect::temporary(&away))))
            .route("/near", get(|| async { Redirect::temporary("/page") }))
            .route("/page", get(|| async { "inside" }));
        tokio::spawn(async move { axum::serve(inside, pages).await });

        let ctx = ctx_for(&base);
        let near = execute_tool(&ctx, "web_fetch", &json!({"url": format!("{base}/near")})).await.unwrap();
        assert!(near.contains("inside"), "{near}");
        let away: Value = serde_json::from_str(&execute_tool(&ctx, "web_fetch", &json!({"url": format!("{base}/away")})).await.unwrap()).unwrap();
        assert_eq!(away["status"], 307, "{away}");
        assert!(away["headers"].as_str().unwrap().contains(&outside), "the AI sees where it leads: {away}");
    }

    #[tokio::test]
    async fn judgements_carry_over() {
        let ctx = mem_tool_ctx();
        let db = &ctx.db;
        let site = db.website_id_of_task(ctx.exploration_id).unwrap();
        let report = |ctx: ToolContext, poc: &'static str| async move {
            let args = json!({"name": "SQL injection", "severity": "High", "summary": "s", "poc": poc});
            let reply: Value = serde_json::from_str(&execute_tool(&ctx, "report_finding", &args).await.unwrap()).unwrap();
            ctx.db.get_finding(reply["finding_id"].as_i64().unwrap()).unwrap().unwrap()
        };
        let next_scan = |ctx: &ToolContext| {
            let mut ctx = ctx.clone();
            ctx.exploration_id = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
            ctx
        };
        for (path, judgement) in [("GET /a?q=1", "false_positive"), ("GET /b?q=1", "ignored"), ("GET /c?q=1", "fixed")] {
            let f = report(ctx.clone(), path).await;
            assert_eq!(f.status, "open");
            db.update_finding_status(f.id, judgement, None).unwrap();
        }
        let second = next_scan(&ctx);
        assert_eq!(report(second.clone(), "GET /a?q=2").await.status, "false_positive");
        assert_eq!(report(second.clone(), "GET /b?q=2").await.status, "ignored");
        assert_eq!(report(second.clone(), "GET /c?q=2").await.status, "open", "found again, so not fixed");
        assert_eq!(report(second.clone(), "GET /a?sort=2").await.status, "open", "another input is another hole");
        // The newest judgement counts.
        let reopened = db.list_findings(Some(second.exploration_id)).unwrap().into_iter().find(|f| f.poc == "GET /a?q=2").unwrap();
        db.update_finding_status(reopened.id, "open", None).unwrap();
        assert_eq!(report(next_scan(&ctx), "GET /a?q=3").await.status, "open");
    }
}
