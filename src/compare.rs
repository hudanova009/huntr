//! Recognises the same finding in two scans by where it is, not by the name the
//! AI gave it.

use crate::db::{Database, FindingRecord, TaskRecord};
use anyhow::Result;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

static REQUEST_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(https?://\S+|/\S*)").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s'"`<>)\]]+"#).unwrap());
static CURL_METHOD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:-X|--request)[\s=]*([A-Z]+)").unwrap());
static CURL_BODY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s(?:-d|--data\S*|-F|--form)\s").unwrap());

static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[A-Za-z-]+: .*$").unwrap());
static BODY_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)(?:^|[&'"])([A-Za-z_][\w.\[\]-]*)=|"([A-Za-z_][\w.-]*)"\s*:"#).unwrap()
});

/// Method, address, and the text around them.
fn split_request(poc: &str) -> Option<(String, &str, String)> {
    if let Some(m) = REQUEST_LINE.captures(poc) {
        let address = m.get(2)?;
        return Some((m[1].to_string(), address.as_str(), poc[address.end()..].to_string()));
    }
    let address = ADDRESS.find(poc)?;
    let method = match CURL_METHOD.captures(poc) {
        Some(m) => m[1].to_string(),
        None if CURL_BODY.is_match(poc) => "POST".into(),
        None => "GET".into(),
    };
    Some((method, address.as_str(), format!("{} {}", &poc[..address.start()], &poc[address.end()..])))
}

/// The request a PoC sends: its method and its path as `clean_path` writes it.
pub fn poc_request(poc: &str) -> Option<(String, String)> {
    split_request(poc).map(|(method, address, _)| (method, clean_path(address)))
}

/// The names of the inputs a PoC sends, in its query and in its body.
fn input_names(poc: &str) -> BTreeSet<String> {
    let Some((method, address, rest)) = split_request(poc) else {
        return BTreeSet::new();
    };
    let query = address.split_once('?').map_or("", |(_, q)| q);
    let mut names: BTreeSet<String> = query
        .split('&')
        .filter_map(|pair| pair.split('=').next())
        .filter(|name| name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
        .map(str::to_lowercase)
        .collect();
    if !matches!(method.as_str(), "GET" | "HEAD") {
        let body = HEADER.replace_all(&rest, "");
        names.extend(BODY_NAME.captures_iter(&body).filter_map(|m| Some(m.get(1).or(m.get(2))?.as_str().to_lowercase())));
    }
    names
}

/// The path of an address, the same for every record, payload and spelling:
/// without host and query, numbers as `{n}`, and cut where it climbs out of a folder.
pub fn clean_path(address: &str) -> String {
    let after_host = match address.split_once("://") {
        Some((_, rest)) => rest.find(['/', '?', '#']).map_or("", |at| &rest[at..]),
        None => address,
    };
    let path = after_host.split(['?', '#']).next().unwrap_or_default();
    let path = path.trim_end_matches(['.', ',', ';', ':', ')', '"', '\'', '`']);
    let mut clean = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part.to_lowercase().replace("%2e", ".").starts_with("..") {
            break;
        }
        clean.push('/');
        clean.push_str(if part.bytes().all(|b| b.is_ascii_digit()) { "{n}" } else { part });
    }
    if clean.is_empty() { "/".into() } else { clean }
}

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
    let here: HashSet<String> = now.iter().filter_map(finding_key).collect();
    result.new = left.iter().map(|f| f.id).collect();
    result.gone = before.iter().filter(|f| finding_key(f).is_none_or(|k| !here.contains(&k))).map(|f| f.id).collect();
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

/// What the owner decided about a finding in an earlier scan also holds now.
pub fn carry_judgement(db: &Database, finding: &FindingRecord) -> Result<()> {
    let earlier = earlier_matches(db, finding)?;
    if let Some(judged) = earlier.first().filter(|f| is_dismissed(f)) {
        db.update_finding_status(finding.id, &judged.status, None)?;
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

    #[test]
    fn poc_names_a_method_and_a_path() {
        for (poc, method, path) in [
            ("GET /search?query=1'%20OR%20'1'='1 HTTP/1.1\nHost: 127.0.0.1:3000", "GET", "/search"),
            ("GET http://h:1/search/?q=x", "GET", "/search"),
            ("1. Login as staff\n2. Send POST /api/users/15/role with {\"role\":\"admin\"}", "POST", "/api/users/{n}/role"),
            ("curl -s 'https://a.id/laporan?id=1 UNION SELECT 1'", "GET", "/laporan"),
            ("curl http://a.id/login -d 'user=x'", "POST", "/login"),
            ("curl -X DELETE \"http://a.id/api/laporan/7\".", "DELETE", "/api/laporan/{n}"),
            ("Open http://a.id, then type the payload.", "GET", "/"),
            ("GET /files/../../etc/passwd HTTP/1.1", "GET", "/files"),
            ("GET /files/..%2f..%2fetc/passwd HTTP/1.1", "GET", "/files"),
        ] {
            assert_eq!(poc_request(poc), Some((method.to_string(), path.to_string())), "{poc}");
        }
        for poc in ["", "Log in as admin and press approve", "Content-Type: text/html", "please get /etc"] {
            assert_eq!(poc_request(poc), None, "{poc}");
        }
    }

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
        // The same parameter first; what is left over is new.
        assert_eq!(
            compare(&[at(1, q)], &[at(10, "GET /search?sort=1"), at(11, q)]),
            Comparison { new: vec![10], still: vec![(11, 1)], gone: vec![] }
        );
    }

    #[test]
    fn input_names_come_from_the_query_and_the_body() {
        let names = |poc: &str| input_names(poc).into_iter().collect::<Vec<_>>().join(",");
        assert_eq!(names("GET /search?Q=' OR 1=1&page=2 HTTP/1.1\nCookie: sid=1"), "q");
        assert_eq!(names("GET /search?q=1&page=2 HTTP/1.1"), "page,q");
        assert_eq!(names("POST /login HTTP/1.1\nHost: a\nCookie: sid=1\n\nuser=admin' OR 1=1--&pass=x"), "pass,user");
        assert_eq!(names("Send POST /api/users/15/role with {\"role\": \"admin\"}"), "role");
        assert_eq!(names("curl http://a.id/login -d 'user=x'"), "user");
        assert_eq!(names("press approve"), "");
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
}
