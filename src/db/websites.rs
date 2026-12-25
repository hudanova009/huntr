//! Websites are the owners of scans, code sources and test accounts.

use super::{map_task, Database, LocalCodeTarget, SshTargetRecord, TaskCredentialRecord, TaskRecord, TASK_COLS};
use crate::website::{address_from_scope, parse_site_url};
use crate::tr;
use anyhow::{anyhow, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Clone, Serialize)]
pub struct WebsiteRecord {
    pub id: i64,
    pub name: String,
    /// Empty only for websites migrated from old scans that had no address.
    pub url: String,
    pub extra_scope: Vec<String>,
    pub has_screenshot: bool,
    pub screenshot_at: Option<String>,
    /// As reported by the browser; explained to the user when read.
    pub screenshot_error: String,
    pub created_at: String,
    pub updated_at: String,
}

/// What the owner can choose in the settings.
const SCAN_LIMITS: std::ops::RangeInclusive<usize> = 1..=4;

const WEBSITE_COLS: &str =
    "id, name, url, extra_scope, screenshot IS NOT NULL, screenshot_at, screenshot_error, created_at, updated_at";

fn map_website(r: &Row<'_>) -> rusqlite::Result<WebsiteRecord> {
    Ok(WebsiteRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        url: r.get(2)?,
        extra_scope: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
        has_screenshot: r.get(4)?,
        screenshot_at: r.get(5)?,
        screenshot_error: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn clean_extra_scope(extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in extra.iter().map(|v| v.trim()).filter(|v| !v.is_empty()) {
        if !out.iter().any(|o| o == v) {
            out.push(v.to_string());
        }
    }
    out
}

fn scope_kind(value: &str) -> &'static str {
    let v = value.to_ascii_lowercase();
    if v.starts_with("http://") || v.starts_with("https://") {
        "url"
    } else if v.parse::<ipnet::IpNet>().is_ok() {
        "cidr"
    } else if v.parse::<std::net::IpAddr>().is_ok() {
        "ip"
    } else {
        "domain"
    }
}

pub(super) struct NewScan<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub goal: &'a str,
    pub scan_type: &'a str,
    pub target_gate: bool,
    pub turbo_mode: bool,
    pub llm_rotate: bool,
}

/// Insert a scan with its root graph node and scope.
fn insert_scan(conn: &Connection, website_id: i64, s: &NewScan<'_>, scope: &[(String, String)]) -> Result<i64> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO explorations(title, description, goal, status, target_gate, turbo_mode, llm_rotate, website_id, scan_type, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'open', ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            s.title,
            s.description,
            s.goal,
            s.target_gate as i32,
            s.turbo_mode as i32,
            s.llm_rotate as i32,
            website_id,
            s.scan_type,
            now
        ],
    )?;
    let id = conn.last_insert_rowid();
    // Seed the `begin` root node of the exploration graph
    conn.execute(
        "INSERT INTO exploration_nodes(exploration_id, kind, payload, priority, state, origin, created_at, updated_at)
         VALUES (?1, 'begin', ?2, 0, 'open', 'system', ?3, ?3)",
        params![id, json!({"title": s.title, "goal": s.goal}).to_string(), now],
    )?;
    for (kind, value) in scope {
        let v = value.trim();
        if v.is_empty() {
            continue;
        }
        let _ = conn.execute(
            "INSERT OR IGNORE INTO task_scope(exploration_id, kind, value, approved, created_at)
             VALUES (?1, ?2, ?3, 1, ?4)",
            params![id, kind.trim().to_ascii_lowercase(), v, now],
        );
    }
    Ok(id)
}

fn insert_website(conn: &Connection, name: &str, url: &str, key: &str, extra: &[String]) -> Result<i64> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO websites(name, url, url_key, extra_scope, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![name, url, key, serde_json::to_string(extra)?, now],
    )?;
    Ok(conn.last_insert_rowid())
}

fn website_id_by_key(conn: &Connection, key: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM websites WHERE url_key=?1", params![key], |r| r.get(0))
        .optional()?)
}

impl Database {
    pub fn create_website(&self, name: &str, url: &str, extra_scope: &[String]) -> Result<WebsiteRecord> {
        let addr = parse_site_url(url)?;
        let name = if name.trim().is_empty() { addr.label.as_str() } else { name.trim() };
        let id = {
            let conn = self.conn.lock().unwrap();
            if website_id_by_key(&conn, &addr.key)?.is_some() {
                return Err(anyhow!(tr!("Alamat {} sudah terdaftar.", "Address {} is already registered.", addr.url)));
            }
            insert_website(&conn, name, &addr.url, &addr.key, &clean_extra_scope(extra_scope))?
        };
        self.get_website(id)?
            .ok_or_else(|| anyhow!("website hilang setelah disimpan"))
    }

    pub fn update_website(&self, id: i64, name: &str, url: &str, extra_scope: &[String]) -> Result<WebsiteRecord> {
        let addr = parse_site_url(url)?;
        let name = if name.trim().is_empty() { addr.label.as_str() } else { name.trim() };
        {
            let conn = self.conn.lock().unwrap();
            if website_id_by_key(&conn, &addr.key)?.is_some_and(|other| other != id) {
                return Err(anyhow!(tr!("Alamat {} sudah terdaftar.", "Address {} is already registered.", addr.url)));
            }
            conn.execute(
                // A picture of the old address must not stand for the new one.
                "UPDATE websites SET
                     screenshot=CASE WHEN url=?2 THEN screenshot END,
                     screenshot_at=CASE WHEN url=?2 THEN screenshot_at END,
                     screenshot_error=CASE WHEN url=?2 THEN screenshot_error ELSE '' END,
                     name=?1, url=?2, url_key=?3, extra_scope=?4, updated_at=?5
                 WHERE id=?6",
                params![
                    name,
                    addr.url,
                    addr.key,
                    serde_json::to_string(&clean_extra_scope(extra_scope))?,
                    Utc::now().to_rfc3339(),
                    id
                ],
            )?;
        }
        self.get_website(id)?
            .ok_or_else(|| anyhow!(tr!("Website #{} tidak ditemukan.", "Website #{} not found.", id)))
    }

    pub fn get_website(&self, id: i64) -> Result<Option<WebsiteRecord>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                &format!("SELECT {} FROM websites WHERE id=?1", WEBSITE_COLS),
                params![id],
                map_website,
            )
            .optional()?)
    }

    pub fn get_website_screenshot(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row("SELECT screenshot FROM websites WHERE id=?1", params![id], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// False when the website is gone or no longer at `url`.
    pub fn save_website_screenshot(&self, id: i64, url: &str, png: &[u8]) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE websites SET screenshot=?3, screenshot_at=?4, screenshot_error='' WHERE id=?1 AND url=?2",
            params![id, url, png, Utc::now().to_rfc3339()],
        )? > 0)
    }

    /// Keeps the previous picture. False when the website is gone or no longer at `url`.
    pub fn save_website_screenshot_error(&self, id: i64, url: &str, raw: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE websites SET screenshot_error=?3 WHERE id=?1 AND url=?2",
            params![id, url, raw],
        )? > 0)
    }

    pub fn find_website_by_url(&self, url: &str) -> Result<Option<WebsiteRecord>> {
        let key = parse_site_url(url)?.key;
        let id = {
            let conn = self.conn.lock().unwrap();
            website_id_by_key(&conn, &key)?
        };
        match id {
            Some(id) => self.get_website(id),
            None => Ok(None),
        }
    }

    /// Newest first.
    pub fn list_websites(&self) -> Result<Vec<WebsiteRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM websites ORDER BY id DESC", WEBSITE_COLS))?;
        let rows = stmt
            .query_map([], map_website)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Deletes the website with its scans, findings and configuration. Project
    /// files on disk are never touched.
    pub fn delete_website(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM websites WHERE id=?1", params![id])? > 0)
    }

    pub fn website_id_of_task(&self, task_id: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT website_id FROM explorations WHERE id=?1",
            params![task_id],
            |r| r.get::<_, Option<i64>>(0),
        )
        .optional()?
        .flatten()
        .ok_or_else(|| anyhow!(tr!("Scan #{} tidak ditemukan.", "Scan #{} not found.", task_id)))
    }

    /// Newest first.
    pub fn list_website_scans(&self, website_id: i64) -> Result<Vec<TaskRecord>> {
        Ok(self
            .list_tasks()?
            .into_iter()
            .filter(|t| t.website_id == website_id)
            .collect())
    }

    /// The scans that search or verify now, newest first.
    pub fn active_scans(&self) -> Result<Vec<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {TASK_COLS} FROM explorations
             WHERE status='running' OR (status='achieved' AND verification_status IN ('pending','running'))
             ORDER BY id DESC"
        ))?;
        let scans = stmt.query_map([], map_task)?.collect::<rusqlite::Result<_>>()?;
        Ok(scans)
    }

    /// How many scans may be active at the same time.
    pub fn scan_limit(&self) -> usize {
        let saved = self.get_setting("max_active_scans").ok().flatten();
        saved.and_then(|v| v.parse().ok()).filter(|n| SCAN_LIMITS.contains(n)).unwrap_or(2)
    }

    pub fn set_scan_limit(&self, limit: usize) -> Result<()> {
        if !SCAN_LIMITS.contains(&limit) {
            return Err(anyhow!(tr!(
                "Jumlah scan bersamaan harus {} sampai {}.",
                "The number of scans at the same time must be {} to {}.",
                SCAN_LIMITS.start(),
                SCAN_LIMITS.end()
            )));
        }
        self.set_setting("max_active_scans", &limit.to_string())
    }

    /// The finished scan this one is compared with: the last one before it of the
    /// same website and kind.
    pub fn comparison_base(&self, scan_id: i64) -> Result<Option<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                &format!(
                    "SELECT {TASK_COLS} FROM explorations WHERE id<?1 AND status='achieved' AND verification_status IN ('done','skipped')
                     AND website_id=(SELECT website_id FROM explorations WHERE id=?1)
                     AND scan_type=(SELECT scan_type FROM explorations WHERE id=?1)
                     ORDER BY id DESC LIMIT 1"
                ),
                params![scan_id],
                map_task,
            )
            .optional()?)
    }

    /// The scan whose fixes can be confirmed: the last one that was started.
    pub fn newest_scan(&self, website_id: i64) -> Result<Option<i64>> {
        let scans = self.list_website_scans(website_id)?;
        Ok(scans.iter().find(|t| t.status != "open").or(scans.first()).map(|t| t.id))
    }

    /// Whether the website was scanned again after this scan.
    pub fn has_newer_scan(&self, scan_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM explorations WHERE id>?1 AND status<>'open'
                AND website_id=(SELECT website_id FROM explorations WHERE id=?1))",
            params![scan_id],
            |r| r.get(0),
        )?)
    }

    /// Start a new scan of a website; its scope is the address plus the extra scope.
    #[allow(clippy::too_many_arguments)]
    pub fn create_website_scan(
        &self,
        website_id: i64,
        title: &str,
        description: &str,
        goal: &str,
        scan_type: &str,
        target_gate: bool,
        turbo_mode: bool,
        llm_rotate: bool,
    ) -> Result<TaskRecord> {
        let site = self
            .get_website(website_id)?
            .ok_or_else(|| anyhow!(tr!("Website #{} tidak ditemukan.", "Website #{} not found.", website_id)))?;
        if site.url.is_empty() {
            return Err(anyhow!(tr!("Isi alamat website '{}' sebelum memulai scan.", "Enter the address of website '{}' before starting a scan.", site.name)));
        }
        let scope: Vec<(String, String)> = std::iter::once(&site.url)
            .chain(site.extra_scope.iter())
            .map(|v| (scope_kind(v).to_string(), v.clone()))
            .collect();
        let new = NewScan { title, description, goal, scan_type, target_gate, turbo_mode, llm_rotate };
        let id = {
            let mut conn = self.conn.lock().unwrap();
            let tx = conn.transaction()?;
            let id = insert_scan(&tx, website_id, &new, &scope)?;
            tx.commit()?;
            id
        };
        self.get_task(id)?
            .ok_or_else(|| anyhow!("newly created task disappeared"))
    }

    /// Create a scan from a bare scope (CLI and older API), finding or creating
    /// the website it belongs to.
    pub(super) fn create_scan_from_scope(&self, new: &NewScan<'_>, scope: &[(String, String)]) -> Result<TaskRecord> {
        let addr = address_from_scope(scope)
            .ok_or_else(|| anyhow!(tr!("Scan butuh alamat website (http://…, domain, atau IP).", "A scan needs a website address (http://…, a domain or an IP).")))?;
        let id = {
            let mut conn = self.conn.lock().unwrap();
            let tx = conn.transaction()?;
            let website_id = match website_id_by_key(&tx, &addr.key)? {
                Some(id) => id,
                None => insert_website(&tx, &addr.label, &addr.url, &addr.key, &[])?,
            };
            let id = insert_scan(&tx, website_id, new, scope)?;
            tx.commit()?;
            id
        };
        self.get_task(id)?
            .ok_or_else(|| anyhow!("newly created task disappeared"))
    }

    /// A test account, only if it belongs to the website being scanned. Keeps a
    /// wrong id from sending one website's password to another.
    pub fn credential_for_task(&self, task_id: i64, credential_id: i64) -> Result<Option<TaskCredentialRecord>> {
        let website_id = self.website_id_of_task(task_id)?;
        Ok(self
            .get_credential(credential_id)?
            .filter(|c| c.website_id == website_id))
    }

    /// Test accounts available to a scan.
    pub fn list_credentials_for_task(&self, task_id: i64) -> Result<Vec<TaskCredentialRecord>> {
        self.list_website_credentials(self.website_id_of_task(task_id)?)
    }

    // -------------------------------------------------------------------------
    // Task Credentials Vault (AES-256-GCM Encrypted)
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn add_website_credential(
        &self,
        website_id: i64,
        role_label: &str,
        username: &str,
        password: &str,
        login_url: &str,
        auth_header: &str,
        cookies: &str,
        notes: &str,
    ) -> Result<TaskCredentialRecord> {
        let now = Utc::now().to_rfc3339();
        let enc_pass = self.secrets.seal("task_credentials.password", password)?;
        let enc_hdr = self.secrets.seal("task_credentials.auth_header", auth_header)?;
        let enc_ck = self.secrets.seal("task_credentials.cookies", cookies)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO website_credentials(website_id, role_label, username, password, login_url, auth_header, cookies, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                website_id,
                role_label.trim(),
                username.trim(),
                enc_pass,
                login_url.trim(),
                enc_hdr,
                enc_ck,
                notes.trim(),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_credential(id)?
            .ok_or_else(|| anyhow!("credential missing after insert"))
    }

    pub fn update_credential_session(
        &self,
        id: i64,
        auth_header: Option<&str>,
        cookies: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        if let Some(h) = auth_header {
            let enc = self.secrets.seal("task_credentials.auth_header", h)?;
            conn.execute(
                "UPDATE website_credentials SET auth_header=?1, updated_at=?2 WHERE id=?3",
                params![enc, now, id],
            )?;
        }
        if let Some(c) = cookies {
            let enc = self.secrets.seal("task_credentials.cookies", c)?;
            conn.execute(
                "UPDATE website_credentials SET cookies=?1, updated_at=?2 WHERE id=?3",
                params![enc, now, id],
            )?;
        }
        Ok(())
    }

    pub fn get_credential(&self, id: i64) -> Result<Option<TaskCredentialRecord>> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT id, website_id, role_label, username, password, login_url, auth_header, cookies, notes, updated_at
                 FROM website_credentials WHERE id=?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, website_id, role_label, username, enc_p, login_url, enc_h, enc_c, notes, updated_at)) = row else {
            return Ok(None);
        };
        let password = self.secrets.open("task_credentials.password", &enc_p)?;
        let auth_header = self.secrets.open("task_credentials.auth_header", &enc_h)?;
        let cookies = self.secrets.open("task_credentials.cookies", &enc_c)?;
        Ok(Some(TaskCredentialRecord {
            id,
            website_id,
            role_label,
            username,
            has_password: !password.is_empty(),
            password,
            login_url,
            has_auth_header: !auth_header.is_empty(),
            auth_header,
            has_cookies: !cookies.is_empty(),
            cookies,
            notes,
            updated_at,
        }))
    }

    pub fn list_website_credentials(&self, website_id: i64) -> Result<Vec<TaskCredentialRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, website_id, role_label, username, password, login_url, auth_header, cookies, notes, updated_at
             FROM website_credentials WHERE website_id=?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![website_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, website_id, role_label, username, enc_p, login_url, enc_h, enc_c, notes, updated_at) in rows {
            let password = self.secrets.open("task_credentials.password", &enc_p)?;
            let auth_header = self.secrets.open("task_credentials.auth_header", &enc_h)?;
            let cookies = self.secrets.open("task_credentials.cookies", &enc_c)?;
            out.push(TaskCredentialRecord {
                id,
                website_id,
                role_label,
                username,
                has_password: !password.is_empty(),
                password,
                login_url,
                has_auth_header: !auth_header.is_empty(),
                auth_header,
                has_cookies: !cookies.is_empty(),
                cookies,
                notes,
                updated_at,
            });
        }
        Ok(out)
    }

    pub fn delete_credential(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM website_credentials WHERE id=?1", params![id])?;
        Ok(deleted > 0)
    }

    // -------------------------------------------------------------------------
    // Remote Dev Server SSH Targets (AES-256-GCM Encrypted)
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    /// The stored secret when it belongs to exactly this login; empty when none is
    /// stored. A secret is never reused for another server or user.
    pub fn saved_ssh_secret(
        &self,
        website_id: i64,
        host: &str,
        port: i32,
        username: &str,
        auth_type: &str,
    ) -> Result<String> {
        match self.get_website_ssh(website_id)?.filter(|s| s.has_secret) {
            None => Ok(String::new()),
            Some(s) if (s.host.as_str(), s.port, s.username.as_str(), s.auth_type.as_str())
                == (host.trim(), port, username.trim(), auth_type) =>
            {
                Ok(s.secret)
            }
            Some(_) => Err(anyhow!(tr!("Isi ulang sandi atau kunci SSH karena data servernya berubah.", "Enter the SSH password or key again because the server details changed."))),
        }
    }

    pub fn upsert_website_ssh(
        &self,
        website_id: i64,
        host: &str,
        port: i32,
        username: &str,
        auth_type: &str,
        secret: &str,
        app_root_path: &str,
        auto_git_branch: bool,
    ) -> Result<SshTargetRecord> {
        let now = Utc::now().to_rfc3339();
        if secret.is_empty() {
            self.saved_ssh_secret(website_id, host, port, username, auth_type)?;
        }
        let enc_secret = self.secrets.seal("task_ssh_targets.secret", secret)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO website_ssh_targets(website_id, host, port, username, auth_type, secret, app_root_path, auto_git_branch, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(website_id) DO UPDATE SET
               host=excluded.host,
               port=excluded.port,
               username=excluded.username,
               auth_type=excluded.auth_type,
               secret=CASE WHEN excluded.secret <> '' THEN excluded.secret ELSE website_ssh_targets.secret END,
               app_root_path=excluded.app_root_path,
               auto_git_branch=excluded.auto_git_branch,
               updated_at=excluded.updated_at",
            params![
                website_id,
                host.trim(),
                port,
                username.trim(),
                auth_type,
                enc_secret,
                app_root_path.trim(),
                auto_git_branch as i32,
                now
            ],
        )?;
        drop(conn);
        self.get_website_ssh(website_id)?
            .ok_or_else(|| anyhow!("ssh target missing after upsert"))
    }

    pub fn get_website_ssh(&self, website_id: i64) -> Result<Option<SshTargetRecord>> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT website_id, host, port, username, auth_type, secret, app_root_path, auto_git_branch, updated_at
                 FROM website_ssh_targets WHERE website_id=?1",
                params![website_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i32>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i32>(7)? != 0,
                        r.get::<_, String>(8)?,
                    ))
                },
            )
            .optional()?;
        let Some((website_id, host, port, username, auth_type, enc_secret, app_root_path, auto_git_branch, updated_at)) = row else {
            return Ok(None);
        };
        let secret = self.secrets.open("task_ssh_targets.secret", &enc_secret)?;
        Ok(Some(SshTargetRecord {
            website_id,
            host,
            port,
            username,
            auth_type,
            has_secret: !secret.is_empty(),
            secret,
            app_root_path,
            auto_git_branch,
            updated_at,
        }))
    }

    pub fn delete_website_ssh(&self, website_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute(
            "DELETE FROM website_ssh_targets WHERE website_id=?1",
            params![website_id],
        )?;
        Ok(deleted > 0)
    }

    pub fn upsert_website_local_code(
        &self,
        website_id: i64,
        app_root_path: &str,
        auto_git_branch: bool,
    ) -> Result<LocalCodeTarget> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO website_local_code(website_id, app_root_path, auto_git_branch, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(website_id) DO UPDATE SET
               app_root_path=excluded.app_root_path,
               auto_git_branch=excluded.auto_git_branch",
            params![website_id, app_root_path.trim(), auto_git_branch as i32, now],
        )?;
        drop(conn);
        self.get_website_local_code(website_id)?
            .ok_or_else(|| anyhow!("local code target missing after upsert"))
    }

    pub fn get_website_local_code(&self, website_id: i64) -> Result<Option<LocalCodeTarget>> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT website_id, app_root_path, auto_git_branch, created_at
                 FROM website_local_code WHERE website_id=?1",
                params![website_id],
                |r| {
                    Ok(LocalCodeTarget {
                        website_id: r.get(0)?,
                        app_root_path: r.get(1)?,
                        auto_git_branch: r.get::<_, i32>(2)? != 0,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn delete_website_local_code(&self, website_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute(
            "DELETE FROM website_local_code WHERE website_id=?1",
            params![website_id],
        )?;
        Ok(deleted > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::remediation::resolve_code_source;
    use crate::crypto::SecretBox;

    fn db() -> Database {
        Database::open_in_memory(SecretBox::from_bytes([4u8; 32])).unwrap()
    }

    fn scan(db: &Database, website_id: i64) -> TaskRecord {
        db.create_website_scan(website_id, "Scan", "", "g", "web-owasp", true, false, false)
            .unwrap()
    }

    fn finding(db: &Database, scan_id: i64, name: &str) {
        db.create_finding(scan_id, None, name, "sqli", "High", "high", "executed-live", "s", "p", "", "")
            .unwrap();
    }

    #[test]
    fn rescans_share_website_config_and_survive_scan_deletion() {
        let db = db();
        let site = db.create_website("SP-Lapor", "http://127.0.0.1:3000", &[]).unwrap();
        db.upsert_website_local_code(site.id, "D:/app", false).unwrap();
        db.add_website_credential(site.id, "Admin", "a", "rahasia", "", "", "", "").unwrap();
        let a = scan(&db, site.id);
        let b = scan(&db, site.id);
        assert_eq!(a.website_id, site.id);
        assert_eq!(a.scan_type, "web-owasp");
        let ids: Vec<i64> = db.list_website_scans(site.id).unwrap().iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![b.id, a.id]);

        db.delete_task(a.id).unwrap();
        assert_eq!(resolve_code_source(&db, b.id).unwrap().root_label(), "D:/app");
        assert_eq!(db.list_website_credentials(site.id).unwrap()[0].password, "rahasia");
    }

    #[test]
    fn findings_never_cross_websites() {
        let db = db();
        let a = db.create_website("A", "http://a.id", &[]).unwrap();
        let b = db.create_website("B", "http://b.id", &[]).unwrap();
        let (sa, sb) = (scan(&db, a.id), scan(&db, b.id));
        finding(&db, sa.id, "milik A");
        finding(&db, sb.id, "milik B");
        let names: Vec<String> = db.list_findings(Some(sa.id)).unwrap().into_iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["milik A"]);
        assert_eq!(db.list_website_scans(a.id).unwrap().len(), 1);
    }

    #[test]
    fn duplicate_address_is_refused() {
        let db = db();
        let a = db.create_website("A", "http://a.id", &[]).unwrap();
        let e = db.create_website("B", "HTTP://A.id:80/", &[]).unwrap_err();
        assert!(e.to_string().contains("sudah terdaftar"));
        assert_eq!(db.find_website_by_url("HTTP://A.id:80/").unwrap().unwrap().id, a.id);

        let b = db.create_website("B", "http://b.id", &[]).unwrap();
        assert!(db.update_website(b.id, "B", "http://a.id/", &[]).is_err());
        assert_eq!(db.update_website(b.id, "B2", "http://b.id", &[]).unwrap().name, "B2");
    }

    #[test]
    fn task_created_from_scope_reuses_the_website() {
        let db = db();
        let scope = [("url".to_string(), "http://127.0.0.1:3000/".to_string())];
        let a = db.create_task("Satu", "", "g", &scope, true, false, false).unwrap();
        let b = db.create_task("Dua", "", "g", &scope, true, false, false).unwrap();
        assert_eq!(a.website_id, b.website_id);
        assert_eq!(db.get_website(a.website_id).unwrap().unwrap().name, "127.0.0.1:3000");
        let e = db.create_task("Tiga", "", "g", &[], true, false, false).unwrap_err();
        assert!(e.to_string().contains("alamat"));
        assert_eq!(db.list_tasks().unwrap().len(), 2);
    }

    #[test]
    fn website_scan_scope_is_url_plus_extra() {
        let db = db();
        let site = db
            .create_website("A", "https://a.id/app", &["https://api.a.id".into(), " ".into(), "cdn.a.id".into()])
            .unwrap();
        assert_eq!(site.extra_scope, vec!["https://api.a.id", "cdn.a.id"]);
        let s = scan(&db, site.id);
        let rules: Vec<(String, String)> = db
            .list_task_scope(s.id)
            .unwrap()
            .into_iter()
            .map(|r| (r.kind, r.value))
            .collect();
        assert_eq!(
            rules,
            vec![
                ("url".to_string(), "https://a.id/app".to_string()),
                ("url".to_string(), "https://api.a.id".to_string()),
                ("domain".to_string(), "cdn.a.id".to_string()),
            ]
        );
    }

    #[test]
    fn website_without_address_cannot_be_scanned_until_filled_in() {
        let db = db();
        let site = db.create_website("Lama", "http://sementara.id", &[]).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute("UPDATE websites SET url='', url_key='legacy:4' WHERE id=?1", params![site.id])
            .unwrap();
        let e = db
            .create_website_scan(site.id, "S", "", "g", "custom", true, false, false)
            .unwrap_err();
        assert!(e.to_string().contains("alamat"));
        db.update_website(site.id, "Lama", "http://baru.id", &[]).unwrap();
        scan(&db, site.id);
    }

    #[test]
    fn deleting_website_removes_its_scans_and_config() {
        let db = db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap();
        db.upsert_website_ssh(site.id, "h", 22, "u", "password", "s", "/srv", true).unwrap();
        db.add_website_credential(site.id, "Admin", "a", "p", "", "", "", "").unwrap();
        let s = scan(&db, site.id);
        assert!(db.delete_website(site.id).unwrap());
        assert!(db.get_task(s.id).unwrap().is_none());
        assert!(db.get_website_ssh(site.id).unwrap().is_none());
        assert!(db.list_website_credentials(site.id).unwrap().is_empty());
        assert!(!db.delete_website(site.id).unwrap());
    }

    #[test]
    fn scans_cannot_use_accounts_of_another_website() {
        let db = db();
        let a = db.create_website("A", "http://a.id", &[]).unwrap();
        let b = db.create_website("B", "http://b.id", &[]).unwrap();
        let s = scan(&db, a.id);
        let own = db.add_website_credential(a.id, "Admin", "a", "p", "", "", "", "").unwrap();
        let foreign = db.add_website_credential(b.id, "Admin", "b", "p", "", "", "", "").unwrap();
        assert_eq!(db.credential_for_task(s.id, own.id).unwrap().unwrap().username, "a");
        assert!(db.credential_for_task(s.id, foreign.id).unwrap().is_none());
    }

    #[test]
    fn local_code_crud() {
        let db = db();
        let site = db.create_website("A", "http://a.id", &[]).unwrap();
        assert!(db.get_website_local_code(site.id).unwrap().is_none());
        let rec = db.upsert_website_local_code(site.id, "D:/PROJECT/app", true).unwrap();
        assert_eq!(rec.app_root_path, "D:/PROJECT/app");
        assert!(rec.auto_git_branch);
        assert!(db.delete_website_local_code(site.id).unwrap());
        assert!(db.get_website_local_code(site.id).unwrap().is_none());
    }

    #[test]
    fn limit_defaults_to_two_and_stays_in_range() {
        let db = db();
        assert_eq!(db.scan_limit(), 2);
        for broken in ["abc", "9", "0", ""] {
            db.set_setting("max_active_scans", broken).unwrap();
            assert_eq!(db.scan_limit(), 2, "{broken:?}");
        }
        for wrong in [0, 5] {
            assert!(db.set_scan_limit(wrong).is_err(), "{wrong}");
        }
        for right in [1, 4, 3] {
            db.set_scan_limit(right).unwrap();
            assert_eq!(db.scan_limit(), right);
        }
    }
}
