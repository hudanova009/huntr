//! Recognises the same finding in two scans by where it is, not by the name the
//! AI gave it.

use crate::db::{Database, FindingRecord, TaskRecord};
use crate::poc::{input_names, poc_request};
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

/// Kinds of holes: the phrases and the single words that name them. The first match counts.
const GROUPS: [(&str, &[&str], &[&str]); 11] = [
    ("xss", &["cross-site scripting", "cross site scripting"], &["xss"]),
    ("ssrf", &["server-side request forgery", "server side request forgery"], &["ssrf"]),
    ("csrf", &["cross-site request forgery", "cross site request forgery"], &["csrf", "xsrf"]),
    ("sqli", &["sql injection", "injeksi sql"], &["sqli", "nosqli"]),
    ("rce", &["code execution", "command injection", "command execution", "template injection", "deserialization", "file upload"], &["rce", "ssti"]),
    ("path", &["path traversal", "directory traversal", "file inclusion", "file read"], &["lfi", "rfi"]),
    (
        "access",
        &["access control", "authorization", "object level", "object reference", "unauthenticated", "unauthorized", "missing authentication",
            "privilege", "kontrol akses", "otorisasi", "tanpa login", "hak akses"],
        &["idor", "bola", "bfla"],
    ),
    ("auth", &["authentication", "autentikasi", "session", "brute force", "password", "credential"], &["auth", "jwt", "login"]),
    ("config", &["misconfiguration", "security header", "clickjacking", "konfigurasi"], &["cors", "csp", "tls", "ssl", "hsts"]),
    ("info", &["disclosure", "exposure", "leak", "verbose", "stack trace", "sensitive data", "kebocoran"], &["info"]),
    ("logic", &["race condition", "business logic", "logika"], &["logic"]),
];

/// The kind of hole, from its class or else its name.
pub fn vuln_group(class: &str, name: &str) -> &'static str {
    let group = |text: &str| {
        let text = text.to_lowercase();
        let words: HashSet<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
        GROUPS
            .iter()
            .find(|(_, phrases, single)| phrases.iter().any(|p| text.contains(p)) || single.iter().any(|w| words.contains(w)))
            .map(|(name, ..)| *name)
    };
    group(class).or_else(|| group(name)).unwrap_or("other")
}

/// What makes two findings the same: type, kind of hole, method and path. None
/// when the PoC names no address.
pub fn finding_key(f: &FindingRecord) -> Option<String> {
    let (method, path) = poc_request(&f.poc)?;
    Some(format!("{}|{}|{}|{}", f.finding_type, vuln_group(&f.vuln_class, &f.name), method, path))
}

/// Findings of two scans, by id. `still` holds pairs of now and before.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Comparison {
    pub new: Vec<i64>,
    pub still: Vec<(i64, i64)>,
    pub gone: Vec<i64>,
}

pub fn compare(before: &[FindingRecord], now: &[FindingRecord]) -> Comparison {
    let mut open: Vec<(&FindingRecord, String)> = before.iter().filter_map(|f| Some((f, finding_key(f)?))).collect();
    let mut result = Comparison::default();
    let mut left: Vec<&FindingRecord> = now.iter().collect();
    // Pairs with the same inputs first, then the others at the same address.
    for same_inputs in [true, false] {
        left.retain(|f| {
            let Some(key) = finding_key(f) else { return true };
            let inputs = input_names(&f.poc);
            let found = open.iter().position(|(old, k)| *k == key && (!same_inputs || input_names(&old.poc) == inputs));
            if let Some(at) = found {
                result.still.push((f.id, open.remove(at).0.id));
            }
            found.is_none()
        });
    }
    result.new = left.iter().map(|f| f.id).collect();
    // The same hole can be reported twice in one scan and once in the next.
    let here = |f: &FindingRecord| Some((finding_key(f)?, input_names(&f.poc)));
    let found: HashSet<_> = now.iter().filter_map(here).collect();
    let paired: HashSet<i64> = result.still.iter().map(|(_, old)| *old).collect();
    result.gone = before.iter().filter(|f| !paired.contains(&f.id) && here(f).is_none_or(|h| !found.contains(&h))).map(|f| f.id).collect();
    result.still.sort_unstable();
    result
}

#[derive(Debug, Serialize)]
pub struct BaseScan {
    pub id: i64,
    pub created_at: String,
}

/// A scan next to the finished one of the same kind before it.
#[derive(Debug, Default, Serialize)]
pub struct ScanComparison {
    pub base: Option<BaseScan>,
    /// Only then can anything count as no longer seen.
    pub finished: bool,
    /// "new" or "still", by finding id; empty without a base.
    pub labels: BTreeMap<i64, &'static str>,
    /// Findings of the base that are no longer seen, without those the owner dismissed.
    pub gone: Vec<FindingRecord>,
}

pub fn compare_with_previous(db: &Database, scan: &TaskRecord) -> Result<ScanComparison> {
    let finished = scan.status == "achieved" && matches!(scan.verification_status.as_str(), "done" | "skipped");
    let Some(base) = db.comparison_base(scan.id)? else {
        return Ok(ScanComparison { finished, ..Default::default() });
    };
    let mut gone = db.list_findings(Some(base.id))?;
    let found = compare(&gone, &db.list_findings(Some(scan.id))?);
    gone.retain(|f| finished && found.gone.contains(&f.id) && !is_dismissed(f));
    let still = found.still.iter().map(|(now, _)| (*now, "still"));
    Ok(ScanComparison {
        base: Some(BaseScan { id: base.id, created_at: base.created_at }),
        finished,
        labels: found.new.iter().map(|id| (*id, "new")).chain(still).collect(),
        gone,
    })
}

/// Whether a match of `earlier_matches` is surely the same hole. One address can have
/// several faults of a broad kind, so there the names must be alike too.
fn is_surely_same(a: &FindingRecord, b: &FindingRecord) -> bool {
    const PRECISE: [&str; 6] = ["xss", "ssrf", "csrf", "sqli", "rce", "path"];
    let precise = a.finding_type != "fungsional" && PRECISE.contains(&vuln_group(&a.vuln_class, &a.name));
    precise || alike(&a.name, &b.name)
}

/// Whether two names share at least half of their words.
fn alike(a: &str, b: &str) -> bool {
    let words = |name: &str| {
        let name = name.to_lowercase();
        name.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(str::to_string).collect::<HashSet<_>>()
    };
    let (a, b) = (words(a), words(b));
    2 * a.intersection(&b).count() >= a.union(&b).count()
}

/// The same finding, with the same inputs, in earlier scans of the website; newest first.
pub fn earlier_matches(db: &Database, finding: &FindingRecord) -> Result<Vec<FindingRecord>> {
    let Some(key) = finding_key(finding) else {
        return Ok(Vec::new());
    };
    let inputs = input_names(&finding.poc);
    let mut found = Vec::new();
    for scan in db.list_website_scans(db.website_id_of_task(finding.exploration_id)?)? {
        if scan.id < finding.exploration_id {
            found.extend(db.list_findings(Some(scan.id))?.into_iter().filter(|f| finding_key(f).as_ref() == Some(&key) && input_names(&f.poc) == inputs));
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.id));
    Ok(found)
}

/// What the owner decided about a finding in an earlier scan also holds now, and
/// the finding says where it was decided. In doubt the owner decides again: a hole
/// that is hidden by mistake is worse.
pub fn carry_judgement(db: &Database, finding: &FindingRecord) -> Result<()> {
    let earlier = earlier_matches(db, finding)?;
    if let Some(judged) = earlier.iter().find(|f| is_surely_same(f, finding)).filter(|f| is_dismissed(f)) {
        db.carry_finding_status(finding.id, &judged.status, judged.carried_from.unwrap_or(judged.exploration_id))?;
    }
    Ok(())
}

/// The owner said this is not a hole, or not to be fixed.
pub fn is_dismissed(f: &FindingRecord) -> bool {
    matches!(f.status.as_str(), "false_positive" | "ignored")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(id: i64, name: &str, class: &str, poc: &str) -> FindingRecord {
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([3u8; 32])).unwrap();
        let scan = db.create_task("t", "", "g", &[("url".into(), "http://a.id".into())], true, false, false).unwrap().id;
        let mut f = db.create_finding(scan, None, name, class, "High", "high", "executed-live", "s", poc, "", "").unwrap();
        f.id = id;
        f
    }

    fn key(name: &str, class: &str, poc: &str) -> Option<String> {
        finding_key(&finding(1, name, class, poc))
    }

    #[test]
    fn key_ignores_the_name_and_the_payload() {
        let a = key("SQL Injection in Search Endpoint", "Other", "GET /search?q=' OR 1=1 HTTP/1.1\nHost: h:1");
        assert_eq!(a.as_deref(), Some("keamanan|sqli|GET|/search"));
        assert_eq!(a, key("Pencarian bisa disuntik", "SQLi", "GET http://h:1/search/?q=x"));
        assert_ne!(a, key("Reflected XSS", "XSS", "GET /search?q=<script>"));
    }

    #[test]
    fn key_keeps_method_and_path() {
        let of = |poc| key("IDOR", "access", poc);
        assert_ne!(of("POST /login"), of("GET /login"));
        assert_eq!(of("GET /api/users/5"), of("GET /api/users/9"));
        assert_ne!(of("GET /api/users/5"), of("GET /api/users"));
    }

    #[test]
    fn groups_follow_the_kind_of_hole() {
        for (class, name, group) in [
            ("Broken Object Level Authorization (BOLA) / Missing Function Level Access Control", "User list", "access"),
            ("Other", "Unauthenticated Access / Broken Access Control on /api/admin/users", "access"),
            ("", "Missing authentication on admin page", "access"),
            ("", "Authentication bypass through weak JWT", "auth"),
            ("XSS", "SQL error shown in a script", "xss"),
            ("", "Cross-Site Request Forgery on profile", "csrf"),
            ("", "Remote Code Execution via upload", "rce"),
            ("", "Resource listing", "other"),
            ("", "Server-Side Request Forgery", "ssrf"),
            ("", "Local file inclusion", "path"),
            ("", "Missing security headers", "config"),
            ("", "Verbose error message", "info"),
            ("", "Race condition on voting", "logic"),
        ] {
            assert_eq!(vuln_group(class, name), group, "{class} / {name}");
        }
    }

    #[test]
    fn unreadable_path_is_always_new() {
        let old = finding(1, "Approve fails", "", "log in and press approve");
        let same = finding(2, "Approve fails", "", "log in and press approve");
        assert_eq!(compare(&[old], &[same]), Comparison { new: vec![2], still: vec![], gone: vec![1] });
    }

    #[test]
    fn two_findings_with_one_key_pair_up() {
        let at = |id, poc| finding(id, "SQL injection", "sqli", poc);
        let q = "GET /search?q=1";
        assert_eq!(
            compare(&[at(1, q), at(2, q), at(3, "GET /other")], &[at(10, q)]),
            Comparison { new: vec![], still: vec![(10, 1)], gone: vec![3] },
            "the second old one is not gone: the same hole is still there"
        );
        assert_eq!(
            compare(&[at(1, q), at(2, "GET /search?sort=1")], &[at(10, q)]),
            Comparison { new: vec![], still: vec![(10, 1)], gone: vec![2] },
            "another input is another hole"
        );
        // The same parameter first; what is left over is new.
        assert_eq!(
            compare(&[at(1, q)], &[at(10, "GET /search?sort=1"), at(11, q)]),
            Comparison { new: vec![10], still: vec![(11, 1)], gone: vec![] }
        );
    }

    /// Scans of one website: (kind, status, verification).
    fn scans(list: &[(&str, &str, &str)]) -> (Database, Vec<i64>) {
        let db = Database::open_in_memory(crate::crypto::SecretBox::from_bytes([3u8; 32])).unwrap();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let ids = list
            .iter()
            .map(|(kind, status, verified)| {
                let id = db.create_website_scan(site, "S", "", "g", kind, true, false, false).unwrap().id;
                db.update_task_status(id, status).unwrap();
                db.set_task_verification(id, verified, None).unwrap();
                id
            })
            .collect();
        (db, ids)
    }

    #[test]
    fn base_is_the_last_finished_scan_of_the_same_kind() {
        let (db, ids) = scans(&[
            ("quick", "achieved", "done"),
            ("quick", "achieved", "skipped"),
            ("full", "achieved", "done"),
            ("quick", "paused", "pending"),
            ("quick", "achieved", "running"),
            ("quick", "running", "pending"),
            ("quick", "achieved", "done"),
        ]);
        assert_eq!(db.comparison_base(ids[5]).unwrap().unwrap().id, ids[1]);
    }

    #[test]
    fn first_scan_has_no_base() {
        let (db, ids) = scans(&[("quick", "achieved", "done"), ("full", "running", "pending")]);
        assert!(db.comparison_base(ids[0]).unwrap().is_none());
        assert!(db.comparison_base(ids[1]).unwrap().is_none());
    }

    /// A decision carries over only when it is surely about the same thing.
    #[test]
    fn decisions_stay_with_their_finding() {
        let carried = |kind: &str, class: &str, old: (&str, &str), new: (&str, &str)| {
            let (db, ids) = scans(&[("quick", "achieved", "done"), ("quick", "running", "pending")]);
            let make = |scan, (name, poc): (&str, &str)| {
                if kind == "fungsional" {
                    db.create_functional_bug(scan, None, name, "s", poc, "", "", "High").unwrap()
                } else {
                    db.create_finding(scan, None, name, class, "High", "high", "executed-live", "s", poc, "", "").unwrap()
                }
            };
            db.update_finding_status(make(ids[0], old).id, "false_positive", None).unwrap();
            let found = make(ids[1], new);
            carry_judgement(&db, &found).unwrap();
            let after = db.get_finding(found.id).unwrap().unwrap();
            let from = |f: &FindingRecord| serde_json::to_value(f).unwrap()["carried_from"].as_i64();
            assert_eq!(from(&after), (after.status == "false_positive").then_some(ids[0]), "the owner sees where it was decided");
            db.update_finding_status(found.id, "open", None).unwrap();
            assert_eq!(from(&db.get_finding(found.id).unwrap().unwrap()), None, "now it was decided here");
            after.status == "false_positive"
        };
        for (kind, class, old, new) in [
            ("fungsional", "", ("Empty title is accepted", "POST /reports\n{\"title\": \"\"}"), ("Report is saved twice", "POST /reports\n{\"title\": \"a\"}")),
            ("keamanan", "access", ("IDOR: staff reads reports of colleagues", "GET /api/reports/7"), ("Reports readable without login", "GET /api/reports/7")),
            ("keamanan", "access", ("Staff sees the user list", "POST /login {\"u\":\"staf\"}\nGET /api/users"), ("Staff sees the user list", "POST /login {\"u\":\"staf\"}\nDELETE /api/reports/7")),
            ("keamanan", "Security Misconfiguration", ("Missing CSP header", "GET /"), ("CORS allows every origin", "GET /")),
            ("keamanan", "", ("Open redirect", "GET /go?next=//evil"), ("Mass assignment", "GET /go?next=1")),
        ] {
            assert!(!carried(kind, class, old, new), "{old:?} / {new:?}");
        }
        for (kind, class, old, new) in [
            ("keamanan", "sqli", ("SQL injection in search", "GET /search?q='"), ("Pencarian bisa disuntik", "GET /search?q=1")),
            ("keamanan", "Security Misconfiguration", ("Missing CSP header", "GET /"), ("CSP header missing", "GET /")),
            ("fungsional", "", ("Empty title is accepted", "POST /reports\n{\"title\": \"\"}"), ("Empty title accepted", "POST /reports\n{\"title\": \"\"}")),
        ] {
            assert!(carried(kind, class, old, new), "{old:?} / {new:?}");
        }
    }
}
