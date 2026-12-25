//! Integrasi foxguard (SAST statis, read-only) untuk HUNTR.
//!
//! Dipanggil hanya bila sebuah website punya folder kode lokal. Menyediakan
//! peta route (termasuk route tanpa penjaga otentikasi) dan dugaan statis yang
//! disemai ke otak scan sebagai fakta — tidak pernah sebagai Temuan sampai
//! dibuktikan dari luar. Lihat `docs/superpowers/specs/2026-12-25-huntr-foxguard-integrasi-design.md`.

pub mod correlate;
pub mod normalize;
pub mod parse;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::json;

use crate::config::AppConfig;
use crate::db::Database;
use self::normalize::{to_seeds, Seeds};
use self::parse::{parse_graph, parse_scan, parse_secrets};

/// Argumen subperintah `graph` — hanya subperintah + root (tanpa jaringan).
pub fn graph_args(root: &str) -> Vec<String> {
    vec!["graph".to_string(), "--missing-guard".to_string(), root.to_string()]
}

/// Scan kerentanan = perintah default foxguard, keluaran JSON.
pub fn scan_args(root: &str) -> Vec<String> {
    vec!["--format".to_string(), "json".to_string(), root.to_string()]
}

/// Pindai rahasia hardcoded, keluaran JSON.
pub fn secrets_args(root: &str) -> Vec<String> {
    vec![
        "secrets".to_string(),
        "--format".to_string(),
        "json".to_string(),
        root.to_string(),
    ]
}

/// Temukan biner foxguard: config/env eksplisit, lalu rilis terpin
/// (`deploy/foxguard.pin`, diverifikasi SHA-256). Tak ada = `None` → fitur mati.
pub fn locate_binary(cfg: &AppConfig) -> Option<PathBuf> {
    if let Some(p) = cfg
        .foxguard_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    locate_pinned()
}

fn locate_pinned() -> Option<PathBuf> {
    // deploy/foxguard.pin: baris `path=<relatif>` dan `sha256=<hex>`.
    let pin = std::fs::read_to_string("deploy/foxguard.pin").ok()?;
    let mut path: Option<String> = None;
    let mut sha: Option<String> = None;
    for line in pin.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("path=") {
            path = Some(v.trim().to_string());
        }
        if let Some(v) = line.strip_prefix("sha256=") {
            sha = Some(v.trim().to_ascii_lowercase());
        }
    }
    let path = PathBuf::from(path?);
    if !path.exists() {
        return None;
    }
    if let Some(expected) = sha {
        let bytes = std::fs::read(&path).ok()?;
        if sha256_hex(&bytes) != expected {
            return None;
        }
    }
    Some(path)
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Jalankan foxguard (read-only, tanpa jaringan) pada `app_root`, dibatasi waktu.
/// Subperintah yang gagal/kosong dilewati tanpa menggagalkan keseluruhan.
pub fn run(bin: &Path, app_root: &Path, timeout: Duration) -> Result<Seeds> {
    let root = app_root.to_string_lossy().to_string();
    let graph = run_one(bin, &graph_args(&root), timeout)
        .ok()
        .and_then(|o| parse_graph(&o).ok())
        .unwrap_or_default();
    let scan = run_one(bin, &scan_args(&root), timeout)
        .ok()
        .and_then(|o| parse_scan(&o).ok())
        .unwrap_or_default();
    let secrets = run_one(bin, &secrets_args(&root), timeout)
        .ok()
        .and_then(|o| parse_secrets(&o).ok())
        .unwrap_or_default();
    Ok(to_seeds(&graph, &scan, &secrets))
}

/// Jalankan satu subperintah dengan batas waktu lewat thread + channel.
/// Keluaran dianggap sukses bila exit 0 ATAU stdout tak kosong (foxguard keluar
/// non-nol saat menemукan temuan tetapi tetap mencetak JSON).
fn run_one(bin: &Path, args: &[String], timeout: Duration) -> Result<String> {
    let (tx, rx) = mpsc::channel();
    let bin = bin.to_path_buf();
    let args = args.to_vec();
    thread::spawn(move || {
        let mut cmd = Command::new(&bin);
        cmd.args(&args);
        crate::pack::spawn::hidden(&mut cmd);
        let out = cmd.output();
        let _ = tx.send(out);
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(output)) if output.status.success() || !output.stdout.is_empty() => {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        }
        Ok(Ok(output)) => Err(anyhow!("foxguard keluar {:?}", output.status.code())),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err(anyhow!("foxguard melewati batas waktu")),
    }
}

/// Semai hasil foxguard ke graf eksplorasi: satu fakta peta (route +
/// route tak-terjaga) lalu satu fakta `kind:"lead"` per dugaan. Dugaan
/// berstatus `belum_terbukti` — tak pernah jadi Temuan tanpa bukti luar.
pub fn seed_into_graph(db: &Database, exploration_id: i64, seeds: &Seeds) -> Result<()> {
    // Fakta peta: ringkasan + daftar route tak-terjaga (prioritas 1 agar
    // planner melihatnya lebih dulu). Bukan lead.
    db.add_node(
        exploration_id,
        "fact",
        json!({
            "source": "static_analysis",
            "summary": seeds.map_fact.summary,
            "detail": seeds.map_fact.detail
        }),
        1,
        "confirmed",
        Some("foxguard"),
    )?;
    // Tiap dugaan: fakta ber-payload lead, status belum_terbukti.
    for lead in &seeds.leads {
        db.add_node(
            exploration_id,
            "fact",
            json!({
                "kind": "lead",
                "source": "static_analysis",
                "status": "belum_terbukti",
                "summary": lead.summary,
                "vuln_class": lead.vuln_class,
                "route": lead.route,
                "file": lead.file,
                "line": lead.line,
                "rule_id": lead.rule_id,
                "severity": lead.severity
            }),
            0,
            "confirmed",
            Some("foxguard"),
        )?;
    }
    Ok(())
}

/// Catat satu baris fakta bahwa analisis statis dilewati (biner tak ada),
/// agar jejaknya terlihat tanpa menjadi dugaan.
pub fn seed_skipped(db: &Database, exploration_id: i64) {
    let _ = db.add_node(
        exploration_id,
        "fact",
        json!({
            "source": "static_analysis",
            "summary": "Analisis statis dilewati: biner foxguard tidak tersedia.",
            "detail": ""
        }),
        0,
        "confirmed",
        Some("foxguard"),
    );
}

#[cfg(test)]
mod seed_tests {
    use super::*;
    use self::normalize::{FactSeed, LeadSeed};

    fn mem() -> Database {
        Database::open_in_memory(crate::crypto::SecretBox::from_bytes([11u8; 32])).unwrap()
    }

    fn sample_seeds() -> Seeds {
        Seeds {
            map_fact: FactSeed {
                summary: "foxguard memetakan 34 route; 8 tanpa penjaga.".into(),
                detail: "GET /api/admin/users (sample/server.js:120)".into(),
            },
            leads: vec![
                LeadSeed {
                    summary: "md5 lemah".into(),
                    vuln_class: "kripto-lemah".into(),
                    route: None,
                    file: "db.js".into(),
                    line: 3,
                    rule_id: "js/no-weak-crypto".into(),
                    severity: "MEDIUM".into(),
                },
                LeadSeed {
                    summary: "token hardcoded".into(),
                    vuln_class: "rahasia".into(),
                    route: None,
                    file: "server.js".into(),
                    line: 9,
                    rule_id: "secret/generic".into(),
                    severity: "HIGH".into(),
                },
            ],
        }
    }

    #[test]
    fn seed_into_graph_inserts_map_and_leads() {
        let db = mem();
        let eid = db
            .create_task("s", "", "g", &[("url".into(), "http://a.id".into())], true, false, false)
            .unwrap()
            .id;
        seed_into_graph(&db, eid, &sample_seeds()).unwrap();

        // dua dugaan
        assert_eq!(db.list_static_leads(eid).unwrap().len(), 2);
        // fakta peta hadir, dan bukan lead
        let facts = db.list_nodes(eid, Some("fact")).unwrap();
        assert!(
            facts.iter().any(|n| n.payload.get("source").and_then(|v| v.as_str())
                == Some("static_analysis")
                && n.payload.get("kind").and_then(|v| v.as_str()) != Some("lead")
                && n.payload.get("detail").and_then(|v| v.as_str()).unwrap_or("")
                    .contains("/api/admin/users")),
            "fakta peta memuat route tak-terjaga"
        );
        // dugaan membawa status belum_terbukti + vuln_class
        let leads = db.list_static_leads(eid).unwrap();
        assert!(leads.iter().all(|n| n.payload.get("status").and_then(|v| v.as_str())
            == Some("belum_terbukti")));
        assert!(leads.iter().any(|n| n.payload.get("vuln_class").and_then(|v| v.as_str())
            == Some("rahasia")));
    }

    #[test]
    fn skipped_fact_is_not_a_lead() {
        let db = mem();
        let eid = db
            .create_task("s", "", "g", &[("url".into(), "http://a.id".into())], true, false, false)
            .unwrap()
            .id;
        seed_skipped(&db, eid);
        assert_eq!(db.list_static_leads(eid).unwrap().len(), 0, "fakta 'dilewati' bukan dugaan");
        assert_eq!(db.list_nodes(eid, Some("fact")).unwrap().len(), 1, "satu fakta tercatat");
    }
}

#[cfg(test)]
mod runner_tests {
    use super::*;

    #[test]
    fn missing_binary_returns_none() {
        let mut cfg = AppConfig::default();
        cfg.foxguard_path = Some("tidak/ada-foxguard.exe".to_string());
        assert!(locate_binary(&cfg).is_none());
    }

    #[test]
    fn command_passes_only_subcommand_and_root() {
        assert_eq!(
            graph_args("/root"),
            vec!["graph".to_string(), "--missing-guard".to_string(), "/root".to_string()]
        );
        // Tidak ada argumen jaringan di subperintah mana pun (percaya+verifikasi).
        for args in [graph_args("/root"), scan_args("/root"), secrets_args("/root")] {
            assert!(
                args.iter().all(|a| !a.contains("http") && !a.starts_with("--url")),
                "tanpa argumen jaringan"
            );
        }
    }

    #[test]
    fn runs_on_repo_sample_if_binary_present() {
        let Some(bin) = std::env::var("HUNTR_FOXGUARD_PATH").ok() else {
            return; // di-skip bila biner tak disediakan
        };
        let seeds = run(Path::new(&bin), Path::new("sample"), Duration::from_secs(90)).unwrap();
        assert!(!seeds.leads.is_empty(), "ada dugaan dari sample");
        assert!(
            seeds.map_fact.detail.contains("/api/admin/users"),
            "peta memuat route tak terjaga"
        );
    }
}
