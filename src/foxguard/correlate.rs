//! Verifikasi empiris: saat sebuah Temuan dilaporkan (sudah direproduksi
//! langsung pada target hidup), promosikan dugaan statis yang cocok dari
//! `belum_terbukti` → `terbukti`, dan tautkan Temuan → dugaan dengan relasi
//! `confirms`. Dugaan yang tak tereproduksi tetap `belum_terbukti`. Ini
//! menutup lingkar "percaya + verifikasi" tanpa pernah menjadikan dugaan
//! sebagai Temuan dengan sendirinya.

use anyhow::Result;
use serde_json::{json, Value};

use crate::db::Database;

/// Apakah teks Temuan menandakan isu otorisasi/akses (untuk route tak-terjaga)?
fn is_authz(text_lower: &str) -> bool {
    const MARK: [&str; 9] = [
        "idor",
        "authoriz",
        "otorisasi",
        "access control",
        "kontrol akses",
        "bola",
        "broken object",
        "privilege",
        "akses tidak sah",
    ];
    MARK.iter().any(|m| text_lower.contains(m))
}

/// Stem path yang dapat dicocokkan dari sebuah route "METHOD /path/:id":
/// buang method, potong di parameter pertama (":"), sisakan prefiks stabil.
fn route_stem(route: &str) -> Option<String> {
    let path = route.split_whitespace().nth(1).unwrap_or(route);
    let stem = path.split(':').next().unwrap_or(path).trim_end_matches('/');
    // butuh sesuatu yang lebih spesifik dari "/" belaka
    if stem.len() > 1 {
        Some(stem.to_ascii_lowercase())
    } else {
        // route tanpa segmen (mis. "/") — pakai path apa adanya bila > 1 char
        (path.len() > 1).then(|| path.to_ascii_lowercase())
    }
}

/// Klasifikasikan teks Temuan (bebas, dari AI) ke slug kelas yang sepadan
/// dengan keluaran `normalize::classify`, agar bisa dibandingkan dengan
/// `vuln_class` dugaan. `None` bila tak terklasifikasi (maka tak dicocokkan).
fn finding_class(text_lower: &str) -> Option<String> {
    let has = |m: &str| text_lower.contains(m);
    let c = if has("sql") {
        "sqli"
    } else if has("md5") || has("sha1") || has("weak crypto") || has("weak hash") || has("kripto") {
        "kripto-lemah"
    } else if has("secret")
        || has("hardcoded")
        || has("hard-coded")
        || has("api key")
        || has("apikey")
        || has("rahasia")
        || has("credential")
        || has("kredensial")
    {
        "rahasia"
    } else if has("command inj") || has("rce") || has("remote code") || has("os command") {
        "injeksi-perintah"
    } else if has("ssrf") {
        "ssrf"
    } else if has("open redirect") || has("open-redirect") {
        "open-redirect"
    } else if has("traversal") || has("path travers") {
        "path-traversal"
    } else if has("ssti") || has("template inj") {
        "injeksi-templat"
    } else if has("xss") || has("cross-site script") {
        "xss"
    } else if has("jwt") {
        "jwt-lemah"
    } else {
        return None;
    };
    Some(c.to_string())
}

/// Apakah `token` muncul di `text` dengan batas non-alfanumerik di kedua sisi,
/// agar "user.json" tak cocok dengan token "user.js", dan "mydb.js" tak cocok
/// dengan "db.js".
fn contains_token(text: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(pos) = text[i..].find(token) {
        let start = i + pos;
        let end = start + token.len();
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        i = start + 1;
    }
    false
}

/// Apakah dugaan `payload` dikonfirmasi oleh Temuan dengan teks (lowercase) ini?
pub fn lead_matches(payload: &Value, text_lower: &str) -> bool {
    // Dugaan route (missing-guard): butuh path cocok DAN Temuan bernuansa otorisasi.
    if payload.get("rule_id").and_then(|v| v.as_str()) == Some("missing-guard") {
        if let Some(route) = payload.get("route").and_then(|v| v.as_str()) {
            if let Some(stem) = route_stem(route) {
                return text_lower.contains(&stem) && is_authz(text_lower);
            }
        }
        return false;
    }
    // Dugaan kode (scan/secrets): butuh KELAS kerentanan cocok DAN nama berkas
    // (basename, sebagai token utuh) muncul di teks. Keduanya wajib agar satu
    // Temuan tak mempromosikan setiap dugaan yang kebetulan seberkas.
    if let (Some(file), Some(class)) = (
        payload.get("file").and_then(|v| v.as_str()),
        payload.get("vuln_class").and_then(|v| v.as_str()),
    ) {
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file).to_ascii_lowercase();
        if base.len() >= 4
            && finding_class(text_lower).as_deref() == Some(class)
            && contains_token(text_lower, &base)
        {
            return true;
        }
    }
    false
}

/// Promosikan setiap dugaan statis yang cocok dengan Temuan ini. Mengembalikan
/// jumlah dugaan yang dipromosikan.
pub fn confirm_leads(
    db: &Database,
    exploration_id: i64,
    finding_node_id: i64,
    finding_text: &str,
) -> Result<usize> {
    let text = finding_text.to_ascii_lowercase();
    let mut promoted = 0usize;
    for lead in db.list_static_leads(exploration_id)? {
        if lead.payload.get("status").and_then(|v| v.as_str()) == Some("terbukti") {
            continue; // sudah terbukti
        }
        if lead_matches(&lead.payload, &text) {
            let mut p = lead.payload.clone();
            if let Some(obj) = p.as_object_mut() {
                obj.insert("status".into(), json!("terbukti"));
                obj.insert("confirmed_by".into(), json!(finding_node_id));
            }
            db.update_node_payload(lead.id, &p)?;
            let _ = db.add_edge(exploration_id, finding_node_id, lead.id, "confirms");
            promoted += 1;
        }
    }
    Ok(promoted)
}

#[cfg(test)]
mod tests {
    use super::super::normalize::{FactSeed, LeadSeed, Seeds};
    use super::super::seed_into_graph;
    use super::*;

    fn db_with(leads: Vec<LeadSeed>) -> (Database, i64) {
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([12u8; 32])).unwrap();
        let eid = db
            .create_task("s", "", "g", &[("url".into(), "http://a.id".into())], true, false, false)
            .unwrap()
            .id;
        let seeds = Seeds { map_fact: FactSeed::default(), leads };
        seed_into_graph(&db, eid, &seeds).unwrap();
        (db, eid)
    }

    fn route_lead(route: &str) -> LeadSeed {
        LeadSeed {
            summary: format!("Route tanpa penjaga: {route}"),
            vuln_class: "otorisasi".into(),
            route: Some(route.into()),
            file: "server.js".into(),
            line: 1,
            rule_id: "missing-guard".into(),
            severity: "HIGH".into(),
        }
    }

    fn code_lead(file: &str, class: &str) -> LeadSeed {
        LeadSeed {
            summary: format!("isu di {file}"),
            vuln_class: class.into(),
            route: None,
            file: file.into(),
            line: 3,
            rule_id: "js/x".into(),
            severity: "MEDIUM".into(),
        }
    }

    fn status_of(db: &Database, eid: i64, route_or_file: &str) -> String {
        db.list_static_leads(eid)
            .unwrap()
            .into_iter()
            .find(|n| {
                n.payload.get("route").and_then(|v| v.as_str()) == Some(route_or_file)
                    || (n.payload.get("route").map_or(true, |v| v.is_null())
                        && n.payload.get("file").and_then(|v| v.as_str()) == Some(route_or_file))
            })
            .and_then(|n| n.payload.get("status").and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_default()
    }

    #[test]
    fn route_lead_promoted_when_authz_finding_names_route() {
        let (db, eid) =
            db_with(vec![route_lead("GET /api/admin/users"), route_lead("GET /api/export")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(
            &db,
            eid,
            fnode,
            "IDOR: GET /api/admin/users/3 mengembalikan data pengguna lain",
        )
        .unwrap();
        assert_eq!(n, 1, "satu dugaan route dipromosikan");
        assert_eq!(status_of(&db, eid, "GET /api/admin/users"), "terbukti");
        assert_eq!(status_of(&db, eid, "GET /api/export"), "belum_terbukti", "yang lain tetap");
    }

    #[test]
    fn login_route_not_promoted_by_non_authz_finding() {
        let (db, eid) = db_with(vec![route_lead("POST /login")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(&db, eid, fnode, "SQL injection pada POST /login via parameter user")
            .unwrap();
        assert_eq!(n, 0, "temuan SQLi bukan konfirmasi penjaga-hilang");
        assert_eq!(status_of(&db, eid, "POST /login"), "belum_terbukti");
    }

    #[test]
    fn code_lead_promoted_when_finding_names_file() {
        let (db, eid) = db_with(vec![code_lead("db.js", "kripto-lemah")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(&db, eid, fnode, "Hash md5 lemah terpakai di db.js baris 3").unwrap();
        assert_eq!(n, 1);
        assert_eq!(status_of(&db, eid, "db.js"), "terbukti");
    }

    #[test]
    fn same_file_other_class_not_promoted() {
        // db.js punya dua dugaan kelas berbeda; satu Temuan SQLi yang menyebut
        // db.js hanya boleh mempromosikan dugaan SQLi, bukan kripto-lemah.
        let (db, eid) = db_with(vec![code_lead("db.js", "kripto-lemah"), code_lead("db.js", "sqli")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(&db, eid, fnode, "SQL injection lewat parameter id di db.js").unwrap();
        assert_eq!(n, 1, "hanya dugaan sqli yang cocok");
        let sqli = db
            .list_static_leads(eid)
            .unwrap()
            .into_iter()
            .find(|l| l.payload.get("vuln_class").and_then(|v| v.as_str()) == Some("sqli"))
            .unwrap();
        assert_eq!(sqli.payload.get("status").and_then(|v| v.as_str()), Some("terbukti"));
        let crypto = db
            .list_static_leads(eid)
            .unwrap()
            .into_iter()
            .find(|l| l.payload.get("vuln_class").and_then(|v| v.as_str()) == Some("kripto-lemah"))
            .unwrap();
        assert_eq!(
            crypto.payload.get("status").and_then(|v| v.as_str()),
            Some("belum_terbukti"),
            "dugaan kripto seberkas tetap belum terbukti"
        );
    }

    #[test]
    fn basename_token_boundary_not_loose_substring() {
        // Temuan menyebut user.json (berkas lain), bukan user.js milik dugaan.
        let (db, eid) = db_with(vec![code_lead("user.js", "sqli")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(&db, eid, fnode, "SQL injection di config user.json").unwrap();
        assert_eq!(n, 0, "user.json bukan user.js");
        assert_eq!(status_of(&db, eid, "user.js"), "belum_terbukti");
    }

    #[test]
    fn unrelated_finding_promotes_nothing() {
        let (db, eid) = db_with(vec![route_lead("GET /api/admin/users"), code_lead("db.js", "x")]);
        let fnode = db
            .add_node(eid, "finding", json!({"name": "x"}), 100, "confirmed", Some("w"))
            .unwrap()
            .id;
        let n = confirm_leads(&db, eid, fnode, "Reflected XSS pada /search?q= di halaman cari")
            .unwrap();
        assert_eq!(n, 0);
    }
}
