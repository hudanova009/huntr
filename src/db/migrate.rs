//! Versioned schema migrations (`PRAGMA user_version`). Each upgrade runs in one
//! transaction after a one-time copy of the database file, so a failure leaves
//! the operator's data exactly as it was.

use crate::website::address_from_scope;
use crate::tr;
use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, OpenFlags};
use std::path::{Path, PathBuf};

pub(crate) const SCHEMA_VERSION: i64 = 2;

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

pub(crate) fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
        params![name],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM pragma_table_info(?1) WHERE name=?2",
        params![table, column],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn open_existing(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .with_context(|| format!("gagal membuka database {}", path.display()))
}

fn is_outdated(conn: &Connection) -> Result<bool> {
    Ok(user_version(conn)? < SCHEMA_VERSION && table_exists(conn, "explorations")?)
}

/// Whether opening this database would migrate it.
pub(crate) fn needs_migration(path: &Path) -> Result<bool> {
    Ok(path.exists() && is_outdated(&open_existing(path)?)?)
}

/// Copy an existing pre-migration database next to the original. Returns the
/// copy's path, or `None` when there is nothing to migrate.
pub(crate) fn backup_before_migration(path: &Path) -> Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = open_existing(path)?;
    if !is_outdated(&conn)? {
        return Ok(None);
    }
    let sibling = |suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut backup = sibling(&format!(".sebelum-v{}.bak", SCHEMA_VERSION));
    if backup.exists() {
        // Left by an attempt that did not finish; newer work is not in it.
        let time = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
        backup = sibling(&format!(".sebelum-v{}.{}.bak", SCHEMA_VERSION, time));
    }
    // Write under a temporary name so an interrupted copy never passes as a backup.
    let partial = sibling(".salinan-sementara");
    if partial.exists() {
        std::fs::remove_file(&partial)?;
    }
    conn.execute("VACUUM INTO ?1", params![partial.to_string_lossy()])
        .with_context(|| tr!("gagal membuat salinan database sebelum migrasi", "could not back up the database before the migration"))?;
    std::fs::rename(&partial, &backup)?;
    tracing::info!("Salinan database sebelum migrasi: {}", backup.display());
    Ok(Some(backup))
}

/// Bring the database to `SCHEMA_VERSION`, or change nothing at all.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let version = user_version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(anyhow!(tr!(
            "database dibuat oleh HAVEN yang lebih baru (versi {}); perbarui HAVEN",
            "the database was made by a newer HAVEN (version {}); update HAVEN",
            version
        )));
    }
    let tx = conn.transaction()?;
    upgrade(&tx, version).with_context(|| tr!("migrasi database gagal; data lama tidak berubah", "the database migration failed; the old data is unchanged"))?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

fn upgrade(conn: &Connection, version: i64) -> Result<()> {
    if version < 1 {
        to_v1(conn)?;
    } else {
        // An older build used on this database may have added scans without a website.
        link_scans_to_websites(conn)?;
    }
    if version < 2 {
        to_v2(conn)?;
    }
    Ok(())
}

/// v2: why a scan ended, whether its queue of fixes is paused, which proposals no
/// longer fit the code, the last retest of a fix, and where a decision came from.
fn to_v2(conn: &Connection) -> Result<()> {
    if !column_exists(conn, "explorations", "end_reason")? {
        conn.execute_batch("ALTER TABLE explorations ADD COLUMN end_reason TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "explorations", "fixes_paused")? {
        conn.execute_batch("ALTER TABLE explorations ADD COLUMN fixes_paused INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !column_exists(conn, "finding_patches", "stale")? {
        conn.execute_batch("ALTER TABLE finding_patches ADD COLUMN stale INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !column_exists(conn, "finding_patches", "retest_state")? {
        conn.execute_batch("ALTER TABLE finding_patches ADD COLUMN retest_state TEXT NOT NULL DEFAULT '';")?;
    }
    if !column_exists(conn, "findings", "carried_from")? {
        conn.execute_batch("ALTER TABLE findings ADD COLUMN carried_from INTEGER;")?;
    }
    Ok(())
}

/// v1: scans belong to websites; code source and test accounts move to the
/// website; patches store the replaced block.
fn to_v1(conn: &Connection) -> Result<()> {
    if !column_exists(conn, "explorations", "website_id")? {
        conn.execute_batch(
            "ALTER TABLE explorations ADD COLUMN website_id INTEGER REFERENCES websites(id) ON DELETE CASCADE;",
        )?;
    }
    if !column_exists(conn, "explorations", "scan_type")? {
        conn.execute_batch("ALTER TABLE explorations ADD COLUMN scan_type TEXT NOT NULL DEFAULT 'custom';")?;
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_explorations_website ON explorations(website_id, id DESC);",
    )?;

    link_scans_to_websites(conn)?;
    move_config_to_websites(conn)?;
    rebuild_finding_patches(conn)
}

fn link_scans_to_websites(conn: &Connection) -> Result<()> {
    let scans: Vec<(i64, String, String)> = conn
        .prepare("SELECT id, title, created_at FROM explorations WHERE website_id IS NULL ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (scan_id, title, created_at) in scans {
        let scope: Vec<(String, String)> = conn
            .prepare("SELECT kind, value FROM task_scope WHERE exploration_id=?1 ORDER BY id")?
            .query_map(params![scan_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let (name, url, key) = match address_from_scope(&scope) {
            Some(a) => (a.label, a.url, a.key),
            None => (title, String::new(), format!("legacy:{}", scan_id)),
        };
        let existing: Option<i64> = conn
            .query_row("SELECT id FROM websites WHERE url_key=?1", params![key], |r| r.get(0))
            .optional()?;
        let website_id = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO websites(name, url, url_key, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![name, url, key, created_at],
                )?;
                conn.last_insert_rowid()
            }
        };
        conn.execute(
            "UPDATE explorations SET website_id=?1 WHERE id=?2",
            params![website_id, scan_id],
        )?;
    }
    Ok(())
}

fn move_config_to_websites(conn: &Connection) -> Result<()> {
    // One code source per website: the one configured on its newest scan wins. The
    // local folder is preferred when both exist, so a folder older than the SSH
    // setting must not come along.
    if table_exists(conn, "local_code_target")? {
        let newest_ssh = if table_exists(conn, "task_ssh_targets")? {
            "(SELECT MAX(s.exploration_id) FROM task_ssh_targets s
              JOIN explorations e3 ON e3.id = s.exploration_id WHERE e3.website_id = e.website_id)"
        } else {
            "NULL"
        };
        conn.execute_batch(&format!(
            "INSERT INTO website_local_code(website_id, app_root_path, auto_git_branch, created_at)
             SELECT e.website_id, t.app_root_path, t.auto_git_branch, t.created_at
             FROM local_code_target t JOIN explorations e ON e.id = t.exploration_id
             WHERE t.exploration_id = (
                SELECT MAX(t2.exploration_id) FROM local_code_target t2
                JOIN explorations e2 ON e2.id = t2.exploration_id WHERE e2.website_id = e.website_id)
               AND t.exploration_id >= COALESCE({}, 0);
             DROP TABLE local_code_target;",
            newest_ssh
        ))?;
    }
    if table_exists(conn, "task_ssh_targets")? {
        conn.execute_batch(
            "INSERT INTO website_ssh_targets(website_id, host, port, username, auth_type, secret, app_root_path, auto_git_branch, updated_at)
             SELECT e.website_id, t.host, t.port, t.username, t.auth_type, t.secret, t.app_root_path, t.auto_git_branch, t.updated_at
             FROM task_ssh_targets t JOIN explorations e ON e.id = t.exploration_id
             WHERE t.exploration_id = (
                SELECT MAX(t2.exploration_id) FROM task_ssh_targets t2
                JOIN explorations e2 ON e2.id = t2.exploration_id WHERE e2.website_id = e.website_id);
             DROP TABLE task_ssh_targets;",
        )?;
    }
    // Same role and username in another scan is the same account: the newest entry
    // wins and keeps the older note if it has none. Accounts without a username
    // (token or cookie only) cannot be told apart, so all of them are kept.
    if table_exists(conn, "task_credentials")? {
        conn.execute_batch(
            "CREATE TEMP TABLE same_account AS
             SELECT a.id AS older, b.id AS newer
             FROM task_credentials a JOIN explorations ea ON ea.id = a.exploration_id
             JOIN task_credentials b ON b.id > a.id AND b.exploration_id <> a.exploration_id
             JOIN explorations eb ON eb.id = b.exploration_id AND eb.website_id = ea.website_id
             WHERE trim(a.username) <> ''
               AND lower(trim(a.username)) = lower(trim(b.username))
               AND lower(trim(a.role_label)) = lower(trim(b.role_label));
             INSERT INTO website_credentials(id, website_id, role_label, username, password, login_url, auth_header, cookies, notes, created_at, updated_at)
             SELECT c.id, e.website_id, c.role_label, c.username, c.password, c.login_url, c.auth_header, c.cookies,
                CASE WHEN trim(c.notes) <> '' THEN c.notes ELSE COALESCE((
                    SELECT o.notes FROM same_account s JOIN task_credentials o ON o.id = s.older
                    WHERE s.newer = c.id AND trim(o.notes) <> '' ORDER BY o.id DESC LIMIT 1), '') END,
                c.created_at, c.updated_at
             FROM task_credentials c JOIN explorations e ON e.id = c.exploration_id
             WHERE c.id NOT IN (SELECT older FROM same_account);
             DROP TABLE same_account;
             DROP TABLE task_credentials;",
        )?;
    }
    Ok(())
}

/// The status list is a CHECK constraint, so the table has to be rebuilt.
fn rebuild_finding_patches(conn: &Connection) -> Result<()> {
    if column_exists(conn, "finding_patches", "search_block")? {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE finding_patches RENAME TO finding_patches_v0;")?;
    conn.execute_batch(super::FINDING_PATCHES_SQL)?;
    conn.execute_batch(
        "INSERT INTO finding_patches(id, finding_id, exploration_id, file_path, root_cause, original_code, patched_code,
            unified_diff, search_block, replace_block, status, backup_path, retest_result, created_at, updated_at)
         SELECT id, finding_id, exploration_id, file_path, root_cause, original_code, patched_code,
            unified_diff, original_code, patched_code, status, backup_path, retest_result, created_at, updated_at
         FROM finding_patches_v0;
         DROP TABLE finding_patches_v0;
         CREATE INDEX IF NOT EXISTS idx_finding_patches_finding ON finding_patches(finding_id);",
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::crypto::SecretBox;
    use crate::db::Database;

    /// Tables as they were before websites existed.
    const LEGACY_SQL: &str = r#"
CREATE TABLE companies (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, nkey TEXT NOT NULL UNIQUE, created_at TEXT NOT NULL);
CREATE TABLE explorations (
    id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', goal TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','running','paused','achieved','failed','cancelled')),
    company_id INTEGER REFERENCES companies(id) ON DELETE SET NULL,
    target_gate INTEGER NOT NULL DEFAULT 1, turbo_mode INTEGER NOT NULL DEFAULT 0, llm_rotate INTEGER NOT NULL DEFAULT 0,
    round_no INTEGER NOT NULL DEFAULT 0, verification_status TEXT NOT NULL DEFAULT 'pending',
    verification_summary TEXT NOT NULL DEFAULT '', verified_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE exploration_nodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, payload TEXT NOT NULL DEFAULT '{}', priority INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'open',
    origin TEXT, owner TEXT, blocked_reason TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, completed_at TEXT);
CREATE TABLE task_scope (
    id INTEGER PRIMARY KEY AUTOINCREMENT, exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('domain','ip','cidr','url')), value TEXT NOT NULL,
    approved INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, UNIQUE(exploration_id, kind, value));
CREATE TABLE findings (
    id INTEGER PRIMARY KEY AUTOINCREMENT, exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    node_id INTEGER REFERENCES exploration_nodes(id) ON DELETE SET NULL, name TEXT NOT NULL, vuln_class TEXT NOT NULL DEFAULT '',
    severity TEXT NOT NULL DEFAULT 'Medium', confidence TEXT NOT NULL DEFAULT 'high', proof_basis TEXT NOT NULL DEFAULT 'executed-live',
    status TEXT NOT NULL DEFAULT 'open', verification_status TEXT NOT NULL DEFAULT 'unverified', summary TEXT NOT NULL DEFAULT '',
    poc TEXT NOT NULL DEFAULT '', measured_impact TEXT NOT NULL DEFAULT '', remediation TEXT NOT NULL DEFAULT '',
    report_md TEXT NOT NULL DEFAULT '', finding_type TEXT NOT NULL DEFAULT 'keamanan', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE task_credentials (
    id INTEGER PRIMARY KEY AUTOINCREMENT, exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    role_label TEXT NOT NULL, username TEXT NOT NULL DEFAULT '', password TEXT NOT NULL DEFAULT '', login_url TEXT NOT NULL DEFAULT '',
    auth_header TEXT NOT NULL DEFAULT '', cookies TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE task_ssh_targets (
    exploration_id INTEGER PRIMARY KEY REFERENCES explorations(id) ON DELETE CASCADE, host TEXT NOT NULL, port INTEGER NOT NULL DEFAULT 22,
    username TEXT NOT NULL, auth_type TEXT NOT NULL DEFAULT 'password', secret TEXT NOT NULL DEFAULT '', app_root_path TEXT NOT NULL,
    auto_git_branch INTEGER NOT NULL DEFAULT 1, updated_at TEXT NOT NULL);
CREATE TABLE local_code_target (
    exploration_id INTEGER PRIMARY KEY REFERENCES explorations(id) ON DELETE CASCADE, app_root_path TEXT NOT NULL,
    auto_git_branch INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE finding_patches (
    id INTEGER PRIMARY KEY AUTOINCREMENT, finding_id INTEGER NOT NULL REFERENCES findings(id) ON DELETE CASCADE,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE, file_path TEXT NOT NULL,
    root_cause TEXT NOT NULL DEFAULT '', original_code TEXT NOT NULL, patched_code TEXT NOT NULL, unified_diff TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed','applied','rolled_back','verified_fixed')),
    backup_path TEXT NOT NULL DEFAULT '', retest_result TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
"#;

    fn secrets() -> SecretBox {
        SecretBox::from_bytes([3u8; 32])
    }

    pub(crate) fn legacy_db(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(LEGACY_SQL).unwrap();
        for (id, title) in [(1, "Lama"), (2, "Scan 1"), (3, "Scan 2"), (4, "Tanpa alamat")] {
            conn.execute(
                "INSERT INTO explorations(id,title,goal,created_at,updated_at) VALUES (?1,?2,'g','t','t')",
                params![id, title],
            )
            .unwrap();
        }
        for (exp, kind, value) in [
            (1, "url", "http://127.0.0.1:4350/"),
            (2, "ip", "127.0.0.1"),
            (2, "url", "http://127.0.0.1:3000"),
            (3, "url", "http://127.0.0.1:3000"),
        ] {
            conn.execute(
                "INSERT INTO task_scope(exploration_id,kind,value,created_at) VALUES (?1,?2,?3,'t')",
                params![exp, kind, value],
            )
            .unwrap();
        }
        for (exp, root) in [(2, "D:/lama"), (3, "D:/baru")] {
            conn.execute(
                "INSERT INTO local_code_target(exploration_id,app_root_path,created_at) VALUES (?1,?2,'t')",
                params![exp, root],
            )
            .unwrap();
        }
        let ssh_secret = secrets().seal("task_ssh_targets.secret", "rahasia-ssh").unwrap();
        conn.execute(
            "INSERT INTO task_ssh_targets(exploration_id,host,username,secret,app_root_path,updated_at) VALUES (2,'h','u',?1,'/srv/app','t')",
            params![ssh_secret],
        )
        .unwrap();
        for (exp, role, user, pass) in [
            (2, "Admin", "a", "lama"),
            (2, "Warga", "w", "w1"),
            (3, "admin", "a", "baru"),
        ] {
            let enc = secrets().seal("task_credentials.password", pass).unwrap();
            conn.execute(
                "INSERT INTO task_credentials(exploration_id,role_label,username,password,created_at,updated_at) VALUES (?1,?2,?3,?4,'t','t')",
                params![exp, role, user, enc],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO findings(id,exploration_id,name,created_at,updated_at) VALUES (1,3,'SQLi','t','t')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO finding_patches(finding_id,exploration_id,file_path,original_code,patched_code,unified_diff,status,backup_path,created_at,updated_at)
             VALUES (1,3,'a.js','lama','baru','d','applied','a.js.haven.bak','t','t')",
            [],
        )
        .unwrap();
    }

    fn one<T: rusqlite::types::FromSql>(conn: &Connection, sql: &str) -> T {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn strings(conn: &Connection, sql: &str) -> Vec<String> {
        conn.prepare(sql)
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    #[test]
    fn groups_legacy_scans_and_keeps_newest_config() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        drop(Database::open(&path, secrets()).unwrap());

        let conn = Connection::open(&path).unwrap();
        assert_eq!(
            strings(
                &conn,
                "SELECT w.url_key FROM explorations e JOIN websites w ON w.id=e.website_id ORDER BY e.id"
            ),
            vec!["http://127.0.0.1:4350", "http://127.0.0.1:3000", "http://127.0.0.1:3000", "legacy:4"]
        );
        assert_eq!(one::<i64>(&conn, "SELECT count(*) FROM websites"), 3);
        assert_eq!(one::<String>(&conn, "SELECT url FROM websites WHERE url_key='legacy:4'"), "");
        assert_eq!(one::<String>(&conn, "SELECT name FROM websites WHERE url_key='legacy:4'"), "Tanpa alamat");
        assert_eq!(strings(&conn, "SELECT app_root_path FROM website_local_code"), vec!["D:/baru"]);
        assert_eq!(strings(&conn, "SELECT app_root_path FROM website_ssh_targets"), vec!["/srv/app"]);

        // Duplicate account keeps the newest password; other accounts are not lost.
        assert_eq!(
            strings(&conn, "SELECT role_label FROM website_credentials ORDER BY role_label COLLATE NOCASE"),
            vec!["admin", "Warga"]
        );
        let enc: String = one(&conn, "SELECT password FROM website_credentials WHERE username='a'");
        assert_eq!(secrets().open("task_credentials.password", &enc).unwrap(), "baru");
        let enc: String = one(&conn, "SELECT secret FROM website_ssh_targets");
        assert_eq!(secrets().open("task_ssh_targets.secret", &enc).unwrap(), "rahasia-ssh");

        for t in ["task_credentials", "task_ssh_targets", "local_code_target"] {
            assert!(!table_exists(&conn, t).unwrap(), "{t} harus sudah dipindahkan");
        }

        // An old patch replaced the whole file, so its block is the whole file.
        assert_eq!(
            one::<String>(&conn, "SELECT search_block||'|'||replace_block||'|'||status||'|'||backup_path FROM finding_patches"),
            "lama|baru|applied|a.js.haven.bak"
        );
        conn.execute("UPDATE finding_patches SET status='rejected'", []).unwrap();
        // The rebuilt table is the one the links point to.
        conn.execute("INSERT INTO patch_findings(patch_id, finding_id) VALUES (1, 1)", []).unwrap();
    }

    #[test]
    fn migrates_once_and_backs_up_once() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        drop(Database::open(&path, secrets()).unwrap());
        drop(Database::open(&path, secrets()).unwrap());

        let conn = Connection::open(&path).unwrap();
        assert_eq!(one::<i64>(&conn, "SELECT count(*) FROM websites"), 3);
        assert_eq!(one::<i64>(&conn, "PRAGMA user_version"), SCHEMA_VERSION);
        let bak = Connection::open(d.path().join(format!("haven.db.sebelum-v{SCHEMA_VERSION}.bak"))).unwrap();
        assert_eq!(one::<i64>(&bak, "SELECT count(*) FROM task_credentials"), 3);
    }

    #[test]
    fn failed_migration_leaves_legacy_data_intact() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE website_local_code (website_id INTEGER PRIMARY KEY, app_root_path TEXT NOT NULL,
                    auto_git_branch INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
                 CREATE TRIGGER gagal BEFORE INSERT ON website_local_code BEGIN SELECT RAISE(ABORT,'simulasi gagal'); END;",
            )
            .unwrap();
        }
        let err = Database::open(&path, secrets()).err().expect("harus gagal").to_string();
        assert!(err.contains("migrasi"), "{err}");

        let conn = Connection::open(&path).unwrap();
        assert_eq!(one::<i64>(&conn, "PRAGMA user_version"), 0);
        assert_eq!(one::<i64>(&conn, "SELECT count(*) FROM task_credentials"), 3);
        assert_eq!(one::<i64>(&conn, "SELECT count(*) FROM local_code_target"), 2);
        assert_eq!(one::<i64>(&conn, "SELECT count(*) FROM websites"), 0);
    }

    #[test]
    fn fresh_database_opens_at_current_version_without_backup() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        drop(Database::open(&path, secrets()).unwrap());
        let conn = Connection::open(&path).unwrap();
        assert_eq!(one::<i64>(&conn, "PRAGMA user_version"), SCHEMA_VERSION);
        assert!(!d.path().join(format!("haven.db.sebelum-v{SCHEMA_VERSION}.bak")).exists());
    }

    #[test]
    fn newer_database_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        drop(Database::open(&path, secrets()).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute_batch("PRAGMA user_version = 99")
            .unwrap();
        assert!(Database::open(&path, secrets()).is_err());
    }

    #[test]
    fn older_folder_does_not_override_newer_ssh() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DELETE FROM local_code_target WHERE exploration_id=3;
                 UPDATE task_ssh_targets SET exploration_id=3;",
            )
            .unwrap();
        }
        drop(Database::open(&path, secrets()).unwrap());
        let conn = Connection::open(&path).unwrap();
        assert_eq!(strings(&conn, "SELECT app_root_path FROM website_ssh_targets"), vec!["/srv/app"]);
        assert!(strings(&conn, "SELECT app_root_path FROM website_local_code").is_empty());
    }

    #[test]
    fn only_the_same_account_from_another_scan_is_merged() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "UPDATE task_credentials SET notes='catatan lama' WHERE exploration_id=2 AND username='a';
                 INSERT INTO task_credentials(exploration_id,role_label,cookies,created_at,updated_at) VALUES
                    (2,'Token','k1','t','t'), (2,'Token','k2','t','t'), (3,'Token','k3','t','t');",
            )
            .unwrap();
        }
        drop(Database::open(&path, secrets()).unwrap());
        let conn = Connection::open(&path).unwrap();
        assert_eq!(
            strings(&conn, "SELECT cookies FROM website_credentials WHERE role_label='Token' ORDER BY id"),
            vec!["k1", "k2", "k3"]
        );
        assert_eq!(strings(&conn, "SELECT notes FROM website_credentials WHERE username='a'"), vec!["catatan lama"]);
    }

    #[test]
    fn scan_from_an_older_build_gets_its_website_on_next_start() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        drop(Database::open(&path, secrets()).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO explorations(id,title,goal,created_at,updated_at) VALUES (9,'Versi lama','g','t','t');
                 INSERT INTO task_scope(exploration_id,kind,value,created_at) VALUES (9,'url','http://127.0.0.1:3000','t');",
            )
            .unwrap();
        let db = Database::open(&path, secrets()).unwrap();
        let tasks = db.list_tasks().unwrap();
        let site = |id: i64| tasks.iter().find(|t| t.id == id).unwrap().website_id;
        assert_eq!(site(9), site(3));
    }

    #[test]
    fn retry_after_failure_takes_a_fresh_copy() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        legacy_db(&path);
        let old = d.path().join(format!("haven.db.sebelum-v{SCHEMA_VERSION}.bak"));
        std::fs::write(&old, "salinan percobaan pertama").unwrap();
        let fresh = backup_before_migration(&path).unwrap().unwrap();
        assert_ne!(fresh, old);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "salinan percobaan pertama");
        let bak = Connection::open(&fresh).unwrap();
        assert_eq!(one::<i64>(&bak, "SELECT count(*) FROM explorations"), 4);
    }

    #[test]
    fn version_1_gets_the_new_columns_and_keeps_its_data() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("haven.db");
        let scan = {
            let db = Database::open(&path, secrets()).unwrap();
            db.create_task("Lama", "", "g", &[("url".into(), "http://a.id".into())], true, false, false).unwrap().id
        };
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "UPDATE explorations SET status='achieved', verification_status='done';
                 ALTER TABLE explorations DROP COLUMN end_reason;
                 ALTER TABLE explorations DROP COLUMN fixes_paused;
                 DROP TABLE fix_jobs;
                 DROP TABLE patch_findings;
                 ALTER TABLE finding_patches DROP COLUMN stale;
                 ALTER TABLE finding_patches DROP COLUMN retest_state;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        assert!(needs_migration(&path).unwrap());
        let db = Database::open(&path, secrets()).unwrap();
        let task = db.get_task(scan).unwrap().unwrap();
        assert_eq!((task.title.as_str(), task.status.as_str(), task.end_reason.as_str()), ("Lama", "achieved", ""));
        assert!(d.path().join("haven.db.sebelum-v2.bak").exists());
        assert!(!needs_migration(&path).unwrap());
    }
}
