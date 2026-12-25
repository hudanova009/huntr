//! Reads the requests out of a PoC, and tells whether one was really sent.

use regex::Regex;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

/// One request of a PoC.
struct Request {
    method: String,
    address: String,
    /// What is written around it, up to the next request.
    text: String,
}

/// Where a request stands in a PoC.
struct Place<'a> {
    from: usize,
    method: Option<&'a str>,
    address: Range<usize>,
    /// Where the text after the address goes on.
    end: usize,
}

fn requests(poc: &str) -> Vec<Request> {
    static METHOD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:-X|--request)[\s=]*([A-Z]+)").unwrap());
    static BODY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s(?:-d|--data\S*|-F|--form)\s").unwrap());

    let poc = &poc.replace("\r\n", "\n").replace("\\\n", " ");
    let mut places = written_requests(poc);
    add_addresses(poc, &mut places);
    let next = places.iter().map(|p| p.from).skip(1).chain([poc.len()]);
    places
        .iter()
        .zip(next)
        .map(|(p, next)| {
            let command = if p.method.is_none() { &poc[p.from..p.address.start] } else { "" };
            let text = format!("{command} {}", &poc[p.end..next.max(p.end)]);
            let method = match (p.method, METHOD.captures(&text)) {
                (Some(method), _) => method.to_string(),
                (None, Some(m)) => m[1].to_string(),
                (None, None) if BODY.is_match(&text) => "POST".into(),
                (None, None) => "GET".into(),
            };
            Request { method, address: poc[p.address.clone()].to_string(), text }
        })
        .collect()
}

/// `GET /path`, in a raw request or in a sentence.
fn written_requests(poc: &str) -> Vec<Place<'_>> {
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(https?://\S+|/\S*)").unwrap());
    LINE.captures_iter(poc)
        .map(|m| {
            let (from, start, mut end) = (m.get(0).unwrap().start(), m.get(2).unwrap().start(), m.get(2).unwrap().end());
            // A payload may hold spaces; then HTTP/1.1 shows where it ends.
            if poc[start..end].contains('?') {
                end += poc[end..].lines().next().and_then(|rest| rest.find(" HTTP/")).unwrap_or(0);
            }
            // What belongs to the sentence is not part of the address.
            let mut address = poc[start..end].trim_end_matches([',', ';', ':', '.']);
            let quote = poc[..from].chars().next_back().filter(|c| "'\"`".contains(*c));
            address = quote.and_then(|q| address.strip_suffix(q)).unwrap_or(address);
            if !address.contains('(') {
                address = address.trim_end_matches(')');
            }
            Place { from, method: Some(m.get(1).unwrap().as_str()), address: start..start + address.len(), end }
        })
        .collect()
}

/// `https://…` in a command or in a step such as "open …".
fn add_addresses<'a>(poc: &'a str, places: &mut Vec<Place<'a>>) {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s'"`<>)\]]+"#).unwrap());
    let written = !places.is_empty();
    for a in ADDRESS.find_iter(poc) {
        let before = &poc[..a.start()];
        let named = before.trim_end().to_lowercase();
        let in_header = ["origin:", "referer:", "location:"].iter().any(|h| named.ends_with(h));
        if in_header || places.iter().any(|p| p.address.contains(&a.start())) {
            continue;
        }
        let from = [before.rfind('\n'), before.rfind(';'), before.rfind("&&").map(|at| at + 1)].into_iter().flatten().max().map_or(0, |at| at + 1);
        // Any other address belongs to the text, unless a command or a new step opens it.
        let host = |address: &str| address.split('/').nth(2).unwrap_or_default().to_string();
        let opens = match places.last() {
            None => true,
            Some(_) if written => before[from..].contains("curl "),
            Some(last) => from >= last.end && host(&poc[last.address.clone()]) == host(a.as_str()),
        };
        if !opens {
            continue;
        }
        // In quotes the address ends with them, whatever the payload holds.
        let quote = before.chars().next_back().filter(|c| "'\"".contains(*c));
        let end = quote.and_then(|q| poc[a.start()..].find([q, '\n'])).map_or(a.end(), |len| a.start() + len);
        let from = if places.is_empty() { 0 } else { from };
        places.push(Place { from, method: None, address: a.start()..end, end });
    }
    places.sort_by_key(|p| p.address.start);
}

/// The requests of a PoC that attack: a login that only opens the way is left out.
fn attack_steps(poc: &str) -> Vec<Request> {
    static LOGIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)/(?:log-?in|sign-?in|masuk|auth|sessions?|token)$").unwrap());
    let is_login = |r: &Request| LOGIN.is_match(&clean_path(&r.address)) && r.address_marks().is_empty() && r.body_marks().is_empty();
    let all = requests(poc);
    if all.iter().all(is_login) { all } else { all.into_iter().filter(|r| !is_login(r)).collect() }
}

impl Request {
    /// The body it sends, as far as the text shows it.
    fn body(&self) -> String {
        static DATA: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"\s(?:-d|--data\S*|-F|--form)\s+(?:'([^']*)'|"((?:[^"\\]|\\.)*)"|(\S+))"#).unwrap());
        static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[A-Za-z-]+: .*$|^\s*HTTP/[\d.]+").unwrap());
        if matches!(self.method.as_str(), "GET" | "HEAD") {
            return String::new();
        }
        let data: Vec<&str> = DATA.captures_iter(&self.text).filter_map(|m| Some(m.get(1).or(m.get(2)).or(m.get(3))?.as_str())).collect();
        if !data.is_empty() {
            return data.join("&");
        }
        let text = HEADER.replace_all(&self.text, "");
        let first_part = text.trim().lines().take_while(|l| !l.trim().is_empty());
        first_part.collect::<Vec<_>>().join("\n")
    }

    fn body_names(&self) -> BTreeSet<String> {
        names_in_body(&self.body())
    }

    /// What makes its address an attack, not a normal value.
    fn address_marks(&self) -> BTreeSet<&'static str> {
        const MARKS: [&str; 19] =
            ["'", "\"", "<", ">", ";", "|", "$", "`", "\\", "{", "}", "(", ")", "..", "//", " union ", " select ", " or ", " and "];
        found_in(&MARKS, &decoded(after_host(&self.address)))
    }

    /// The same for its body. The text around it may hold quotes and apostrophes.
    fn body_marks(&self) -> BTreeSet<&'static str> {
        static QUOTED_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"'[\w .@-]*'|(\w)'(\w)").unwrap());
        found_in(&["'", "<", "$", "|", ".."], &QUOTED_WORD.replace_all(&decoded(&self.body()), "$1$2"))
    }
}

fn found_in(marks: &[&'static str], text: &str) -> BTreeSet<&'static str> {
    let text = text.to_lowercase();
    marks.iter().copied().filter(|m| text.contains(m)).collect()
}

/// `%27` and `+` as what they stand for.
fn decoded(text: &str) -> String {
    let pairs = url::form_urlencoded::parse(text.as_bytes());
    pairs.map(|(name, value)| if value.is_empty() { name.into_owned() } else { format!("{name}={value}") }).collect::<Vec<_>>().join("&")
}

/// The path, query and fragment of an address.
fn after_host(address: &str) -> &str {
    match address.split_once("://") {
        Some((_, rest)) => rest.find(['/', '?', '#']).map_or("", |at| &rest[at..]),
        None => address,
    }
}

fn names_in_query(address: &str) -> BTreeSet<String> {
    let query = address.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .filter_map(|pair| pair.split('=').next())
        .filter(|name| name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
        .map(str::to_lowercase)
        .collect()
}

fn names_in_body(body: &str) -> BTreeSet<String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)(?:^|[&'"])([A-Za-z_][\w.\[\]-]*)=|"([A-Za-z_][\w.-]*)"\s*:"#).unwrap()
    });
    NAME.captures_iter(body).filter_map(|m| Some(m.get(1).or(m.get(2))?.as_str().to_lowercase())).collect()
}

/// The path of an address, the same for every record, payload and spelling:
/// without host and query, numbers as `{n}`, and cut where it climbs out of a folder.
pub fn clean_path(address: &str) -> String {
    let path = after_host(address).split(['?', '#']).next().unwrap_or_default();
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

/// The request with which a PoC attacks first: its method and its path as
/// `clean_path` writes it.
pub fn poc_request(poc: &str) -> Option<(String, String)> {
    attack_steps(poc).into_iter().next().map(|r| (r.method, clean_path(&r.address)))
}

/// The names of the inputs that request sends, in its query and in its body.
pub fn input_names(poc: &str) -> BTreeSet<String> {
    let Some(first) = attack_steps(poc).into_iter().next() else {
        return BTreeSet::new();
    };
    names_in_query(&first.address).into_iter().chain(first.body_names()).collect()
}

/// A request that HAVEN or its browser really made, and that was answered.
#[derive(Debug, Clone)]
pub struct Sent {
    pub status: u16,
    pub method: String,
    pub url: String,
    /// None when it is not known.
    pub body: Option<String>,
}

/// A request that must be made again to say anything about an attack.
pub struct Attack {
    pub method: String,
    pub path: String,
    query: BTreeSet<String>,
    body: BTreeSet<String>,
    address_marks: BTreeSet<&'static str>,
    body_marks: BTreeSet<&'static str>,
}

/// Every attacking request of a PoC. Empty when it names no address.
pub fn attacks(poc: &str) -> Vec<Attack> {
    attack_steps(poc)
        .iter()
        .map(|r| Attack {
            method: r.method.clone(),
            path: clean_path(&r.address),
            query: names_in_query(&r.address),
            body: r.body_names(),
            address_marks: r.address_marks(),
            body_marks: r.body_marks(),
        })
        .collect()
}

impl Attack {
    /// Whether this request was that attack or a variant of it: the same place and
    /// inputs, and something of what sets the attack apart from a normal value.
    pub fn is_sent_by(&self, sent: &Sent) -> bool {
        let same_place = self.method == sent.method.to_uppercase() && self.path == clean_path(&sent.url);
        let has_marks = |marks: &BTreeSet<&'static str>, text: &str| {
            let wanted: Vec<_> = marks.iter().copied().collect();
            wanted.is_empty() || !found_in(&wanted, &decoded(text)).is_empty()
        };
        same_place
            && self.query.is_subset(&names_in_query(&sent.url))
            && has_marks(&self.address_marks, after_host(&sent.url))
            && match &sent.body {
                Some(body) => (self.body.is_empty() || !self.body.is_disjoint(&names_in_body(body))) && has_marks(&self.body_marks, body),
                None => self.body_marks.is_empty(),
            }
    }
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
            // A login before the attack is not the attack, unless it carries one.
            ("1. Login sebagai staf (POST /login)\n2. Buka GET /api/admin/users\n3. Daftar pengguna tampil", "GET", "/api/admin/users"),
            ("POST /login {\"username\":\"staf\",\"password\":\"x\"}\nDELETE /api/reports/7", "DELETE", "/api/reports/{n}"),
            ("curl -c c.txt -d 'u=staf' http://a.id/login && curl -b c.txt http://a.id/api/users", "GET", "/api/users"),
            ("POST /login user=admin' OR 1=1--&pass=x\nGET /dashboard shows the admin", "POST", "/login"),
            ("curl -H 'Origin: http://evil.id' http://a.id/api/me", "GET", "/api/me"),
        ] {
            assert_eq!(poc_request(poc), Some((method.to_string(), path.to_string())), "{poc}");
        }
        for poc in ["", "Log in as admin and press approve", "Content-Type: text/html", "please get /etc"] {
            assert_eq!(poc_request(poc), None, "{poc}");
        }
    }

    #[test]
    fn input_names_come_from_the_query_and_the_body() {
        let names = |poc: &str| input_names(poc).into_iter().collect::<Vec<_>>().join(",");
        assert_eq!(names("GET /search?Q=' OR 1=1&page=2 HTTP/1.1\nCookie: sid=1"), "page,q");
        assert_eq!(names("GET /search?q=1&page=2 HTTP/1.1"), "page,q");
        assert_eq!(names("POST /login HTTP/1.1\nHost: a\nCookie: sid=1\n\nuser=admin' OR 1=1--&pass=x"), "pass,user");
        assert_eq!(names("Send POST /api/users/15/role with {\"role\": \"admin\"}"), "role");
        assert_eq!(names("curl http://a.id/login -d 'user=x'"), "user");
        assert_eq!(names("press approve"), "");
    }

    /// The way a PoC is written must not add to what has to be sent.
    #[test]
    fn a_normal_request_repeats_a_plain_poc() {
        let sent = |method: &str, url: &str, body: &str| Sent { status: 200, method: method.into(), url: format!("http://a.id{url}"), body: Some(body.into()) };
        for (poc, method, url, body) in [
            ("Send `GET /api/users/7`, as staff.", "GET", "/api/users/8", ""),
            ("(see GET /api/users/7)", "GET", "/api/users/8", ""),
            ("POST /api/x with `role=admin`", "POST", "/api/x", "role=admin"),
            ("POST /login with username='admin' and password='admin'", "POST", "/login", "{\"username\":\"admin\",\"password\":\"admin\"}"),
            ("POST /api/x\n{\"id\": 1}\n\nResponse: 200 <html>it's $5</html>", "POST", "/api/x", "{\"id\":1}"),
            ("curl 'http://a.id/fetch?url=http%3A%2F%2F169.254.169.254%2F'", "GET", "/fetch?url=http://169.254.169.254/", ""),
        ] {
            let steps = attacks(poc);
            assert_eq!(steps.len(), 1, "{poc}");
            assert!(steps[0].is_sent_by(&sent(method, url, body)), "{poc}");
        }
    }

    #[test]
    fn a_variant_of_the_payload_counts_and_a_normal_value_does_not() {
        let at = |url: &str, body: Option<&str>| Sent { status: 200, method: if body.is_some() { "POST" } else { "GET" }.into(), url: format!("http://a.id{url}"), body: body.map(Into::into) };
        for (poc, attack, normal) in [
            ("GET /laporan?id=1 UNION SELECT 1 HTTP/1.1", at("/laporan?id=2+union+select+2", None), at("/laporan?id=1", None)),
            ("curl \"http://a.id/search?q=' OR 1=1\"", at("/search?q=%27--", None), at("/search?q=red%20shoes", None)),
            ("GET /files/..%2f..%2fetc/passwd", at("/files/..%2F..%2Fetc%2Fpasswd", None), at("/files/a.txt", None)),
            ("POST /login {\"user\":{\"$ne\":null}}", at("/login", Some("{\"user\":{\"$gt\":\"\"}}")), at("/login", Some("{\"user\":\"a\"}"))),
        ] {
            let step = &attacks(poc)[0];
            assert!(step.is_sent_by(&attack), "{poc}");
            assert!(!step.is_sent_by(&normal), "{poc}");
        }
        let login = &attacks("POST /login\n\nuser=admin'--")[0];
        let unknown = Sent { body: None, ..at("/login", Some("")) };
        assert!(!login.is_sent_by(&unknown), "a browser that does not say what it sent");
    }

    #[test]
    fn every_step_after_the_login_counts() {
        let steps = |poc: &str| attacks(poc).iter().map(|a| format!("{} {}", a.method, a.path)).collect::<Vec<_>>();
        assert_eq!(steps("curl -X POST http://a.id/login -d 'u=staf'\ncurl http://a.id/admin && curl -X DELETE \\\n  http://a.id/api/x/7"), ["GET /admin", "DELETE /api/x/{n}"]);
        assert_eq!(steps("1. Open http://a.id/login\n2. Open http://a.id/admin/users"), ["GET /admin/users"]);
        assert_eq!(steps("POST /fetch\n\nurl=http://169.254.169.254/latest"), ["POST /fetch"], "an address inside the body");
        assert_eq!(steps("Open http://a.id/go?next=http://evil.id\nYou land on http://evil.id/"), ["GET /go"]);
        assert_eq!(steps("POST /login"), ["POST /login"]);
        assert!(steps("press approve").is_empty());
    }
}
