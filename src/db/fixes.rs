//! The queue of fixes to prepare: one job per finding, kept across restarts.

use super::{map_patch, map_task, Database, FindingPatchRecord, TaskRecord, PATCH_COLS, TASK_COLS};
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

pub(super) const FIX_JOBS_SQL: &str = "
CREATE TABLE IF NOT EXISTS fix_jobs (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    finding_id     INTEGER NOT NULL UNIQUE REFERENCES findings(id) ON DELETE CASCADE,
    exploration_id INTEGER NOT NULL REFERENCES explorations(id) ON DELETE CASCADE,
    state          TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued','working','ready','failed')),
    error          TEXT NOT NULL DEFAULT '',
    note           TEXT NOT NULL DEFAULT '',
    fresh          INTEGER NOT NULL DEFAULT 0,
    attempts       INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fix_jobs_scan ON fix_jobs(exploration_id, state);
";

/// Further findings closed by a fix, next to the one it was made for. Created
/// after the migrations: a table that is rebuilt there takes its references along.
pub(super) const PATCH_FINDINGS_SQL: &str = "
CREATE TABLE IF NOT EXISTS patch_findings (
    patch_id   INTEGER NOT NULL REFERENCES finding_patches(id) ON DELETE CASCADE,
    finding_id INTEGER NOT NULL REFERENCES findings(id) ON DELETE CASCADE,
    PRIMARY KEY (patch_id, finding_id)
);
CREATE INDEX IF NOT EXISTS idx_patch_findings_finding ON patch_findings(finding_id);
";

/// Fixes that wait for the owner or are in the code.
const OPEN_PATCH: &str = "status IN ('proposed','applied','verified_fixed') AND stale=0";

#[derive(Debug, Clone, Serialize)]
pub struct FixJob {
    pub id: i64,
    pub finding_id: i64,
    pub exploration_id: i64,
    /// queued, working, ready or failed.
    pub state: String,
    /// Why it failed, or what a queued job waits for.
    pub error: String,
    /// What the owner should know about a ready job.
    pub note: String,
    /// The owner asked for a new fix.
    pub fresh: bool,
    pub attempts: i64,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct FixCounts {
    pub total: i64,
    pub ready: i64,
    pub failed: i64,
    /// Queued or being prepared.
    pub pending: i64,
    /// Fixes being tested again.
    pub retesting: i64,
}

const COLS: &str = "id, finding_id, exploration_id, state, error, note, fresh, attempts, updated_at";

fn map_job(r: &Row<'_>) -> rusqlite::Result<FixJob> {
    Ok(FixJob {
        id: r.get(0)?,
        finding_id: r.get(1)?,
        exploration_id: r.get(2)?,
        state: r.get(3)?,
        error: r.get(4)?,
        note: r.get(5)?,
        fresh: r.get(6)?,
        attempts: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

/// Change the status of every finding a fix counts for, where `only` holds.
fn set_status_of_findings(conn: &rusqlite::Connection, patch_id: i64, status: &str, only: &str) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE findings SET status=?2 WHERE {only} AND (id=(SELECT finding_id FROM finding_patches WHERE id=?1)
                OR id IN (SELECT finding_id FROM patch_findings WHERE patch_id=?1))"
        ),
        params![patch_id, status],
    )?;
    Ok(())
}

impl Database {
    /// Queue a fix for a finding. False when its website has no code source or
    /// the fix is being prepared right now.
    pub fn enqueue_fix(&self, finding_id: i64) -> Result<bool> {
        self.queue_fix(finding_id, false)
    }

    /// The same at the owner's request: before the others, and never answered
    /// with an earlier proposal.
    pub fn ask_for_fix(&self, finding_id: i64) -> Result<bool> {
        self.queue_fix(finding_id, true)
    }

    fn queue_fix(&self, finding_id: i64, fresh: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "INSERT INTO fix_jobs(finding_id, exploration_id, fresh, created_at, updated_at)
             SELECT f.id, f.exploration_id, ?2, ?3, ?3 FROM findings f JOIN explorations e ON e.id=f.exploration_id
             WHERE f.id=?1 AND (e.website_id IN (SELECT website_id FROM website_local_code)
                             OR e.website_id IN (SELECT website_id FROM website_ssh_targets))
             ON CONFLICT(finding_id) DO UPDATE
                SET state='queued', error='', note='', fresh=excluded.fresh, updated_at=excluded.updated_at
                WHERE state<>'working'",
            params![finding_id, fresh, now()],
        )? > 0)
    }

    /// Queue every open finding of a scan that has neither a job nor a fix.
    pub fn enqueue_missing_fixes(&self, exploration_id: i64) -> Result<()> {
        let missing: Vec<i64> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT id FROM findings f WHERE exploration_id=?1 AND status IN ('open','confirmed')
                 AND NOT EXISTS (SELECT 1 FROM fix_jobs WHERE finding_id=f.id)
                 AND NOT EXISTS (SELECT 1 FROM finding_patches WHERE finding_id=f.id)
                 AND NOT EXISTS (SELECT 1 FROM patch_findings WHERE finding_id=f.id)
                 ORDER BY id",
            )?;
            let ids = stmt.query_map(params![exploration_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            ids
        };
        for id in missing {
            self.enqueue_fix(id)?;
        }
        Ok(())
    }

    /// Try the failed fixes of a scan again.
    pub fn requeue_failed_fixes(&self, exploration_id: i64) -> Result<()> {
        self.requeue_where("state='failed'", exploration_id)
    }

    /// Look again at findings whose fix was already in the code, after a fix was undone.
    pub fn recheck_fixes_in_code(&self, exploration_id: i64) -> Result<()> {
        self.requeue_where("state='ready' AND note='restart'", exploration_id)
    }

    fn requeue_where(&self, which: &str, exploration_id: i64) -> Result<()> {
        self.conn.lock().unwrap().execute(
            &format!("UPDATE fix_jobs SET state='queued', error='', note='', fresh=0, updated_at=?2 WHERE exploration_id=?1 AND {which}"),
            params![exploration_id, now()],
        )?;
        Ok(())
    }

    /// Take the next job and mark it as being worked on: those that wait for the AI
    /// service after the others. None while the scan or its queue is paused.
    pub fn next_fix(&self, exploration_id: i64) -> Result<Option<FixJob>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                &format!(
                    "UPDATE fix_jobs SET state='working', error='', updated_at=?2 WHERE id=(
                         SELECT j.id FROM fix_jobs j
                         JOIN findings f ON f.id=j.finding_id
                         JOIN explorations e ON e.id=j.exploration_id
                         WHERE j.exploration_id=?1 AND j.state='queued' AND f.status IN ('open','confirmed')
                           AND e.status<>'paused' AND e.fixes_paused=0
                         ORDER BY j.fresh DESC, j.error<>'', CASE WHEN j.error<>'' THEN j.updated_at END, j.id LIMIT 1)
                     RETURNING {COLS}"
                ),
                params![exploration_id, now()],
                map_job,
            )
            .optional()?)
    }

    pub fn finish_fix(&self, id: i64, result: Result<(), String>) -> Result<()> {
        let (state, error) = match result {
            Ok(()) => ("ready", String::new()),
            Err(why) => ("failed", why),
        };
        self.conn.lock().unwrap().execute(
            "UPDATE fix_jobs SET state=?1, error=?2, attempts=attempts+1, updated_at=?3 WHERE id=?4",
            params![state, error, now(), id],
        )?;
        Ok(())
    }

    /// Put a job back because the AI service cannot answer now.
    pub fn requeue_fix(&self, id: i64, waiting_for: &str) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE fix_jobs SET state='queued', error=?1, updated_at=?2 WHERE id=?3 AND state='working'",
            params![waiting_for, now(), id],
        )?;
        Ok(())
    }

    /// Put the interrupted job of a scan, or of every scan, back in the queue. A
    /// job whose result was already stored is done.
    pub fn requeue_interrupted_fixes(&self, exploration_id: Option<i64>) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE fix_jobs SET updated_at=?2, state=CASE WHEN EXISTS (
                 SELECT 1 FROM finding_patches p
                 WHERE p.finding_id=fix_jobs.finding_id AND p.status='proposed' AND p.created_at>=fix_jobs.updated_at
             ) OR (fresh=0 AND EXISTS (
                 SELECT 1 FROM patch_findings l JOIN finding_patches p ON p.id=l.patch_id
                 WHERE l.finding_id=fix_jobs.finding_id AND p.status='proposed'
             )) THEN 'ready' ELSE 'queued' END
             WHERE state='working' AND (?1 IS NULL OR exploration_id=?1)",
            params![exploration_id, now()],
        )?;
        Ok(())
    }

    /// Let one fix count for another finding of the same scan. False when it was
    /// declined or undone, or belongs to another scan.
    pub fn link_patch(&self, patch_id: i64, finding_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let owner: Option<i64> = conn
            .query_row(
                &format!(
                    "SELECT finding_id FROM finding_patches WHERE id=?1 AND {OPEN_PATCH}
                     AND exploration_id=(SELECT exploration_id FROM findings WHERE id=?2)"
                ),
                params![patch_id, finding_id],
                |r| r.get(0),
            )
            .optional()?;
        if owner.is_some_and(|id| id != finding_id) {
            conn.execute("INSERT OR IGNORE INTO patch_findings(patch_id, finding_id) VALUES (?1, ?2)", params![patch_id, finding_id])?;
        }
        Ok(owner.is_some())
    }

    /// The newest fixes of a scan that another finding can be linked to.
    pub fn list_open_patches(&self, exploration_id: i64, limit: usize) -> Result<Vec<FindingPatchRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PATCH_COLS} FROM finding_patches WHERE exploration_id=?1 AND {OPEN_PATCH} ORDER BY id DESC LIMIT ?2"
        ))?;
        let patches = stmt.query_map(params![exploration_id, limit as i64], map_patch)?.collect::<rusqlite::Result<_>>()?;
        Ok(patches)
    }

    /// Proposals of a scan that still wait for the owner and fitted the code so far.
    pub fn list_waiting_proposals(&self, exploration_id: i64) -> Result<Vec<FindingPatchRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PATCH_COLS} FROM finding_patches WHERE exploration_id=?1 AND status='proposed' AND stale=0 ORDER BY id"
        ))?;
        let patches = stmt.query_map(params![exploration_id], map_patch)?.collect::<rusqlite::Result<_>>()?;
        Ok(patches)
    }

    /// Set a proposal aside and queue its findings, except those another open fix
    /// covers. Returns the queued findings.
    pub fn set_proposal_aside(&self, patch: &FindingPatchRecord) -> Result<Vec<i64>> {
        self.conn.lock().unwrap().execute("UPDATE finding_patches SET stale=1 WHERE id=?1", params![patch.id])?;
        let mut queued = Vec::new();
        for id in std::iter::once(patch.finding_id).chain(patch.shared_with.iter().copied()) {
            let covered = self
                .list_finding_patches(id)?
                .iter()
                .any(|p| !p.stale && matches!(p.status.as_str(), "proposed" | "applied" | "verified_fixed"));
            if !covered && self.enqueue_fix(id)? {
                queued.push(id);
            }
        }
        Ok(queued)
    }

    pub fn begin_retest(&self, patch_id: i64) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("UPDATE finding_patches SET retest_state='running', retest_result='' WHERE id=?1", params![patch_id])?;
        Ok(())
    }

    /// Store the outcome of a retest: closed, open or unsure. A closed one proves
    /// the fix and its findings, an open one takes that back. False when the retest
    /// was cancelled meanwhile.
    pub fn finish_retest(&self, patch_id: i64, state: &str, text: &str) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let stored = tx.execute(
            "UPDATE finding_patches SET retest_state=?2, retest_result=?3, updated_at=?4,
                status=CASE ?2 WHEN 'closed' THEN 'verified_fixed' WHEN 'open' THEN 'applied' ELSE status END
             WHERE id=?1 AND retest_state='running' AND status IN ('applied','verified_fixed')",
            params![patch_id, state, text, now()],
        )? > 0;
        let change = match state {
            "closed" => Some(("fixed", "status IN ('open','confirmed')")),
            "open" => Some(("open", "status='fixed'")),
            _ => None,
        };
        if let (true, Some((status, only))) = (stored, change) {
            set_status_of_findings(&tx, patch_id, status, only)?;
        }
        tx.commit()?;
        Ok(stored)
    }

    /// Forget one unfinished retest, or all of them after a restart.
    pub fn cancel_retests(&self, patch_id: Option<i64>) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE finding_patches SET retest_state='' WHERE retest_state='running' AND (?1 IS NULL OR id=?1)",
            params![patch_id],
        )?;
        Ok(())
    }

    /// The proof of a fix is gone with the fix.
    pub fn reopen_findings_of(&self, patch_id: i64) -> Result<()> {
        set_status_of_findings(&self.conn.lock().unwrap(), patch_id, "open", "status='fixed'")
    }

    /// Tell the owner something about the fix of a finding.
    pub fn set_fix_note(&self, finding_id: i64, note: &str) -> Result<()> {
        self.conn.lock().unwrap().execute("UPDATE fix_jobs SET note=?1 WHERE finding_id=?2", params![note, finding_id])?;
        Ok(())
    }

    /// Oldest first.
    pub fn list_fix_jobs(&self, exploration_id: i64) -> Result<Vec<FixJob>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {COLS} FROM fix_jobs WHERE exploration_id=?1 ORDER BY id"))?;
        let jobs = stmt.query_map(params![exploration_id], map_job)?.collect::<rusqlite::Result<_>>()?;
        Ok(jobs)
    }

    /// How far the fixes of a scan are, without those nobody needs anymore.
    pub fn count_fixes(&self, exploration_id: i64) -> Result<FixCounts> {
        let conn = self.conn.lock().unwrap();
        let mut counts = conn.query_row(
            "SELECT COALESCE(SUM(j.state='ready'),0), COALESCE(SUM(j.state='failed' AND f.status<>'fixed'),0),
                    COALESCE(SUM(j.state IN ('queued','working') AND f.status<>'fixed'),0),
                    (SELECT COUNT(*) FROM finding_patches WHERE exploration_id=?1 AND retest_state='running')
             FROM fix_jobs j JOIN findings f ON f.id=j.finding_id
             WHERE j.exploration_id=?1 AND f.status IN ('open','confirmed','fixed')",
            params![exploration_id],
            |r| Ok(FixCounts { total: 0, ready: r.get(0)?, failed: r.get(1)?, pending: r.get(2)?, retesting: r.get(3)? }),
        )?;
        counts.total = counts.ready + counts.failed + counts.pending;
        Ok(counts)
    }

    pub fn get_fix_job(&self, finding_id: i64) -> Result<Option<FixJob>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(&format!("SELECT {COLS} FROM fix_jobs WHERE finding_id=?1"), params![finding_id], map_job)
            .optional()?)
    }

    /// Finished scans whose fixes are still being prepared, newest first.
    pub fn scans_preparing_fixes(&self) -> Result<Vec<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {TASK_COLS} FROM explorations WHERE status='achieved' AND fixes_paused=0 AND EXISTS (
                SELECT 1 FROM fix_jobs j JOIN findings f ON f.id=j.finding_id
                WHERE j.exploration_id=explorations.id AND j.state IN ('queued','working') AND f.status IN ('open','confirmed'))
             ORDER BY id DESC"
        ))?;
        let scans = stmt.query_map([], map_task)?.collect::<rusqlite::Result<_>>()?;
        Ok(scans)
    }

    pub fn scans_with_queued_fixes(&self) -> Result<Vec<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT DISTINCT exploration_id FROM fix_jobs WHERE state='queued'")?;
        let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    pub fn set_fixes_paused(&self, exploration_id: i64, paused: bool) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("UPDATE explorations SET fixes_paused=?1 WHERE id=?2", params![paused, exploration_id])?;
        Ok(())
    }
}
