//! Canonical website addresses. Two spellings of the same address share a key,
//! while different ports, paths or schemes are different websites.

use crate::tr;
use anyhow::{anyhow, Result};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteAddress {
    /// Address as stored and opened.
    pub url: String,
    /// Canonical identity: scheme, host, non-default port and path.
    pub key: String,
    /// Short human name derived from the address.
    pub label: String,
}

/// Parse an `http(s)` address typed by the operator.
pub fn parse_site_url(raw: &str) -> Result<SiteAddress> {
    let raw = raw.trim();
    let invalid = || anyhow!(tr!("Alamat website '{}' tidak valid. Awali dengan http:// atau https://.", "Website address '{}' is not valid. Start it with http:// or https://.", raw));
    let mut u = Url::parse(raw).map_err(|_| invalid())?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(invalid());
    }
    let host = u.host_str().ok_or_else(invalid)?.to_string();
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_query(None);
    u.set_fragment(None);

    // `Url` already lowercases scheme and host and drops default ports.
    let port = u.port().map(|p| format!(":{}", p)).unwrap_or_default();
    let path = u.path().trim_end_matches('/').to_string();
    let label = format!("{}{}{}", host, port, path);
    Ok(SiteAddress {
        key: format!("{}://{}", u.scheme(), label),
        url: u.to_string(),
        label,
    })
}

/// Best website address for a scan scope: first URL, else first domain, else
/// first IP. Network ranges alone do not identify a website.
pub fn address_from_scope(scope: &[(String, String)]) -> Option<SiteAddress> {
    let is_url = |v: &str| {
        let v = v.trim().to_ascii_lowercase();
        v.starts_with("http://") || v.starts_with("https://")
    };
    if let Some(a) = scope
        .iter()
        .filter(|(_, v)| is_url(v))
        .find_map(|(_, v)| parse_site_url(v).ok())
    {
        return Some(a);
    }
    let first = |kind: &str| {
        scope
            .iter()
            .find(|(k, v)| k.trim().eq_ignore_ascii_case(kind) && !v.trim().is_empty())
            .map(|(_, v)| v.trim())
    };
    if let Some(d) = first("domain") {
        if let Ok(a) = parse_site_url(&format!("https://{}", d.trim_start_matches("*."))) {
            return Some(a);
        }
    }
    first("ip").and_then(|ip| {
        let host = if ip.contains(':') { format!("[{}]", ip) } else { ip.to_string() };
        parse_site_url(&format!("http://{}", host)).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equivalent_addresses_share_a_key() {
        let k = |s: &str| parse_site_url(s).unwrap().key;
        assert_eq!(k("HTTP://Example.COM:80/"), k("http://example.com"));
        assert_eq!(k(" http://example.com "), k("http://example.com"));
        assert_eq!(k("https://a.id:443/app/?q=1#x"), k("https://a.id/app"));
        assert_ne!(k("https://a.id/app1"), k("https://a.id/app2"));
        assert_ne!(k("http://127.0.0.1:3000"), k("http://127.0.0.1:4350"));
        assert_ne!(k("http://a.id"), k("https://a.id"));
    }

    #[test]
    fn label_names_host_port_and_path() {
        assert_eq!(parse_site_url("https://a.id/").unwrap().label, "a.id");
        assert_eq!(
            parse_site_url("http://127.0.0.1:3000/app/").unwrap().label,
            "127.0.0.1:3000/app"
        );
    }

    #[test]
    fn rejects_non_web_addresses_and_drops_userinfo() {
        assert!(parse_site_url("ftp://a.id").is_err());
        assert!(parse_site_url("a.id").is_err());
        assert!(parse_site_url("").is_err());
        assert!(!parse_site_url("https://u:p@a.id/").unwrap().url.contains("u:p"));
    }

    #[test]
    fn scope_prefers_url_then_domain_then_ip() {
        let p = |k: &str, v: &str| (k.to_string(), v.to_string());
        let a = address_from_scope(&[p("ip", "127.0.0.1"), p("url", "http://127.0.0.1:3000")]).unwrap();
        assert_eq!(a.key, "http://127.0.0.1:3000");
        assert_eq!(address_from_scope(&[p("domain", "*.a.id")]).unwrap().key, "https://a.id");
        assert_eq!(address_from_scope(&[p("domain", "http://b.id/")]).unwrap().key, "http://b.id");
        assert_eq!(address_from_scope(&[p("ip", "10.0.0.5")]).unwrap().key, "http://10.0.0.5");
        assert_eq!(address_from_scope(&[p("ip", "::1")]).unwrap().key, "http://[::1]");
        assert!(address_from_scope(&[p("cidr", "10.0.0.0/8")]).is_none());
        assert!(address_from_scope(&[]).is_none());
    }
}
