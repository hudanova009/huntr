//! Deserialisasi keluaran JSON foxguard (schema version 1): `graph`, `scan`, `secrets`.

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct GraphOutput {
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct Route {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub middleware: Vec<String>,
    #[serde(default, rename = "missingGuard")]
    pub missing_guard: bool,
    #[serde(default, rename = "sinksReachable")]
    pub sinks_reachable: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ScanOutput {
    #[serde(default)]
    pub findings: Vec<ScanFinding>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ScanFinding {
    pub rule_id: String,
    #[serde(default)]
    pub cwe: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub confidence: f32,
}

pub fn parse_graph(s: &str) -> Result<GraphOutput> {
    let g: GraphOutput = serde_json::from_str(s).context("parsing foxguard graph JSON")?;
    // Keluaran terpotong = peta tak lengkap: perlakukan sebagai error agar hook
    // melewatinya, bukan menyemai peta separuh seolah lengkap (Review Focus).
    if g.truncated {
        anyhow::bail!("foxguard graph output truncated");
    }
    Ok(g)
}

pub fn parse_scan(s: &str) -> Result<ScanOutput> {
    serde_json::from_str(s).context("parsing foxguard scan JSON")
}

/// `secrets` memakai bentuk keluaran yang sama dengan `scan`.
pub fn parse_secrets(s: &str) -> Result<ScanOutput> {
    serde_json::from_str(s).context("parsing foxguard secrets JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let p = format!(
            "{}/docs/superpowers/specs/foxguard-sample-output/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        );
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("baca fixture {p}: {e}"))
    }

    #[test]
    fn parses_real_graph_fixture() {
        let g = parse_graph(&fixture("graph.json")).unwrap();
        assert_eq!(g.routes.len(), 34, "jumlah route");
        let admin = g
            .routes
            .iter()
            .find(|r| r.path == "/api/admin/users")
            .expect("route /api/admin/users ada");
        assert!(admin.missing_guard, "/api/admin/users harus missingGuard");
        assert_eq!(
            g.routes.iter().filter(|r| r.missing_guard).count(),
            8,
            "jumlah route tak terjaga"
        );
    }

    #[test]
    fn parses_real_scan_fixture() {
        let s = parse_scan(&fixture("scan.json")).unwrap();
        assert_eq!(s.findings.len(), 28, "jumlah temuan scan");
        assert!(
            s.findings.iter().any(|f| f.rule_id == "js/no-weak-crypto"),
            "ada aturan js/no-weak-crypto"
        );
    }

    #[test]
    fn parses_real_secrets_fixture() {
        let s = parse_secrets(&fixture("secrets.json")).unwrap();
        assert_eq!(s.findings.len(), 1, "jumlah temuan secrets");
        assert!(
            s.findings[0].rule_id.starts_with("secret/"),
            "rule_id diawali secret/"
        );
    }

    #[test]
    fn malformed_json_is_error_not_panic() {
        assert!(parse_graph("{ not json").is_err());
    }

    #[test]
    fn truncated_graph_is_error_so_hook_skips() {
        // Review Focus: keluaran terpotong harus jadi error (dilewati), bukan
        // diperlakukan sebagai peta lengkap.
        let partial = r#"{"root":"x","routes":[{"method":"GET","path":"/a","file":"a.js","line":1}],"truncated":true}"#;
        assert!(parse_graph(partial).is_err(), "graph terpotong harus error");
        // graph utuh (truncated:false) tetap OK
        let whole = r#"{"root":"x","routes":[],"truncated":false}"#;
        assert!(parse_graph(whole).is_ok());
    }
}
