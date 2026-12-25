//! Recognises the same finding in two scans by where it is, not by the name the
//! AI gave it.

use regex::Regex;
use std::sync::LazyLock;

static REQUEST_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(https?://\S+|/\S*)").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s'"`<>)\]]+"#).unwrap());
static CURL_METHOD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:-X|--request)[\s=]*([A-Z]+)").unwrap());
static CURL_BODY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s(?:-d|--data\S*|-F|--form)\s").unwrap());

/// The request a PoC sends: its method and its path as `clean_path` writes it.
pub fn poc_request(poc: &str) -> Option<(String, String)> {
    if let Some(m) = REQUEST_LINE.captures(poc) {
        return Some((m[1].to_string(), clean_path(&m[2])));
    }
    let address = ADDRESS.find(poc)?;
    let method = match CURL_METHOD.captures(poc) {
        Some(m) => m[1].to_string(),
        None if CURL_BODY.is_match(poc) => "POST".into(),
        None => "GET".into(),
    };
    Some((method, clean_path(address.as_str())))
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
}
