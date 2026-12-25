use crate::db::{Database, InterceptRuleRecord, ScopeRule};
use crate::security::argv::{argv_rule_matches, parse_argv_pattern};
use crate::tr;
use anyhow::Result;
use ipnet::IpNet;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;
use tokio::time::{timeout, Duration};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateDecision {
    Allow { decided_by: String },
    Deny { reason: String, decided_by: String },
}

/// Manages interception rules (`allow`/`deny`/`ask`), Target Scope Gate,
/// Turbo mode auto-approval (strictly bounded to in-scope non-deny actions),
/// and Human-in-the-Loop async pending approvals.
#[derive(Clone)]
pub struct Interceptor {
    db: Database,
    waiters: Arc<Mutex<HashMap<i64, oneshot::Sender<bool>>>>,
    wait_timeout: Duration,
}

impl Interceptor {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            waiters: Arc::new(Mutex::new(HashMap::new())),
            wait_timeout: Duration::from_secs(300),
        }
    }

    /// Evaluate Target Scope Gate + Interception Rules before executing a tool call.
    pub async fn evaluate(
        &self,
        exploration_id: Option<i64>,
        agent_name: &str,
        tool_name: &str,
        input: &Value,
        target_gate: bool,
        turbo_mode: bool,
    ) -> Result<GateDecision> {
        let input_json = serde_json::to_string(input)?;

        // 1. Target Scope Gate check for network-touching tools
        if target_gate {
            if let Some(eid) = exploration_id {
                let scopes = self.db.list_task_scope(eid)?;
                if !scopes.is_empty() {
                    if let Some(target_host) = extract_target_host(tool_name, input) {
                        if !host_matches_scope(&target_host, &scopes) {
                            // Even in Turbo mode, NEVER auto-approve out-of-scope targets!
                            return self
                                .wait_for_human_or_deny(
                                    exploration_id,
                                    agent_name,
                                    tool_name,
                                    &input_json,
                                    &tr!(
                                        "Target '{}' di luar lingkup yang diizinkan",
                                        "Target '{}' is outside the approved scope",
                                        target_host
                                    ),
                                )
                                .await;
                        }
                    }
                }
            }
        }

        // 2. Interception Rules evaluation (sorted by priority DESC)
        let rules = self.db.list_intercept_rules()?;
        for rule in rules.into_iter().filter(|r| r.enabled) {
            if rule.tool_name != "*" && !rule.tool_name.eq_ignore_ascii_case(tool_name) {
                continue;
            }
            if rule_matches(&rule, tool_name, input, &input_json) {
                match rule.action.as_str() {
                    "allow" => {
                        return Ok(GateDecision::Allow {
                            decided_by: format!("rule:{}", rule.name),
                        });
                    }
                    "deny" => {
                        return Ok(GateDecision::Deny {
                            reason: tr!("Diblokir oleh aturan tolak '{}'", "Blocked by deny rule '{}'", rule.name),
                            decided_by: format!("rule:{}", rule.name),
                        });
                    }
                    "ask" => {
                        if turbo_mode {
                            let pending = self.db.create_pending_approval(
                                exploration_id,
                                agent_name,
                                tool_name,
                                &input_json,
                                &tr!("Cocok dengan aturan tanya '{}' (disetujui otomatis oleh Turbo)", "Matched ask rule '{}' (approved automatically by Turbo)", rule.name),
                            )?;
                            self.db.decide_pending_approval(
                                pending.id,
                                true,
                                "turbo",
                                Some(&tr!("Disetujui otomatis oleh mode Turbo", "Approved automatically by Turbo mode")),
                            )?;
                            return Ok(GateDecision::Allow {
                                decided_by: "turbo".to_string(),
                            });
                        }
                        return self
                            .wait_for_human_or_deny(
                                exploration_id,
                                agent_name,
                                tool_name,
                                &input_json,
                                &tr!("Cocok dengan aturan tanya '{}'", "Matched ask rule '{}'", rule.name),
                            )
                            .await;
                    }
                    _ => {}
                }
            }
        }

        Ok(GateDecision::Allow {
            decided_by: "system".to_string(),
        })
    }

    async fn wait_for_human_or_deny(
        &self,
        exploration_id: Option<i64>,
        agent_name: &str,
        tool_name: &str,
        input_json: &str,
        reason: &str,
    ) -> Result<GateDecision> {
        let pending = self
            .db
            .create_pending_approval(exploration_id, agent_name, tool_name, input_json, reason)?;
        let (tx, rx) = oneshot::channel();
        self.waiters.lock().unwrap().insert(pending.id, tx);
        let _open = OpenRequest { gate: self, id: pending.id };

        match timeout(self.wait_timeout, rx).await {
            Ok(Ok(true)) => Ok(GateDecision::Allow {
                decided_by: "human".to_string(),
            }),
            Ok(Ok(false)) => Ok(GateDecision::Deny {
                reason: tr!("Operator menolak permintaan #{} ({})", "The operator denied request #{} ({})", pending.id, reason),
                decided_by: "human".to_string(),
            }),
            _ => {
                self.waiters.lock().unwrap().remove(&pending.id);
                let _ = self.db.decide_pending_approval(
                    pending.id,
                    false,
                    "system",
                    Some(&tr!("Tidak dijawab sampai batas waktu", "Not answered in time")),
                );
                Ok(GateDecision::Deny {
                    reason: tr!("Permintaan #{} tidak dijawab operator sampai batas waktu ({})", "Request #{} was not answered in time ({})", pending.id, reason),
                    decided_by: "system".to_string(),
                })
            }
        }
    }

    /// Resolve a pending human approval from the Web UI / REST API.
    pub fn decide(&self, pending_id: i64, approved: bool, decided_by: &str, note: Option<&str>) -> Result<()> {
        self.db
            .decide_pending_approval(pending_id, approved, decided_by, note)?;
        if let Some(tx) = self.waiters.lock().unwrap().remove(&pending_id) {
            let _ = tx.send(approved);
        }
        Ok(())
    }
}

/// Closes a request nobody waits for anymore, because its scan was stopped.
struct OpenRequest<'a> {
    gate: &'a Interceptor,
    id: i64,
}

impl Drop for OpenRequest<'_> {
    fn drop(&mut self) {
        if self.gate.waiters.lock().unwrap().remove(&self.id).is_some() {
            let note = tr!("Scan berhenti sebelum dijawab", "The scan stopped before an answer");
            let _ = self.gate.db.decide_pending_approval(self.id, false, "system", Some(&note));
        }
    }
}

fn rule_matches(rule: &InterceptRuleRecord, tool_name: &str, input: &Value, input_json: &str) -> bool {
    match rule.match_type.as_str() {
        "string" => input_json
            .to_ascii_lowercase()
            .contains(&rule.pattern.to_ascii_lowercase()),
        "regex" => match Regex::new(&rule.pattern) {
            Ok(re) => re.is_match(input_json),
            // Fail closed on broken deny/ask regexes (matches ARTEX compiledRule.bad)
            Err(_) => rule.action != "allow",
        },
        "argv" => {
            if tool_name != "bash_exec" && tool_name != "Bash" {
                return false;
            }
            let Some(cmd) = input.get("command").and_then(|c| c.as_str()) else {
                return false;
            };
            let Ok(pat) = parse_argv_pattern(&rule.pattern) else {
                return rule.action != "allow";
            };
            argv_rule_matches(&pat, cmd)
        }
        _ => false,
    }
}

pub fn extract_target_host(tool_name: &str, input: &Value) -> Option<String> {
    match tool_name {
        "web_fetch" | "raw_http" | "browser_navigate" | "identity_diff" => input
            .get("url")
            .and_then(|u| u.as_str())
            .and_then(|raw| Url::parse(raw).ok())
            .and_then(|u| u.host_str().map(str::to_string)),
        "auth_login" => input
            .get("login_url")
            .and_then(|u| u.as_str())
            .and_then(|raw| Url::parse(raw).ok())
            .and_then(|u| u.host_str().map(str::to_string)),
        "race_http" => input
            .get("url")
            .and_then(|u| u.as_str())
            .or_else(|| {
                input
                    .get("single")
                    .and_then(|s| s.get("url"))
                    .and_then(|u| u.as_str())
            })
            .and_then(|raw| Url::parse(raw).ok())
            .and_then(|u| u.host_str().map(str::to_string)),
        "bash_exec" => {
            let cmd = input.get("command").and_then(|c| c.as_str())?;
            for tok in cmd.split_whitespace() {
                let clean = tok.trim_matches(|c| c == '\'' || c == '"');
                if clean.starts_with("http://") || clean.starts_with("https://") {
                    if let Ok(u) = Url::parse(clean) {
                        if let Some(h) = u.host_str() {
                            return Some(h.to_string());
                        }
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub fn host_matches_scope(host: &str, scopes: &[ScopeRule]) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let parsed_ip: Option<IpAddr> = h.parse().ok();

    for rule in scopes.iter().filter(|s| s.approved) {
        let val = rule.value.trim().trim_end_matches('.').to_ascii_lowercase();
        match rule.kind.as_str() {
            "domain" => {
                let dom = val.trim_start_matches("*.");
                if h == dom || h.ends_with(&format!(".{}", dom)) {
                    return true;
                }
            }
            "url" => {
                if let Ok(u) = Url::parse(&val) {
                    if let Some(uh) = u.host_str() {
                        let uh_low = uh.to_ascii_lowercase();
                        if h == uh_low || h.ends_with(&format!(".{}", uh_low)) {
                            return true;
                        }
                    }
                }
            }
            "ip" => {
                if let (Some(a), Ok(b)) = (parsed_ip, val.parse::<IpAddr>()) {
                    if a == b {
                        return true;
                    }
                }
            }
            "cidr" => {
                if let (Some(ip), Ok(net)) = (parsed_ip, val.parse::<IpNet>()) {
                    if net.contains(&ip) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::SecretBox;
    use serde_json::json;

    #[test]
    fn test_scope_matching() {
        let scopes = vec![
            ScopeRule {
                id: 1,
                exploration_id: 1,
                kind: "domain".into(),
                value: "example.com".into(),
                approved: true,
            },
            ScopeRule {
                id: 2,
                exploration_id: 1,
                kind: "cidr".into(),
                value: "10.10.0.0/16".into(),
                approved: true,
            },
        ];
        assert!(host_matches_scope("api.example.com", &scopes));
        assert!(host_matches_scope("example.com", &scopes));
        assert!(!host_matches_scope("notexample.com", &scopes));
        assert!(host_matches_scope("10.10.5.42", &scopes));
        assert!(!host_matches_scope("192.168.1.1", &scopes));
    }

    #[tokio::test]
    async fn test_deny_rule_blocks_even_in_turbo() {
        let db = Database::open_in_memory(SecretBox::from_bytes([2u8; 32])).unwrap();
        db.create_intercept_rule("Block rm", "bash_exec", "argv", r#"["rm"]"#, "deny", 200)
            .unwrap();
        let ic = Interceptor::new(db);
        let res = ic
            .evaluate(None, "worker-1", "bash_exec", &json!({"command": "rm -rf /tmp/x"}), false, true)
            .await
            .unwrap();
        assert!(matches!(res, GateDecision::Deny { .. }));
    }

    /// Nobody waits for the answer anymore once the scan has stopped.
    #[tokio::test]
    async fn request_of_a_stopped_scan_is_closed() {
        let db = Database::open_in_memory(SecretBox::from_bytes([9u8; 32])).unwrap();
        let scan = db.create_task("T", "D", "G", &[("domain".into(), "example.com".into())], true, false, false).unwrap().id;
        let gate = Interceptor::new(db.clone());
        let input = json!({"url": "http://other.id"});
        let asking = gate.evaluate(Some(scan), "worker-1", "web_fetch", &input, true, false);
        assert!(timeout(Duration::from_millis(50), asking).await.is_err(), "still waiting for a person");
        assert!(db.list_pending_approvals(Some(scan), true).unwrap().is_empty());
        let closed = &db.list_pending_approvals(Some(scan), false).unwrap()[0];
        assert_eq!((closed.status.as_str(), closed.decided_by.as_deref()), ("denied", Some("system")));
    }
}
