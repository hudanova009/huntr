//! Prepares a fix for every finding, one at a time per scan. It only stores
//! proposals; project files change when the owner confirms.

use super::engine::Engine;
use super::remediation::{generate_patch_for_finding, resolve_code_source, reuse_earlier_fix};
use crate::db::FixJob;
use crate::llm::is_temporary;
use crate::tr;
use anyhow::Result;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::task::JoinHandle;

/// The worker of one scan's queue.
pub(super) struct Fixer {
    run: u64,
    handle: JoinHandle<()>,
}

impl Engine {
    /// Work on the queue of a scan. One worker per scan; it ends with the queue.
    pub fn start_fixer(&self, exploration_id: i64) {
        static RUNS: AtomicU64 = AtomicU64::new(0);
        let mut fixers = self.fixers.lock().unwrap();
        if fixers.contains_key(&exploration_id) {
            return; // it looks for the next job before it ends
        }
        let run = RUNS.fetch_add(1, Ordering::Relaxed);
        let handle = tokio::spawn(self.clone().run_fixer(exploration_id, run));
        fixers.insert(exploration_id, Fixer { run, handle });
    }

    /// Stop at once; the fix being prepared goes back to the queue.
    pub(super) fn stop_fixer(&self, exploration_id: i64) {
        let mut fixers = self.fixers.lock().unwrap();
        if let Some(fixer) = fixers.remove(&exploration_id) {
            fixer.handle.abort();
        }
        let _ = self.db.requeue_interrupted_fixes(Some(exploration_id));
    }

    pub fn pause_fixes(&self, exploration_id: i64) -> Result<()> {
        self.db.set_fixes_paused(exploration_id, true)?;
        self.stop_fixer(exploration_id);
        Ok(())
    }

    pub fn resume_fixes(&self, exploration_id: i64) -> Result<()> {
        self.db.set_fixes_paused(exploration_id, false)?;
        self.start_fixer(exploration_id);
        Ok(())
    }

    /// Say early that no fix can be prepared; the scan does not need the code.
    pub(super) async fn check_code_source(self, exploration_id: i64) {
        let Ok(source) = resolve_code_source(&self.db, exploration_id) else {
            return; // none is set
        };
        if let Err(e) = source.check().await {
            let msg = e.to_string();
            let _ = self.db.record_activity(exploration_id, None, Some("fixer"), "error", None, true, Some(&msg), Some(&msg), 0, 0);
            self.emit(exploration_id, "fixer", "error", &msg);
        }
    }

    /// The next job, unless this worker was replaced or has nothing left to do.
    fn take_fix(&self, exploration_id: i64, run: u64) -> Option<FixJob> {
        let mut fixers = self.fixers.lock().unwrap();
        if fixers.get(&exploration_id).is_none_or(|f| f.run != run) {
            return None;
        }
        let job = self.db.next_fix(exploration_id).ok().flatten();
        if job.is_none() {
            fixers.remove(&exploration_id);
        }
        job
    }

    async fn run_fixer(self, exploration_id: i64, run: u64) {
        while let Some(job) = self.take_fix(exploration_id, run) {
            self.emit(exploration_id, "fixer", "fix", &tr!("Mencari kode untuk temuan #{}", "Looking for the code of finding #{}", job.finding_id));
            let result = self.prepare_fix(&job).await;
            let text = match &result {
                Ok(()) => tr!("Perbaikan untuk temuan #{} siap ditinjau", "The fix for finding #{} is ready for review", job.finding_id),
                Err(e) => e.to_string(),
            };
            let busy = result.as_ref().is_err_and(is_temporary);
            let _ = if busy {
                self.db.requeue_fix(job.id, &text)
            } else {
                self.db.finish_fix(job.id, result.map_err(|_| text.clone()))
            };
            self.emit(exploration_id, "fixer", "fix", &text);
            if busy {
                tokio::time::sleep(self.busy_wait).await;
            }
        }
    }

    async fn prepare_fix(&self, job: &FixJob) -> Result<()> {
        let source = resolve_code_source(&self.db, job.exploration_id)?;
        source.check().await?;
        if !job.fresh {
            if let Some(finding) = self.db.get_finding(job.finding_id)? {
                if reuse_earlier_fix(&self.db, &source, &finding).await? {
                    return Ok(());
                }
            }
        }
        generate_patch_for_finding(&self.db, &self.llm, job.finding_id, !job.fresh).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::engine::Engine;
    use crate::agent::prompts::{PLANNER_PROMPT, WORKER_PROMPT};
    use crate::agent::remediation::{apply_patch, reject_patch, undo_patch, REMEDIATION_PROMPT};
    use crate::agent::testing::{is_first, test_engine, text, tool, until, use_ai};
    use crate::db::Database;
    use serde_json::{json, Value};

    const CODE: &str = "a = 1\nb = 2\nc = 3\n";

    /// A website whose folder holds `server.js`, with one scan that is not started.
    fn site_with_code(db: &Database) -> (tempfile::TempDir, i64, i64) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("server.js"), CODE).unwrap();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        db.upsert_website_local_code(site, &dir.path().to_string_lossy(), false).unwrap();
        (dir, site, new_scan(db, site))
    }

    fn new_scan(db: &Database, site: i64) -> i64 {
        db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id
    }

    fn finding(db: &Database, scan: i64, name: &str) -> i64 {
        let id = db
            .create_finding(scan, None, name, "sqli", "High", "high", "executed-live", "s", "p", "", "")
            .unwrap()
            .id;
        assert!(db.enqueue_fix(id).unwrap());
        id
    }

    fn is_fix(body: &Value) -> bool {
        body["messages"][0]["content"].as_str().unwrap().starts_with(REMEDIATION_PROMPT)
    }

    fn proposal() -> Option<Value> {
        tool("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 2"}))
    }

    fn state(db: &Database, scan: i64) -> Vec<String> {
        db.list_fix_jobs(scan).unwrap().into_iter().map(|j| j.state).collect()
    }

    fn proposals(db: &Database, finding: i64) -> usize {
        db.list_finding_patches(finding).unwrap().iter().filter(|p| p.status == "proposed").count()
    }

    /// Runs a whole scan in which one worker reports something with `report`.
    async fn scan_that_reports(eng: &Engine, db: &Database, scan: i64, report: &'static str) {
        let mut planned = false;
        use_ai(db, move |body| {
            if is_fix(body) {
                proposal()
            } else if is_first(body, PLANNER_PROMPT) && !std::mem::replace(&mut planned, true) {
                tool("add_intent", json!({"summary": "look"}))
            } else if is_first(body, WORKER_PROMPT) {
                tool(report, json!({"name": "x", "severity": "High", "summary": "s", "poc": "p"}))
            } else {
                text("done")
            }
        })
        .await;
        eng.start_task(scan).unwrap();
        until("the scan ends", || db.get_task(scan).unwrap().unwrap().status == "achieved").await;
        assert_eq!(db.list_findings(Some(scan)).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn new_finding_gets_a_proposal_without_a_click() {
        let (eng, db) = test_engine();
        let (dir, _, scan) = site_with_code(&db);
        scan_that_reports(&eng, &db, scan, "report_finding").await;
        until("the fix is ready", || state(&db, scan) == ["ready"]).await;
        assert_eq!(proposals(&db, db.list_findings(Some(scan)).unwrap()[0].id), 1);
        assert_eq!(std::fs::read_to_string(dir.path().join("server.js")).unwrap(), CODE, "only the owner changes files");
    }

    #[tokio::test]
    async fn functional_bug_is_queued_too() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        scan_that_reports(&eng, &db, scan, "report_functional_bug").await;
        until("the fix is ready", || state(&db, scan) == ["ready"]).await;
    }

    #[tokio::test]
    async fn no_code_source_means_no_job() {
        let (eng, db) = test_engine();
        let site = db.create_website("A", "http://a.id", &[]).unwrap().id;
        let scan = new_scan(&db, site);
        scan_that_reports(&eng, &db, scan, "report_finding").await;
        assert!(state(&db, scan).is_empty());
        let errors = db.list_activity(scan, 100).unwrap().into_iter().filter(|a| a.is_error).count();
        assert_eq!(errors, 0);
    }

    #[tokio::test]
    async fn jobs_run_one_at_a_time() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        let ids: Vec<i64> = ["x", "y", "z"].iter().map(|n| finding(&db, scan, n)).collect();
        db.update_finding_status(ids[1], "false_positive", None).unwrap();
        let seen = db.clone();
        use_ai(&db, move |body| {
            let working: Vec<_> = seen.list_fix_jobs(scan).unwrap().into_iter().filter(|j| j.state == "working").collect();
            assert_eq!(working.len(), 1);
            assert!(body["messages"][1]["content"].as_str().unwrap().contains(&format!("Finding #{}:", working[0].finding_id)));
            proposal()
        })
        .await;
        for _ in 0..3 {
            eng.start_fixer(scan);
        }
        until("the queue is empty", || state(&db, scan) == ["ready", "queued", "ready"]).await;
        assert_eq!(proposals(&db, ids[1]), 0, "nobody needs a fix for something that is not a hole");
    }

    #[tokio::test]
    async fn restart_resumes_the_working_job() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        use_ai(&db, |_| proposal()).await;
        let (first, second) = (finding(&db, scan, "x"), finding(&db, scan, "y"));
        // HAVEN stopped after storing the first proposal, and in the middle of the second.
        db.next_fix(scan).unwrap().unwrap();
        db.create_finding_patch(first, scan, "server.js", "r", CODE, CODE, "d", "a = 1", "a = 2").unwrap();
        assert_eq!(db.next_fix(scan).unwrap().unwrap().finding_id, second);
        eng.resume_running_tasks();
        until("both are ready", || state(&db, scan) == ["ready", "ready"]).await;
        assert_eq!((proposals(&db, first), proposals(&db, second)), (1, 1));
    }

    #[tokio::test]
    async fn busy_ai_waits_and_tries_again() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        finding(&db, scan, "x");
        let (seen, mut calls) = (db.clone(), 0);
        use_ai(&db, move |_| {
            calls += 1;
            assert_ne!(state(&seen, scan), ["failed"]);
            match calls {
                1 | 2 => Some(json!({"http": 429, "error": "rate limit, please retry in 1s"})),
                3 => {
                    assert!(seen.list_fix_jobs(scan).unwrap()[0].error.is_empty(), "work has started again");
                    Some(json!({"http": 504, "error": "slow"}))
                }
                _ => proposal(),
            }
        })
        .await;
        eng.start_fixer(scan);
        until("the fix is ready", || state(&db, scan) == ["ready"]).await;
        assert_eq!(db.list_fix_jobs(scan).unwrap()[0].attempts, 1, "waiting is not an attempt");
    }

    #[tokio::test]
    async fn real_failure_is_kept_with_its_reason() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        let id = finding(&db, scan, "x");
        let mut calls = 0;
        use_ai(&db, move |_| {
            calls += 1;
            if calls <= 2 { text("the code is not in this folder") } else { proposal() }
        })
        .await;
        eng.start_fixer(scan);
        until("the fix fails", || state(&db, scan) == ["failed"]).await;
        assert!(db.list_fix_jobs(scan).unwrap()[0].error.contains("the code is not in this folder"));
        assert!(db.ask_for_fix(id).unwrap());
        let job = &db.list_fix_jobs(scan).unwrap()[0];
        assert_eq!((job.state.as_str(), job.error.as_str()), ("queued", ""));
        eng.start_fixer(scan);
        until("the fix is ready", || state(&db, scan) == ["ready"]).await;
    }

    #[tokio::test]
    async fn unreadable_code_folder_is_reported() {
        let (eng, db) = test_engine();
        let (dir, _, scan) = site_with_code(&db);
        drop(dir);
        finding(&db, scan, "x");
        use_ai(&db, |body| if is_fix(body) { panic!("nothing to read, so nothing to ask") } else { text("done") }).await;
        eng.start_task(scan).unwrap();
        until("the fix fails", || state(&db, scan) == ["failed"]).await;
        until("the scan ends", || db.get_task(scan).unwrap().unwrap().status == "achieved").await;
        let log = db.list_activity(scan, 100).unwrap();
        assert!(log.iter().any(|a| a.is_error && a.worker.as_deref() == Some("fixer")));
    }

    /// An AI that holds every fix until `release` is sent.
    #[tokio::test]
    async fn pausing_the_scan_pauses_its_fixes() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        let ids = [finding(&db, scan, "x"), finding(&db, scan, "y")];
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let silent = db.upsert_llm_profile("silent", "openai", &url, "", "m", "", 1, true, 200, 0).unwrap();
        eng.start_task(scan).unwrap();
        until("the first fix is worked on", || state(&db, scan) == ["working", "queued"]).await;
        eng.pause_task(scan).unwrap();
        assert_eq!(state(&db, scan), ["queued", "queued"]);
        eng.start_fixer(scan);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(state(&db, scan), ["queued", "queued"], "nothing starts while the scan is paused");

        db.delete_llm_profile(silent.id).unwrap();
        use_ai(&db, |body| if is_fix(body) { proposal() } else { text("done") }).await;
        eng.start_task(scan).unwrap();
        until("both are ready", || state(&db, scan) == ["ready", "ready"]).await;
        assert_eq!(ids.map(|id| proposals(&db, id)), [1, 1]);
    }

    #[tokio::test]
    async fn queue_goes_on_after_the_scan_finished() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        db.update_task_status(scan, "running").unwrap();
        db.pause_running_task(scan).unwrap();
        finding(&db, scan, "x");
        use_ai(&db, |body| if is_fix(body) { proposal() } else { text("done") }).await;
        eng.finish_scan(scan).unwrap();
        until("the fix is ready", || state(&db, scan) == ["ready"]).await;

        // The queue alone can be paused too.
        finding(&db, scan, "y");
        eng.pause_fixes(scan).unwrap();
        eng.start_fixer(scan);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(state(&db, scan), ["ready", "queued"]);
        eng.resume_fixes(scan).unwrap();
        until("the second is ready", || state(&db, scan) == ["ready", "ready"]).await;
    }

    #[tokio::test]
    async fn starting_a_new_scan_stops_the_old_queue() {
        let (eng, db) = test_engine();
        let (_dir, site, old) = site_with_code(&db);
        finding(&db, old, "x");
        let new = new_scan(&db, site);
        eng.start_task(new).unwrap();
        let paused = |scan| db.get_task(scan).unwrap().unwrap().fixes_paused;
        assert_eq!((paused(old), paused(new)), (true, false));
        eng.start_fixer(old);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(state(&db, old), ["queued"]);
    }

    /// Findings from before the code folder was set are not forgotten.
    #[tokio::test]
    async fn resumed_scan_queues_what_was_missed() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        let missed = db.create_finding(scan, None, "x", "", "Low", "high", "executed-live", "s", "p", "", "").unwrap().id;
        let closed = db.create_finding(scan, None, "y", "", "Low", "high", "executed-live", "s", "p", "", "").unwrap().id;
        db.update_finding_status(closed, "ignored", None).unwrap();
        let has_patch = db.create_finding(scan, None, "z", "", "Low", "high", "executed-live", "s", "p", "", "").unwrap().id;
        db.create_finding_patch(has_patch, scan, "server.js", "r", CODE, CODE, "d", "a = 1", "a = 2").unwrap();
        eng.start_task(scan).unwrap();
        assert_eq!(db.list_fix_jobs(scan).unwrap().iter().map(|j| j.finding_id).collect::<Vec<_>>(), [missed]);
    }

    #[tokio::test]
    async fn a_shared_fix_answers_the_job_and_says_why() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        let (first, second) = (finding(&db, scan, "x"), finding(&db, scan, "y"));
        use_ai(&db, |body| {
            let task = body["messages"][1]["content"].as_str().unwrap();
            if task.contains("patch_id=1") {
                tool("use_existing_fix", json!({"patch_id": 1, "reason": "both use line one"}))
            } else {
                proposal()
            }
        })
        .await;
        eng.start_fixer(scan);
        until("both are ready", || state(&db, scan) == ["ready", "ready"]).await;
        let job = |id| db.get_fix_job(id).unwrap().unwrap();
        assert_eq!((job(first).note.as_str(), job(second).note.as_str()), ("", "both use line one"));
        assert_eq!(db.list_finding_patches(second).unwrap()[0].shared_with, [first]);

        // HAVEN stopped after the link was stored.
        assert!(db.enqueue_fix(second).unwrap());
        db.next_fix(scan).unwrap().unwrap();
        db.requeue_interrupted_fixes(None).unwrap();
        assert_eq!(job(second).state, "ready");
        // Unless the owner wants another fix than the shared one: that one is made.
        assert!(db.ask_for_fix(second).unwrap());
        db.next_fix(scan).unwrap().unwrap();
        db.requeue_interrupted_fixes(None).unwrap();
        assert_eq!(job(second).state, "queued");
        eng.start_fixer(scan);
        until("the other fix is ready", || state(&db, scan) == ["ready", "ready"]).await;
        assert_eq!(db.list_finding_patches(second).unwrap().len(), 2);
    }

    /// An earlier scan with one fix for its finding, and a new scan that found it again.
    fn found_again(db: &Database) -> (tempfile::TempDir, i64, i64, i64) {
        let (dir, site, old) = site_with_code(db);
        let found = |scan| {
            db.create_finding(scan, None, "SQL injection", "sqli", "High", "high", "executed-live", "s", "GET /a?q=1", "", "").unwrap().id
        };
        let patch = db.create_finding_patch(found(old), old, "server.js", "why", CODE, CODE, "d", "a = 1", "a = 2").unwrap().id;
        db.update_task_status(old, "achieved").unwrap();
        let new = new_scan(db, site);
        let id = found(new);
        assert!(db.enqueue_fix(id).unwrap());
        (dir, patch, new, id)
    }

    #[tokio::test]
    async fn applied_fix_is_not_proposed_again() {
        let (eng, db) = test_engine();
        let (dir, patch, scan, finding) = found_again(&db);
        db.update_patch_status(patch, "applied", None, None).unwrap();
        std::fs::write(dir.path().join("server.js"), "a = 2\nb = 2\n").unwrap();
        use_ai(&db, |_| {
            tool("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "b = 2", "replace_block": "b = 3"}))
        })
        .await;
        eng.start_fixer(scan);
        until("the job is done", || state(&db, scan) == ["ready"]).await;
        assert_eq!(db.list_fix_jobs(scan).unwrap()[0].note, "restart");
        assert_eq!(proposals(&db, finding), 0);

        // The owner restarted the application and still wants another fix.
        assert!(db.ask_for_fix(finding).unwrap());
        eng.start_fixer(scan);
        until("another fix is there", || proposals(&db, finding) == 1).await;
        until("the job is done", || state(&db, scan) == ["ready"]).await;
        assert_eq!(db.list_fix_jobs(scan).unwrap()[0].note, "");
    }

    #[tokio::test]
    async fn undecided_fix_is_reused() {
        let (eng, db) = test_engine();
        let (dir, patch, scan, first) = found_again(&db);
        let old = db.get_finding_patch(patch).unwrap().unwrap();
        // The old fix also covered a second finding, which is found again too.
        let other = |scan| db.create_finding(scan, None, "XSS", "xss", "High", "high", "executed-live", "s", "GET /b?q=1", "", "").unwrap().id;
        assert!(db.link_patch(patch, other(old.exploration_id)).unwrap());
        let second = other(scan);
        assert!(db.enqueue_fix(second).unwrap());
        std::fs::write(dir.path().join("server.js"), "new line\na = 1\n").unwrap();
        use_ai(&db, |_| panic!("the AI has nothing to do")).await;
        eng.start_fixer(scan);
        until("both are ready", || state(&db, scan) == ["ready", "ready"]).await;
        let copy = &db.list_finding_patches(first).unwrap()[0];
        assert_ne!(copy.id, patch);
        assert_eq!((copy.root_cause.as_str(), copy.replace_block.as_str(), copy.shared_with.as_slice()), ("why", "a = 2", [second].as_slice()));
        assert!(copy.patched_code.starts_with("new line"), "made for the code as it is now");
        assert_eq!(db.list_finding_patches(second).unwrap()[0].id, copy.id);
    }

    /// The AI's own words must not be taken for the state of its service.
    #[tokio::test]
    async fn a_reason_that_mentions_429_is_a_failure() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        finding(&db, scan, "No limit on login");
        finding(&db, scan, "y");
        use_ai(&db, |body| {
            let task = body["messages"][1]["content"].as_str().unwrap();
            if task.contains("No limit on login") { text("It needs a rate_limit table and an answer with HTTP 429") } else { proposal() }
        })
        .await;
        eng.start_fixer(scan);
        until("both are decided", || state(&db, scan) == ["failed", "ready"]).await;
        assert!(db.list_fix_jobs(scan).unwrap()[0].error.contains("HTTP 429"));
    }

    #[tokio::test]
    async fn a_waiting_job_lets_the_others_go_first() {
        let (eng, db) = test_engine();
        let (_dir, _, scan) = site_with_code(&db);
        for name in ["always busy", "y", "z"] {
            finding(&db, scan, name);
        }
        use_ai(&db, |body| {
            let busy = body["messages"][1]["content"].as_str().unwrap().contains("always busy");
            if busy { Some(json!({"http": 504, "error": "slow"})) } else { proposal() }
        })
        .await;
        eng.start_fixer(scan);
        until("the others are ready", || state(&db, scan)[1..] == ["ready", "ready"]).await;
        assert_ne!(state(&db, scan)[0], "failed");
        eng.pause_fixes(scan).unwrap();
    }

    #[tokio::test]
    async fn a_declined_proposal_does_not_come_back() {
        let lock = tokio::sync::Mutex::new(());
        for undone in [false, true] {
            let (eng, db) = test_engine();
            let (_dir, _, second, found) = found_again(&db);
            let site = db.website_id_of_task(second).unwrap();
            eng.start_fixer(second);
            until("the old proposal is reused", || state(&db, second) == ["ready"]).await;
            let copy = db.list_finding_patches(found).unwrap()[0].id;
            if undone {
                apply_patch(&db, &lock, copy).await.unwrap();
                undo_patch(&db, &lock, copy).await.unwrap();
            } else {
                reject_patch(&db, &lock, copy).await.unwrap();
            }
            db.update_task_status(second, "achieved").unwrap();

            let third = new_scan(&db, site);
            let again = db.create_finding(third, None, "SQL injection", "sqli", "High", "high", "executed-live", "s", "GET /a?q=1", "", "").unwrap().id;
            assert!(db.enqueue_fix(again).unwrap());
            use_ai(&db, |_| {
                tool("propose_code_patch", json!({"file_path": "server.js", "root_cause": "r", "search_block": "a = 1", "replace_block": "a = 5"}))
            })
            .await;
            eng.start_fixer(third);
            until("a fix is ready", || state(&db, third) == ["ready"]).await;
            assert_eq!(db.list_finding_patches(again).unwrap()[0].replace_block, "a = 5", "undone: {undone}");
        }
    }
}
