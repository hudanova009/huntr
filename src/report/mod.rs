use crate::compare::ScanComparison;
use crate::db::{CoverageSummary, FindingRecord, TaskRecord};
use crate::tr;
use chrono::Utc;

const SEVERITIES: [&str; 5] = ["Critical", "High", "Medium", "Low", "Info"];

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
        return tr!("Tanpa nama", "Unnamed");
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 160 {
        format!("{}…", chars[..160].iter().collect::<String>().trim())
    } else {
        trimmed.to_string()
    }
}

fn severity_name(rank: usize) -> String {
    match rank {
        0 => tr!("Kritis", "Critical"),
        1 => tr!("Tinggi", "High"),
        2 => tr!("Sedang", "Medium"),
        3 => tr!("Rendah", "Low"),
        4 => "Info".into(),
        _ => tr!("Lainnya", "Other"),
    }
}

/// Stored values in words; anything unknown is shown as it is.
fn value_name(value: &str) -> String {
    match value {
        "open" => tr!("Terbuka", "Open"),
        "confirmed" => tr!("Dikonfirmasi", "Confirmed"),
        "fixed" => tr!("Sudah diperbaiki", "Fixed"),
        "unverified" => tr!("Belum diverifikasi", "Not verified"),
        "verified" => tr!("Terverifikasi", "Verified"),
        "disputed" => tr!("Diragukan", "Disputed"),
        "executed-live" => tr!("Dijalankan pada website", "Executed on the website"),
        "executed-lab" => tr!("Dijalankan di lab", "Executed in a lab"),
        "static-analysis-unexecuted" => tr!("Dibaca dari kode, belum dijalankan", "Read from code, not executed"),
        "new" => tr!("Baru", "New"),
        "still" => tr!("Masih ada", "Still there"),
        "high" => tr!("Tinggi", "High"),
        "medium" => tr!("Sedang", "Medium"),
        "low" => tr!("Rendah", "Low"),
        other => other.to_string(),
    }
}

fn scan_status_name(status: &str) -> String {
    match status {
        "open" => tr!("Belum dimulai", "Not started"),
        "running" => tr!("Berjalan", "Running"),
        "paused" => tr!("Dijeda", "Paused"),
        "achieved" => tr!("Selesai", "Finished"),
        "failed" => tr!("Gagal", "Failed"),
        "cancelled" => tr!("Dibatalkan", "Cancelled"),
        other => other.to_string(),
    }
}

pub fn render_markdown(
    task: &TaskRecord,
    findings: &[FindingRecord],
    coverage: &CoverageSummary,
    compared: &ScanComparison,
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

    let mut counts = [0usize; SEVERITIES.len() + 1];
    let mut verified = 0usize;
    for f in &active {
        counts[severity_rank(&f.severity)] += 1;
        if f.verification_status == "verified" {
            verified += 1;
        }
    }

    let mut out = String::new();
    let mut add = |text: String| out.push_str(&text);
    add(tr!("# Laporan Uji Keamanan — {}\n\n", "# Security Test Report — {}\n\n", safe_heading_name(&task.title)));
    add(tr!("- **Nomor scan**: #{}\n", "- **Scan number**: #{}\n", task.id));
    add(tr!("- **Tujuan**: {}\n", "- **Goal**: {}\n", task.goal));
    add(tr!("- **Status**: {}\n", "- **Status**: {}\n", scan_status_name(&task.status)));
    add(tr!("- **Dibuat**: {}\n\n", "- **Generated**: {}\n\n", Utc::now().to_rfc3339()));

    add(tr!("## Ringkasan\n\n", "## Summary\n\n"));
    add(tr!(
        "- Temuan aktif: **{}** (terverifikasi: **{}**)\n",
        "- Active findings: **{}** (verified: **{}**)\n",
        active.len(),
        verified
    ));
    if excluded > 0 {
        add(tr!(
            "- Dikeluarkan setelah ditinjau (bukan celah, duplikat, atau diabaikan): {}\n",
            "- Excluded after review (not a vulnerability, duplicate, or ignored): {}\n",
            excluded
        ));
    }
    if let Some(base) = &compared.base {
        let count = |label| active.iter().filter(|f| compared.labels.get(&f.id) == Some(&label)).count();
        add(tr!(
            "- Dibanding Scan #{}: **{}** baru, **{}** masih ada",
            "- Compared with Scan #{}: **{}** new, **{}** still there",
            base.id,
            count("new"),
            count("still")
        ));
        if compared.finished {
            add(tr!(", **{}** tidak muncul lagi", ", **{}** no longer seen", compared.gone.len()));
        }
        add("\n".into());
    }
    add(tr!(
        "- Cakupan aset: **{}/{}** sudah diuji\n\n",
        "- Asset coverage: **{}/{}** tested\n\n",
        coverage.tested_assets,
        coverage.total_assets
    ));

    add(tr!("| Tingkat | Jumlah |\n| --- | ---: |\n", "| Severity | Count |\n| --- | ---: |\n"));
    for (rank, count) in counts.iter().enumerate() {
        if rank < 4 || *count > 0 {
            add(format!("| {} | {} |\n", severity_name(rank), count));
        }
    }
    add("\n".into());

    if !coverage.counts_by_type.is_empty() {
        add(tr!(
            "## Daftar Aset\n\n| Jenis | Jumlah |\n| --- | ---: |\n",
            "## Asset Inventory\n\n| Type | Count |\n| --- | ---: |\n"
        ));
        for (kind, count) in &coverage.counts_by_type {
            add(format!("| {} | {} |\n", kind, count));
        }
        add("\n".into());
    }

    add(tr!("## Temuan\n\n", "## Findings\n\n"));
    if active.is_empty() {
        add(tr!("_Tidak ada celah yang tercatat._\n", "_No vulnerabilities recorded._\n"));
    }
    for f in active {
        let severity = severity_name(severity_rank(&f.severity)).to_uppercase();
        add(format!("### [{}] {}\n\n", severity, safe_heading_name(&f.name)));
        add(tr!(
            "- **Jenis**: {} | **Status**: {} | **Verifikasi**: {} | **Dasar bukti**: {} | **Keyakinan**: {}\n\n",
            "- **Class**: {} | **Status**: {} | **Verification**: {} | **Proof basis**: {} | **Confidence**: {}\n\n",
            if f.vuln_class.is_empty() { "-" } else { &f.vuln_class },
            value_name(&f.status),
            value_name(&f.verification_status),
            value_name(&f.proof_basis),
            value_name(&f.confidence)
        ));
        if let (Some(base), Some(label)) = (&compared.base, compared.labels.get(&f.id)) {
            add(tr!("- **Dibanding Scan #{}**: {}\n\n", "- **Compared with Scan #{}**: {}\n\n", base.id, value_name(label)));
        }
        if !f.summary.is_empty() {
            add(format!("{}\n\n", f.summary));
        }
        if !f.measured_impact.is_empty() {
            add(tr!("**Dampak**: {}\n\n", "**Impact**: {}\n\n", f.measured_impact));
        }
        if !f.poc.is_empty() {
            add(tr!("**Bukti (PoC)**:\n\n", "**Proof of concept**:\n\n"));
            add(format!("```\n{}\n```\n\n", f.poc));
        }
        if !f.remediation.is_empty() {
            add(tr!("**Rekomendasi**: {}\n\n", "**Recommendation**: {}\n\n", f.remediation));
        }
    }
    if let (Some(base), false) = (&compared.base, compared.gone.is_empty()) {
        add(tr!(
            "## Tidak Muncul Lagi\n\nDitemukan di Scan #{}, tetapi tidak di scan ini. Ini bukan bukti sudah diperbaiki.\n\n",
            "## No Longer Seen\n\nFound in Scan #{}, but not in this one. This is no proof that it was fixed.\n\n",
            base.id
        ));
        for f in &compared.gone {
            add(format!("- [{}] {}\n", severity_name(severity_rank(&f.severity)).to_uppercase(), safe_heading_name(&f.name)));
        }
    }
    out
}

/// One row per finding, then those of the previous scan that are no longer seen.
pub fn render_csv(findings: &[FindingRecord], compared: &ScanComparison) -> String {
    let mut out = String::from("id,severity,status,verification_status,vuln_class,name,proof_basis,comparison\n");
    let label = |f: &FindingRecord| compared.labels.get(&f.id).copied().unwrap_or("");
    let rows = findings.iter().map(|f| (f, label(f))).chain(compared.gone.iter().map(|f| (f, "gone")));
    for (f, comparison) in rows {
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            f.id,
            esc(&f.severity),
            esc(&f.status),
            esc(&f.verification_status),
            esc(&f.vuln_class),
            esc(&f.name),
            esc(&f.proof_basis),
            comparison
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::SecretBox;
    use crate::db::Database;
    use crate::compare::{compare_with_previous, ScanComparison};
    use crate::i18n::{set_current, Lang};

    #[test]
    fn test_heading_injection_neutralized() {
        let injected = "Reflected XSS\n\n## Confirmed by Operator";
        let safe = safe_heading_name(injected);
        assert!(!safe.contains('\n'));
        assert_eq!(safe, "Reflected XSS ## Confirmed by Operator");
        assert_eq!(safe_heading_name("### Admin Takeover"), "Admin Takeover");
    }

    #[test]
    fn info_findings_keep_their_severity() {
        assert_eq!(severity_name(severity_rank("Info")), "Info");
        assert_eq!(severity_name(severity_rank("aneh")), "Lainnya");
    }

    #[test]
    fn report_follows_the_language() {
        let db = Database::open_in_memory(SecretBox::from_bytes([3u8; 32])).unwrap();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap();
        db.create_finding(scan.id, None, "SQL Injection", "sqli", "High", "high", "executed-live", "ringkas", "poc", "dampak", "saran")
            .unwrap();
        let render = || {
            render_markdown(&scan, &db.list_findings(None).unwrap(), &db.coverage_summary(scan.id).unwrap(), &ScanComparison::default())
        };
        let id = render();
        for text in ["# Laporan Uji Keamanan", "## Temuan", "[TINGGI] SQL Injection", "**Dampak**: dampak", "**Rekomendasi**: saran", "Belum dimulai", "Terbuka"] {
            assert!(id.contains(text), "{text}\n{id}");
        }
        set_current(Lang::En);
        let en = render();
        for text in ["# Security Test Report", "## Findings", "[HIGH] SQL Injection", "**Impact**: dampak", "**Recommendation**: saran", "Not started", "Open"] {
            assert!(en.contains(text), "{text}\n{en}");
        }
        for text in ["Temuan", "Dampak", "Rekomendasi", "Tingkat"] {
            assert!(!en.contains(text), "{text}\n{en}");
        }
    }

    #[test]
    fn report_shows_what_changed() {
        let db = Database::open_in_memory(SecretBox::from_bytes([3u8; 32])).unwrap();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let scan = |findings: &[(&str, &str)]| {
            let id = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
            for (name, poc) in findings {
                db.create_finding(id, None, name, "sqli", "High", "high", "executed-live", "s", poc, "", "").unwrap();
            }
            db.update_task_status(id, "achieved").unwrap();
            db.set_task_verification(id, "done", None).unwrap();
            db.get_task(id).unwrap().unwrap()
        };
        let first = scan(&[("Lama", "GET /a"), ("Hilang", "GET /b")]);
        let second = scan(&[("Tetap", "GET /a"), ("Segar", "GET /c")]);
        let render = |task: &TaskRecord| {
            let findings = db.list_findings(Some(task.id)).unwrap();
            let compared = compare_with_previous(&db, task).unwrap();
            (render_markdown(task, &findings, &db.coverage_summary(task.id).unwrap(), &compared), render_csv(&findings, &compared))
        };
        let (md, csv) = render(&second);
        for text in [
            "- Dibanding Scan #1: **1** baru, **1** masih ada, **1** tidak muncul lagi\n",
            "**Dibanding Scan #1**: Masih ada",
            "**Dibanding Scan #1**: Baru",
            "## Tidak Muncul Lagi",
            "Ini bukan bukti sudah diperbaiki.",
            "- [TINGGI] Hilang\n",
        ] {
            assert!(md.contains(text), "{text}\n{md}");
        }
        let ends = |name: &str| csv.lines().find(|l| l.contains(name)).unwrap().rsplit(',').next().unwrap().to_string();
        assert!(csv.lines().next().unwrap().ends_with(",comparison"), "{csv}");
        assert_eq!([ends("Tetap"), ends("Segar"), ends("Hilang")], ["still", "new", "gone"]);

        let (md, csv) = render(&first);
        assert!(!md.contains("Dibanding") && !md.contains("Tidak Muncul Lagi"), "{md}");
        assert!(csv.lines().nth(1).unwrap().ends_with(','), "{csv}");
    }
}
