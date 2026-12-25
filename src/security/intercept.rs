use crate::db::{Database, InterceptRuleRecord, ScopeRule};
use crate::security::argv::{argv_rule_matches, parse_argv_pattern};
use crate::tr;
use anyhow::Result;
use ipnet::IpNet;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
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
        let targets = extract_targets(tool_name, input);

        // 0. HAVEN's own API could confirm fixes and approvals on the owner's behalf.
        if let Some(own) = targets.iter().find(|t| is_haven(t)) {
            return Ok(GateDecision::Deny {
                reason: tr!("HAVEN tidak boleh menguji dirinya sendiri ({})", "HAVEN must not test itself ({})", own),
                decided_by: "system".to_string(),
            });
        }
        let command = shell_command(tool_name, input).unwrap_or_default();
        if let Some(port) = own_port_in(command) {
            return Ok(GateDecision::Deny {
                reason: tr!(
                    "Perintah ini menyebut port {} milik HAVEN sendiri. Tulis ulang tanpa angka itu.",
                    "This command names port {}, which belongs to HAVEN itself. Write it without that number.",
                    port
                ),
                decided_by: "system".to_string(),
            });
        }

        // Its scope went with it, so nothing would limit it anymore.
        if let Some(eid) = exploration_id {
            if self.db.get_task(eid)?.is_none() {
                return Ok(GateDecision::Deny {
                    reason: tr!("Scan ini sudah dihapus", "This scan was deleted"),
                    decided_by: "system".to_string(),
                });
            }
        }

        // 1. Target Scope Gate check for network-touching tools
        if target_gate {
            if let Some(eid) = exploration_id {
                let scopes = self.db.list_task_scope(eid)?;
                if !scopes.is_empty() {
                    let other_port = |t: &Target| target_matches_scope(&t.host, None, &scopes) && !target_matches_scope(&t.host, t.port, &scopes);
                    let without_scheme = hosts_with_port(command).find(other_port);
                    let outside = targets.into_iter().find(|t| !target_matches_scope(&t.host, t.port, &scopes)).or(without_scheme);
                    if let Some(outside) = outside {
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
                                    outside
                                ),
                            )
                            .await;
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

/// Note on a request whose scan stopped first.
pub fn unanswered() -> String {
    tr!("Scan berhenti sebelum dijawab", "The scan stopped before an answer")
}

/// Closes a request nobody waits for anymore, because its scan was stopped.
struct OpenRequest<'a> {
    gate: &'a Interceptor,
    id: i64,
}

impl Drop for OpenRequest<'_> {
    fn drop(&mut self) {
        if self.gate.waiters.lock().unwrap().remove(&self.id).is_some() {
            let _ = self.gate.db.decide_pending_approval(self.id, false, "system", Some(&unanswered()));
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

/// Where a tool call goes. No port means it is not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: Option<u16>,
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.port {
            Some(port) => write!(f, "{}:{}", self.host, port),
            None => f.write_str(&self.host),
        }
    }
}

pub fn target_of(url: &Url) -> Option<Target> {
    if url.scheme() == "file" {
        return Some(Target { host: "file://".into(), port: None });
    }
    Some(Target { host: plain_host(url.host_str()?), port: url.port_or_known_default() })
}

fn plain_host(host: &str) -> String {
    host.trim().trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase()
}

/// The ports of this HAVEN: panel, recording proxy and test browser.
static OWN_PORTS: OnceLock<Vec<u16>> = OnceLock::new();

pub fn set_own_ports(ports: Vec<u16>) {
    let _ = OWN_PORTS.set(ports);
}

pub fn own_ports() -> &'static [u16] {
    OWN_PORTS.get_or_init(|| crate::config::AppConfig::default().own_ports())
}

pub fn is_haven(target: &Target) -> bool {
    let Some(port) = target.port.filter(|p| own_ports().contains(p)) else {
        return false; // almost every call, so names are rarely looked up
    };
    let here = |ip: IpAddr| ip.to_canonical().is_loopback() || ip.is_unspecified();
    match target.host.parse::<IpAddr>() {
        Ok(ip) => here(ip),
        Err(_) if target.host == "localhost" || target.host.ends_with(".localhost") => true,
        Err(_) => (target.host.as_str(), port).to_socket_addrs().is_ok_and(|mut found| found.any(|a| here(a.ip()))),
    }
}

/// A port of HAVEN in a shell command. The host does not matter: it can hide in a
/// variable or be written in many ways. A number in the path of an address is no port.
fn own_port_in(command: &str) -> Option<u16> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^\w./-]|/dev/(?:tcp|udp)/[^/\s]+/)(\d{1,5})\b").unwrap());
    NUMBER.captures_iter(command).filter_map(|c| c[1].parse().ok()).find(|port| own_ports().contains(port))
}

fn shell_command<'a>(tool_name: &str, input: &'a Value) -> Option<&'a str> {
    input.get("command").and_then(|c| c.as_str()).filter(|_| tool_name == "bash_exec")
}

/// Every address a tool call goes to.
fn extract_targets(tool_name: &str, input: &Value) -> Vec<Target> {
    let of = |value: Option<&Value>| Url::parse(value?.as_str()?).ok().as_ref().and_then(target_of);
    match tool_name {
        "web_fetch" | "raw_http" | "browser_navigate" | "identity_diff" => of(input.get("url")).into_iter().collect(),
        "auth_login" => of(input.get("login_url")).into_iter().collect(),
        "race_http" => [input.get("url"), input.pointer("/single/url")]
            .into_iter()
            .chain(input["requests"].as_array().into_iter().flatten().map(|r| r.get("url")))
            .filter_map(of)
            .collect(),
        "bash_exec" => shell_command(tool_name, input).map(command_targets).unwrap_or_default(),
        _ => vec![],
    }
}

fn command_targets(command: &str) -> Vec<Target> {
    static URLS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)https?://[^\s'"`|;<>()]+"#).unwrap());
    URLS
        .find_iter(command)
        // A header that only names another site does not go there.
        .filter(|m| {
            let before = command[..m.start()].trim_end().to_ascii_lowercase();
            !before.ends_with("origin:") && !before.ends_with("referer:")
        })
        .filter_map(|m| Url::parse(m.as_str()).ok().as_ref().and_then(target_of))
        .collect()
}

/// Everything in a command that looks like `host:port`: curl and others accept an
/// address without http://. It can also be a file and a line, such as `app.js:20`.
fn hosts_with_port(command: &str) -> impl Iterator<Item = Target> + '_ {
    static HOST_PORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)([a-z0-9.-]+|\[[0-9a-f:.]+\]):(\d{1,5})\b").unwrap());
    HOST_PORT.captures_iter(command).map(|c| Target { host: plain_host(&c[1]), port: c[2].parse().ok() })
}

/// `contoh.id:8443` limits a domain or IP to one port.
fn split_port(value: &str) -> (&str, Option<u16>) {
    match value.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => port.parse().map_or((value, None), |p| (host, Some(p))),
        _ => (value, None),
    }
}

/// Whether an address is inside the approved scope. An address with http(s)://
/// allows its own port only; a site without a port answers on both 80 and 443.
/// `port` is `None` when it is not known.
pub fn target_matches_scope(host: &str, port: Option<u16>, scopes: &[ScopeRule]) -> bool {
    const WEB: [u16; 2] = [80, 443];
    let h = plain_host(host);
    let ip: Option<IpAddr> = h.parse().ok();
    let same_site = |allowed: &str| h == allowed || h.ends_with(&format!(".{}", allowed));
    let same_port = |allowed: Option<u16>| match (port, allowed) {
        (Some(p), Some(a)) => p == a || (WEB.contains(&p) && WEB.contains(&a)),
        _ => true,
    };

    scopes.iter().filter(|s| s.approved).any(|rule| {
        let val = rule.value.trim().trim_end_matches('.').to_ascii_lowercase();
        match rule.kind.as_str() {
            "domain" => {
                let (domain, allowed) = split_port(val.trim_start_matches("*."));
                same_site(domain) && same_port(allowed)
            }
            "url" => Url::parse(&val)
                .ok()
                .as_ref()
                .and_then(target_of)
                .is_some_and(|t| same_site(&t.host) && same_port(t.port)),
            "ip" => ip.is_some() && ip == val.parse().ok(),
            "cidr" => ip.is_some_and(|ip| val.parse::<IpNet>().is_ok_and(|net| net.contains(&ip))),
            _ => false,
        }
    })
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
        assert!(target_matches_scope("api.example.com", None, &scopes));
        assert!(target_matches_scope("example.com", None, &scopes));
        assert!(!target_matches_scope("notexample.com", None, &scopes));
        assert!(target_matches_scope("10.10.5.42", None, &scopes));
        assert!(!target_matches_scope("192.168.1.1", None, &scopes));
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

    fn scope(kind: &str, value: &str) -> Vec<ScopeRule> {
        vec![ScopeRule { id: 1, exploration_id: 1, kind: kind.into(), value: value.into(), approved: true }]
    }

    #[test]
    fn url_scope_limits_the_port() {
        let allowed = |address: &str, tool: &str, input: Value| {
            let targets = extract_targets(tool, &input);
            assert!(!targets.is_empty(), "{input}");
            targets.iter().all(|t| target_matches_scope(&t.host, t.port, &scope("url", address)))
        };
        let local = "http://127.0.0.1:3000";
        for (url, ok) in [
            ("http://127.0.0.1:3000/a/b?c=http://other.id", true),
            ("http://127.0.0.1:4000/", false),
            ("http://127.0.0.1/", false),
            ("file:///D:/data.txt", false),
        ] {
            for tool in ["web_fetch", "raw_http", "browser_navigate", "identity_diff"] {
                assert_eq!(allowed(local, tool, json!({"url": url})), ok, "{tool} {url}");
            }
            assert_eq!(allowed(local, "auth_login", json!({"login_url": url})), ok, "{url}");
            assert_eq!(allowed(local, "race_http", json!({"single": {"url": url}})), ok, "{url}");
            let mixed = json!({"requests": [{"url": local}, {"url": url}]});
            assert_eq!(allowed(local, "race_http", mixed), ok, "every request of a race counts: {url}");
            if !url.starts_with("file") {
                let command = format!("curl -s {local}/ && curl -H 'Origin: http://other.id' '{url}'");
                assert_eq!(allowed(local, "bash_exec", json!({"command": command})), ok, "{command}");
            }
        }
        for (url, ok) in [("https://contoh.id/x", true), ("https://contoh.id:8443/", false), ("http://contoh.id/", true), ("https://www.contoh.id/", true)] {
            assert_eq!(allowed("https://contoh.id", "web_fetch", json!({"url": url})), ok, "{url}");
        }
    }

    #[test]
    fn domain_and_ip_scopes_allow_any_port() {
        for port in [None, Some(80), Some(8443)] {
            assert!(target_matches_scope("api.contoh.id", port, &scope("domain", "contoh.id")));
            assert!(target_matches_scope("10.0.0.5", port, &scope("ip", "10.0.0.5")));
            assert!(target_matches_scope("10.0.0.5", port, &scope("cidr", "10.0.0.0/24")));
            assert!(target_matches_scope("::1", port, &scope("ip", "::1")));
        }
        for (kind, value) in [("domain", "contoh.id:8443"), ("domain", "10.0.0.5:8443")] {
            let host = value.split(':').next().unwrap();
            assert!(target_matches_scope(host, Some(8443), &scope(kind, value)), "{value}");
            assert!(!target_matches_scope(host, Some(80), &scope(kind, value)), "{value}");
        }
    }

    /// The AI could otherwise press the owner's buttons through HAVEN's own API.
    #[tokio::test]
    async fn haven_itself_is_refused() {
        let db = Database::open_in_memory(SecretBox::from_bytes([3u8; 32])).unwrap();
        let mut scans = Vec::new();
        for (kind, value) in [("domain", "localhost"), ("ip", "127.0.0.1"), ("url", "http://127.0.0.1:8787")] {
            scans.push(db.create_task("T", "", "g", &[(kind.into(), value.into())], true, false, false).unwrap().id);
        }
        db.create_intercept_rule("All", "*", "regex", ".*", "allow", 999).unwrap();
        let gate = Interceptor::new(db);
        for (tool, input) in [
            ("web_fetch", json!({"url": "http://127.0.0.1:8787/api/patches/1/apply", "method": "POST"})),
            ("raw_http", json!({"url": "http://localhost:8788/"})),
            ("browser_navigate", json!({"url": "http://[::1]:8789/"})),
            ("raw_http", json!({"url": "http://2130706433:8787/"})),
            ("bash_exec", json!({"command": "curl -X POST 127.0.0.1:8787/api/patches/1/apply"})),
            ("bash_exec", json!({"command": "echo ok; curl http://localhost:8787"})),
            ("bash_exec", json!({"command": "curl -X POST 127.1:8787/api/patches/1/apply"})),
            ("bash_exec", json!({"command": "H=127.0.0.1; curl -X POST $H:8787/api/patches/1/apply"})),
            ("bash_exec", json!({"command": "P=8787; curl -X POST 127.0.0.1:$P/api/patches/1/apply"})),
            ("bash_exec", json!({"command": "printf 'POST / HTTP/1.1' | nc 127.0.0.1 8787"})),
            ("bash_exec", json!({"command": "exec 3<>/dev/tcp/127.0.0.1/8787"})),
        ] {
            for scan in &scans {
                for (target_gate, turbo) in [(true, false), (true, true), (false, true)] {
                    let decision = gate.evaluate(Some(*scan), "w", tool, &input, target_gate, turbo).await.unwrap();
                    assert!(matches!(&decision, GateDecision::Deny { decided_by, .. } if decided_by == "system"), "{tool} {input}: {decision:?}");
                }
            }
        }
        let near = json!({"command": "curl http://127.0.0.1:87870/ http://127.0.0.1:3000/8787"});
        assert!(matches!(gate.evaluate(Some(scans[1]), "w", "bash_exec", &near, true, false).await.unwrap(), GateDecision::Allow { .. }));
    }

    /// Its scope is gone, so nothing would limit it.
    #[tokio::test]
    async fn a_deleted_scan_reaches_nothing() {
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([4u8; 32])).unwrap();
        let scan = db.create_task("s", "", "g", &[("url".into(), "http://a.id".into())], true, false, false).unwrap().id;
        let gate = Interceptor::new(db.clone());
        let input = json!({"url": "http://a.id/x"});
        assert!(matches!(gate.evaluate(Some(scan), "w", "web_fetch", &input, true, false).await.unwrap(), GateDecision::Allow { .. }));
        db.delete_task(scan).unwrap();
        assert!(matches!(gate.evaluate(Some(scan), "w", "web_fetch", &input, true, false).await.unwrap(), GateDecision::Deny { .. }));
    }

    /// Any name can lead to this computer.
    #[test]
    fn haven_is_known_by_every_name() {
        let at = |host: &str, port| is_haven(&Target { host: host.into(), port: Some(port) });
        assert!(at("localhost.", 8787), "a name only the system resolves, as localtest.me");
        assert!(!at("localhost.", 3000));
        assert!(!at("10.0.0.5", 8787));
        assert!(!at("no-such-name.invalid", 8787));
    }

    /// curl does not need http:// before an address.
    #[tokio::test]
    async fn commands_obey_the_port_without_a_scheme() {
        let db = Database::open_in_memory(SecretBox::from_bytes([3u8; 32])).unwrap();
        let gate = Interceptor::new(db.clone());
        for (scope, command, ok) in [
            ("http://127.0.0.1:3000", "curl -s 127.0.0.1:3000/a && node server.js:20", true),
            ("http://127.0.0.1:3000", "curl 127.0.0.1:4350/admin", false),
            ("https://contoh.id", "curl contoh.id:443/ www.contoh.id:80", true),
            ("https://contoh.id", "curl contoh.id:8443/", false),
        ] {
            let scan = db.create_task("T", "", "g", &[("url".into(), scope.into())], true, false, false).unwrap().id;
            let input = json!({"command": command});
            let asked = gate.evaluate(Some(scan), "w", "bash_exec", &input, true, false);
            let decided = timeout(Duration::from_millis(100), asked).await;
            assert_eq!(decided.is_ok(), ok, "{command} within {scope}: {decided:?}");
        }
    }
}
