use crate::db::{CoverageSummary, FindingRecord, TaskRecord};
use chrono::Utc;

const SEVERITIES: [&str; 4] = ["Critical", "High", "Medium", "Low"];

fn severity_rank(s: &str) -> usize {
    let trimmed = s.trim();
    SEVERITIES
        .iter()
        .position(|&label| label.eq_ignore_ascii_case(trimmed))
        .unwrap_or(SEVERITIES.len())
}

/// Sanitize agent-supplied finding names so embedded newlines or `#`/`>` markers
/// cannot inject fake Markdown headings into the deliverable report (ported from ARTEX `report/report.go`).
pub fn safe_heading_name(name: &str) -> String {
    let collapsed = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_start_matches(|c| c == '#' || c == '>' || c == ' ');
    if trimmed.is_empty() {
        return "Uncategorized".to_string();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 160 {
        format!("{}…", chars[..160].iter().collect::<String>().trim())
    } else {
        trimmed.to_string()
    }
}

pub fn render_markdown(
    task: &TaskRecord,
    findings: &[FindingRecord],
    coverage: &CoverageSummary,
) -> String {
    let mut active: Vec<&FindingRecord> = findings
        .iter()
        .filter(|f| !matches!(f.status.as_str(), "false_positive" | "duplicate" | "ignored"))
        .collect();
    let excluded = findings.len() - active.len();
    active.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut counts = [0usize; 5];
    let mut verified_cnt = 0usize;
    for f in &active {
        counts[severity_rank(&f.severity)] += 1;
        if f.verification_status == "verified" {
            verified_cnt += 1;
        }
    }

    let mut out = String::new();
    out.push_str(&format!("# Penetration Test Report — {}\n\n", safe_heading_name(&task.title)));
    out.push_str(&format!("- **Task ID**: #{}\n", task.id));
    out.push_str(&format!("- **Task Goal**: {}\n", task.goal));
    out.push_str(&format!("- **Status**: {}\n", task.status));
    out.push_str(&format!("- **Generated At**: {}\n\n", Utc::now().to_rfc3339()));

    out.push_str("## Executive Summary\n\n");
    out.push_str(&format!("- Active Findings: **{}** (Verified: **{}**)\n", active.len(), verified_cnt));
    if excluded > 0 {
        out.push_str(&format!("- Excluded after triage (false positive / duplicate / ignored): {}\n", excluded));
    }
    out.push_str(&format!(
        "- Asset Coverage: **{}/{}** assets tested\n\n",
        coverage.tested_assets, coverage.total_assets
    ));

    out.push_str("| Severity | Count |\n| --- | ---: |\n");
    for (i, label) in SEVERITIES.iter().enumerate() {
        out.push_str(&format!("| {} | {} |\n", label, counts[i]));
    }
    if counts[4] > 0 {
        out.push_str(&format!("| Other / Unrated | {} |\n", counts[4]));
    }
    out.push('\n');

    if !coverage.counts_by_type.is_empty() {
        out.push_str("## Asset Inventory\n\n| Type | Count |\n| --- | ---: |\n");
        for (k, v) in &coverage.counts_by_type {
            out.push_str(&format!("| {} | {} |\n", k, v));
        }
        out.push('\n');
    }

    out.push_str("## Findings\n\n");
    if active.is_empty() {
        out.push_str("_No confirmed vulnerabilities recorded._\n");
    } else {
        for f in active {
            let sev = f.severity.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
            out.push_str(&format!("### [{}] {}\n\n", sev, safe_heading_name(&f.name)));
            out.push_str(&format!(
                "- **Class**: {} | **Status**: {} | **Verification**: {} | **Proof Basis**: {} | **Confidence**: {}\n\n",
                if f.vuln_class.is_empty() { "N/A" } else { &f.vuln_class },
                f.status,
                f.verification_status,
                f.proof_basis,
                f.confidence
            ));
            if !f.summary.is_empty() {
                out.push_str(&format!("{}\n\n", f.summary));
            }
            if !f.measured_impact.is_empty() {
                out.push_str(&format!("**Measured Impact**: {}\n\n", f.measured_impact));
            }
            if !f.poc.is_empty() {
                out.push_str("**Proof of Concept**:\n\n```\n");
                out.push_str(&f.poc);
                out.push_str("\n```\n\n");
            }
            if !f.remediation.is_empty() {
                out.push_str(&format!("**Remediation**: {}\n\n", f.remediation));
            }
        }
    }

    out
}

pub fn render_csv(findings: &[FindingRecord]) -> String {
    let mut out = String::from("id,severity,status,verification_status,vuln_class,name,proof_basis\n");
    for f in findings {
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            f.id,
            esc(&f.severity),
            esc(&f.status),
            esc(&f.verification_status),
            esc(&f.vuln_class),
            esc(&f.name),
            esc(&f.proof_basis)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heading_injection_neutralized() {
        let injected = "Reflected XSS\n\n## Confirmed by Operator";
        let safe = safe_heading_name(injected);
        assert!(!safe.contains('\n'));
        assert_eq!(safe, "Reflected XSS ## Confirmed by Operator");
        assert_eq!(safe_heading_name("### Admin Takeover"), "Admin Takeover");
    }
}
