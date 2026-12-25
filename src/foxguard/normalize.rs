//! Menormalkan keluaran foxguard menjadi bibit yang disemai ke otak scan:
//! satu `FactSeed` peta (route + route tak-terjaga) dan satu `LeadSeed` (dugaan)
//! per temuan `scan`/`secrets`. Dugaan tidak pernah jadi Temuan tanpa bukti luar.

use super::parse::{GraphOutput, ScanOutput};

#[derive(Debug, Clone, Default)]
pub struct Seeds {
    pub map_fact: FactSeed,
    pub leads: Vec<LeadSeed>,
}

#[derive(Debug, Clone, Default)]
pub struct FactSeed {
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct LeadSeed {
    pub summary: String,
    pub vuln_class: String,
    pub route: Option<String>,
    pub file: String,
    pub line: u32,
    pub rule_id: String,
    pub severity: String,
}

/// Seragamkan path: `\`→`/`, buang prefiks `./`.
pub fn norm_path(p: &str) -> String {
    let unix = p.trim().replace('\\', "/");
    unix.strip_prefix("./").unwrap_or(&unix).to_string()
}

/// Petakan `rule_id`/`cwe` foxguard ke kelas kerentanan ringkas (slug).
pub fn classify(rule_id: &str, cwe: &str) -> String {
    let r = rule_id.to_ascii_lowercase();
    let class = if r.starts_with("secret/") {
        "rahasia"
    } else if r.contains("sql") {
        "sqli"
    } else if r.contains("weak-crypto") || r.contains("md5") || cwe.eq_ignore_ascii_case("CWE-327") {
        "kripto-lemah"
    } else if r.contains("command") || r.contains("cmd") || r.contains("exec") {
        "injeksi-perintah"
    } else if r.contains("ssrf") {
        "ssrf"
    } else if r.contains("redirect") {
        "open-redirect"
    } else if r.contains("traversal") || r.contains("path") {
        "path-traversal"
    } else if r.contains("eval") || r.contains("ssti") || r.contains("template") {
        "injeksi-templat"
    } else if r.contains("xss") {
        "xss"
    } else if r.contains("jwt") || r.contains("alg-none") {
        "jwt-lemah"
    } else {
        return rule_id.split('/').next().unwrap_or("lainnya").to_string();
    };
    class.to_string()
}

pub fn to_seeds(graph: &GraphOutput, scan: &ScanOutput, secrets: &ScanOutput) -> Seeds {
    let unguarded: Vec<&super::parse::Route> =
        graph.routes.iter().filter(|r| r.missing_guard).collect();
    let summary = format!(
        "foxguard memetakan {} route; {} tanpa penjaga otentikasi (missingGuard).",
        graph.routes.len(),
        unguarded.len()
    );
    let detail = unguarded
        .iter()
        .map(|r| format!("{} {} ({}:{})", r.method, r.path, norm_path(&r.file), r.line))
        .collect::<Vec<_>>()
        .join("\n");
    let map_fact = FactSeed { summary, detail };

    // Dugaan dari route tak-terjaga (nilai tertinggi: arahkan uji IDOR/otorisasi).
    let mut leads: Vec<LeadSeed> = unguarded
        .iter()
        .map(|r| LeadSeed {
            summary: format!("Route tanpa penjaga otentikasi: {} {}", r.method, r.path),
            vuln_class: "otorisasi".to_string(),
            route: Some(format!("{} {}", r.method, r.path)),
            file: norm_path(&r.file),
            line: r.line,
            rule_id: "missing-guard".to_string(),
            severity: "HIGH".to_string(),
        })
        .collect();

    // Dugaan dari scan + secrets (lokasi kode).
    leads.extend(scan.findings.iter().chain(secrets.findings.iter()).map(|f| LeadSeed {
        summary: f.description.clone(),
        vuln_class: classify(&f.rule_id, &f.cwe),
        route: None,
        file: norm_path(&f.file),
        line: f.line,
        rule_id: f.rule_id.clone(),
        severity: f.severity.clone(),
    }));

    Seeds { map_fact, leads }
}

#[cfg(test)]
mod tests {
    use super::super::parse::{parse_graph, parse_scan, parse_secrets};
    use super::*;

    fn fixture(name: &str) -> String {
        let p = format!(
            "{}/docs/superpowers/specs/foxguard-sample-output/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        );
        std::fs::read_to_string(&p).unwrap()
    }

    fn seeds() -> Seeds {
        let g = parse_graph(&fixture("graph.json")).unwrap();
        let s = parse_scan(&fixture("scan.json")).unwrap();
        let sec = parse_secrets(&fixture("secrets.json")).unwrap();
        to_seeds(&g, &s, &sec)
    }

    #[test]
    fn map_fact_lists_unguarded_routes() {
        let seeds = seeds();
        assert!(seeds.map_fact.summary.contains("34"), "sebut total route");
        assert!(seeds.map_fact.summary.contains('8'), "sebut 8 tak terjaga");
        assert!(
            seeds.map_fact.detail.contains("/api/admin/users"),
            "daftar memuat /api/admin/users"
        );
        assert!(
            seeds.map_fact.detail.contains("/api/complaints/:id"),
            "daftar memuat /api/complaints/:id"
        );
    }

    #[test]
    fn leads_come_from_scan_and_secrets() {
        let seeds = seeds();
        // leads kode (scan + secrets) = 28 + 1
        let code_leads = seeds.leads.iter().filter(|l| l.rule_id != "missing-guard").count();
        assert_eq!(code_leads, 29, "28 scan + 1 secret");
        // path ternormalisasi (tanpa prefiks .\ atau ./)
        assert!(
            seeds.leads.iter().all(|l| !l.file.starts_with(".\\") && !l.file.starts_with("./")),
            "semua file ternormalisasi"
        );
        // pemetaan kelas spesifik
        assert!(
            seeds.leads.iter().any(|l| l.vuln_class == "kripto-lemah"),
            "md5 → kripto-lemah"
        );
        assert!(
            seeds.leads.iter().any(|l| l.vuln_class == "rahasia"),
            "secret/* → rahasia"
        );
        // severity terbawa (tidak kosong)
        assert!(seeds.leads.iter().all(|l| !l.severity.is_empty()), "severity terbawa");
    }

    #[test]
    fn unguarded_routes_become_leads() {
        let seeds = seeds();
        let route_leads: Vec<_> =
            seeds.leads.iter().filter(|l| l.rule_id == "missing-guard").collect();
        assert_eq!(route_leads.len(), 8, "8 route tak-terjaga jadi dugaan");
        assert!(route_leads.iter().all(|l| l.vuln_class == "otorisasi"));
        assert!(
            route_leads
                .iter()
                .any(|l| l.route.as_deref().unwrap_or("").contains("/api/admin/users")),
            "route dugaan memuat /api/admin/users"
        );
    }

    #[test]
    fn norm_path_unifies_windows_and_posix() {
        assert_eq!(norm_path(".\\db.js"), "db.js");
        assert_eq!(norm_path("db.js"), "db.js");
        assert_eq!(norm_path("server.js"), "server.js");
    }
}
