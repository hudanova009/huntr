//! Repeats an attack after its fix was applied. The AI tests; whether the hole
//! counts as closed is decided from its answer and the requests it really made.

use crate::security::budget::{Budget, BudgetLedger, Spend};
use super::engine::{Conflict, Engine};
use super::prompts::RETEST_PROMPT;
use super::tools::retest_tools;
use crate::db::FindingPatchRecord;
use crate::poc::{attacks, clean_path, Attack, Sent};
use crate::security::intercept::{target_matches_scope, target_of};
use crate::tr;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::time::Duration;
use tokio::task::JoinHandle;

/// Longest retest, including the owner's answers to approval requests.
const LIMIT: Duration = Duration::from_secs(15 * 60);

/// What the AI says it saw.
#[derive(Debug, Clone, Default)]
pub struct RetestClaim {
    pub poc_works: bool,
    pub page_works: bool,
    pub notes: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RetestOutcome {
    Closed,
    StillOpen,
    Unsure,
}

impl RetestOutcome {
    fn state(self) -> &'static str {
        match self {
            RetestOutcome::Closed => "closed",
            RetestOutcome::StillOpen => "open",
            RetestOutcome::Unsure => "unsure",
        }
    }
}

/// Weigh the AI's answer against the requests made meanwhile. `findings` holds the
/// attacks of each finding. Also returns the reason for the owner.
pub fn judge(claim: &RetestClaim, findings: &[Vec<Attack>], traffic: &[Sent]) -> (RetestOutcome, String) {
    let unsure = |why: String| (RetestOutcome::Unsure, why);
    if traffic.is_empty() {
        return unsure(tr!("Tidak ada permintaan ke aplikasi selama uji ulang.", "No request reached the application during the test."));
    }
    let opened: Vec<String> = traffic.iter().map(|sent| clean_path(&sent.url)).collect();
    let mut all = findings.iter().flatten();
    if claim.poc_works && (findings.iter().any(Vec::is_empty) || all.clone().any(|a| opened.contains(&a.path))) {
        return (
            RetestOutcome::StillOpen,
            tr!(
                "Serangannya masih berhasil. Jalankan ulang aplikasi Anda bila perlu, lalu uji ulang.",
                "The attack still works. Restart your application if needed, then test again."
            ),
        );
    }
    if let Some(a) = all.clone().find(|a| !opened.contains(&a.path)) {
        return unsure(tr!("Alamat yang diserang ({}) tidak dibuka selama uji ulang.", "The attacked address ({}) was not opened during the test.", a.path));
    }
    if let Some(a) = all.find(|a| !traffic.iter().any(|sent| a.is_sent_by(sent))) {
        return unsure(tr!(
            "Serangan ke {} {} tidak benar-benar diulang selama uji ulang.",
            "The attack on {} {} was not really repeated during the test.",
            a.method,
            a.path
        ));
    }
    if findings.iter().any(Vec::is_empty) {
        return unsure(tr!(
            "Buktinya tidak menyebut alamat, jadi HUNTR tidak bisa memastikan serangannya diulang. Coba sendiri langkah pembuktiannya.",
            "The proof names no address, so HUNTR cannot tell whether the attack was repeated. Try the steps of the proof yourself."
        ));
    }
    if let Some(sent) = traffic.iter().find(|sent| sent.status >= 500) {
        return unsure(tr!(
            "Aplikasi menjawab error (HTTP {} di {}), jadi serangan yang gagal belum membuktikan apa pun.",
            "The application answered with an error (HTTP {} at {}), so a failed attack proves nothing yet.",
            sent.status,
            clean_path(&sent.url)
        ));
    }
    if !claim.page_works || !traffic.iter().any(|sent| (200..300).contains(&sent.status)) {
        return unsure(tr!(
            "Serangannya gagal, tetapi halamannya tidak terbukti masih berfungsi untuk pemakaian biasa.",
            "The attack fails, but the page was not shown to still work for normal use."
        ));
    }
    (
        RetestOutcome::Closed,
        tr!("Serangannya tidak berhasil lagi dan halamannya tetap berfungsi.", "The attack no longer works and the page still does."),
    )
}

/// A retest in progress. One per website: two would disturb each other.
pub(super) struct Retest {
    patch_id: i64,
    scan_id: i64,
    run: JoinHandle<()>,
}

impl Engine {
    pub fn start_retest(&self, patch: &FindingPatchRecord) -> Result<()> {
        let refuse = |why: String| Err(Conflict(why).into());
        if !matches!(patch.status.as_str(), "applied" | "verified_fixed") {
            return refuse(tr!(
                "Perbaikan ini belum diterapkan, jadi belum ada yang bisa diuji ulang.",
                "This fix has not been applied, so there is nothing to test again."
            ));
        }
        if !self.llm.has_configured_profile() {
            return refuse(tr!("Layanan AI belum diatur di Pengaturan.", "No AI service is set up in Settings."));
        }
        let website_id = self.db.website_id_of_task(patch.exploration_id)?;
        let running = self.running.lock().unwrap(); // no scan starts meanwhile
        if let Err(e) = self.refuse_other_scan(website_id, None, &running) {
            return refuse(tr!("{} Tunggu sampai selesai, lalu uji ulang.", "{} Wait until it is finished, then test again.", e));
        }
        let mut retests = self.retests.lock().unwrap();
        if retests.contains_key(&website_id) {
            return refuse(tr!("Uji ulang lain di website ini masih berjalan.", "Another test of this website is still running."));
        }
        self.db.begin_retest(patch.id)?;
        self.egress.cache_clear();
        let run = tokio::spawn(self.clone().run_retest(website_id, patch.clone()));
        retests.insert(website_id, Retest { patch_id: patch.id, scan_id: patch.exploration_id, run });
        Ok(())
    }

    /// A scan of the same website tests everything again anyway.
    pub(super) fn stop_retest_on(&self, website_id: i64) {
        self.stop_retests(|site, _| site == website_id);
    }

    pub(super) fn stop_retests_of_scan(&self, scan_id: i64) {
        self.stop_retests(|_, r| r.scan_id == scan_id);
    }

    pub fn stop_retest_of(&self, patch_id: i64) {
        self.stop_retests(|_, r| r.patch_id == patch_id);
    }

    fn stop_retests(&self, stop: impl Fn(i64, &Retest) -> bool) {
        self.retests.lock().unwrap().retain(|site, retest| {
            let ends = stop(*site, retest);
            if ends {
                retest.run.abort();
                let _ = self.db.cancel_retests(Some(retest.patch_id));
            }
            !ends
        });
    }

    async fn run_retest(self, website_id: i64, patch: FindingPatchRecord) {
        let scan = patch.exploration_id;
        self.emit(scan, "retest", "status", &tr!("Uji ulang perbaikan #{} dimulai", "Testing fix #{} again", patch.id));
        let (outcome, text) = self.test_again(&patch).await;
        let _ = self.db.finish_retest(patch.id, outcome.state(), &text);
        self.retests.lock().unwrap().remove(&website_id);
        self.emit(scan, "retest", "status", &tr!("Uji ulang perbaikan #{} selesai", "The test of fix #{} is finished", patch.id));
    }

    async fn test_again(&self, patch: &FindingPatchRecord) -> (RetestOutcome, String) {
        let scan = patch.exploration_id;
        let started = Utc::now();
        self.claims.lock().unwrap().remove(&scan);
        let mut findings = Vec::new();
        let mut task = format!("Fix #{} was applied to `{}`.\nCause: {}\n", patch.id, patch.file_path, patch.root_cause);
        for id in std::iter::once(patch.finding_id).chain(patch.shared_with.iter().copied()) {
            let Ok(Some(f)) = self.db.get_finding(id) else { continue };
            let cut = |s: &str| s.chars().take(1500).collect::<String>();
            task += &format!("\nFinding #{}: {} ({})\nSummary: {}\nPoC:\n{}\n", f.id, f.name, f.vuln_class, cut(&f.summary), cut(&f.poc));
            findings.push(attacks(&f.poc));
        }
        let site = self.db.website_id_of_task(scan).and_then(|id| self.db.get_website(id)).ok().flatten();
        task += &format!("\nThe application runs at {}. Test there, even if a PoC names another host.\n", site.map(|s| s.url).unwrap_or_default());
        for c in self.db.list_credentials_for_task(scan).unwrap_or_default() {
            task += &format!("- credential_id={} role=\"{}\" login_url={}\n", c.id, c.role_label, c.login_url);
        }

        let limits = &self.cfg.budgets;
        // Every finding takes a login, its attack, variants of it and a normal visit.
        let turns = limits.verification_turns.max(8) + 6 * findings.len() as i64;
        let budget = Budget::new(limits.verification_tokens, turns, 0);
        let ledger = BudgetLedger::new(budget, budget, Spend::default());
        let tools = retest_tools();
        let work = self.run_agent_turns(scan, None, "retest", RETEST_PROMPT, &task, &tools, turns as usize, false, &ledger);
        let result = tokio::time::timeout(LIMIT, work).await;

        let Some(claim) = self.claims.lock().unwrap().remove(&scan) else {
            let why = match result {
                Err(_) => tr!("Uji ulang melewati batas waktu.", "The test took too long."),
                Ok(Err(e)) => tr!("Uji ulang terhenti: {}", "The test stopped: {}", e),
                Ok(Ok(said)) => {
                    let said: String = said.trim().chars().take(300).collect();
                    tr!("AI berhenti tanpa hasil. Jawaban terakhirnya: \"{}\"", "The AI stopped without a result. Its last answer: \"{}\"", said)
                }
            };
            return (RetestOutcome::Unsure, why);
        };
        let traffic = self.requests_since(scan, started).await;
        let (outcome, why) = judge(&claim, &findings, &traffic);
        let notes = claim.notes.trim();
        (outcome, if notes.is_empty() { why } else { format!("{why}\n{notes}") })
    }

    /// Answers of the website to HUNTR's own tools and to the test browser.
    async fn requests_since(&self, scan: i64, started: DateTime<Utc>) -> Vec<Sent> {
        let mut requests: Vec<Sent> = self
            .db
            .search_traffic(Some(scan), None, None, 500)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.captured_at.parse::<DateTime<Utc>>().is_ok_and(|at| at >= started))
            .map(|t| {
                let body = self.traffic.read_blob(&t.req_hash).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
                Sent { status: t.status_code as u16, method: t.method, url: t.url, body }
            })
            .collect();
        requests.extend(self.browser.requests_since(scan, started).await);
        let scopes = self.db.list_task_scope(scan).unwrap_or_default();
        requests.retain(|sent| {
            let target = url::Url::parse(&sent.url).ok().and_then(|u| target_of(&u));
            target.is_some_and(|t| scopes.is_empty() || target_matches_scope(&t.host, t.port, &scopes))
        });
        requests
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::prompts::RETEST_PROMPT;
    use crate::agent::testing::{is_first, test_engine, text, tool, until, use_ai};
    use axum::http::StatusCode;
    use futures::future::join_all;
    use serde_json::{json, Value};

    fn claim(poc_works: bool, page_works: bool) -> RetestClaim {
        RetestClaim { poc_works, page_works, notes: "note".into() }
    }

    /// A retest of one finding with these answers to GET requests.
    fn weigh(claim: &RetestClaim, answers: &[(u16, &str)]) -> (RetestOutcome, String) {
        let sent = |(status, url): &(u16, &str)| Sent { status: *status, method: "GET".into(), url: url.to_string(), body: None };
        judge(claim, &[attacks("GET /search?q='")], &answers.iter().map(sent).collect::<Vec<_>>())
    }

    fn outcome(claim: &RetestClaim, answers: &[(u16, &str)]) -> RetestOutcome {
        weigh(claim, answers).0
    }

    const HIT: (u16, &str) = (200, "http://a.id/search?q=%27");

    #[test]
    fn closed_needs_a_dead_poc_and_a_living_page() {
        assert_eq!(outcome(&claim(false, true), &[HIT]), RetestOutcome::Closed);
        assert_eq!(outcome(&claim(false, false), &[HIT]), RetestOutcome::Unsure);
        assert_eq!(outcome(&claim(false, true), &[(403, HIT.1)]), RetestOutcome::Unsure, "nothing answered normally");
        assert_eq!(outcome(&claim(false, true), &[(403, HIT.1), (200, "http://a.id/")]), RetestOutcome::Closed);
    }

    #[test]
    fn server_errors_are_never_a_fix() {
        let traffic = [HIT, (500, "http://a.id/search?q=x")];
        assert_eq!(outcome(&claim(false, true), &traffic), RetestOutcome::Unsure);
        assert!(weigh(&claim(false, true), &traffic).1.contains("HTTP 500"));
    }

    #[test]
    fn no_request_means_unsure() {
        for c in [claim(false, true), claim(true, true)] {
            assert_eq!(outcome(&c, &[]), RetestOutcome::Unsure);
            assert_eq!(outcome(&c, &[(200, "http://a.id/other")]), RetestOutcome::Unsure, "the attacked address was never opened");
        }
    }

    #[test]
    fn working_poc_is_still_open() {
        assert_eq!(outcome(&claim(true, true), &[HIT]), RetestOutcome::StillOpen);
        assert_eq!(outcome(&claim(true, false), &[(500, HIT.1)]), RetestOutcome::StillOpen);
    }

    struct Lab {
        eng: Engine,
        db: crate::db::Database,
        address: String,
        findings: [i64; 2],
        patch: i64,
    }

    /// A finished scan of an application that answers everything with `status`,
    /// and one applied fix for two of its findings.
    async fn lab(status: StatusCode) -> Lab {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(move || async move { (status, "page") });
        tokio::spawn(async move { axum::serve(listener, app).await });
        let (eng, db) = test_engine();
        let site = db.create_website("A", &address, &[]).unwrap().id;
        let scan = db.create_website_scan(site, "S", "", "g", "custom", true, false, false).unwrap().id;
        let finding = |poc: &str| {
            db.create_finding(scan, None, "x", "", "High", "high", "executed-live", "s", poc, "", "").unwrap().id
        };
        let findings = [finding("GET /search?q=' HTTP/1.1"), finding("GET /admin/7 HTTP/1.1")];
        let patch = db.create_finding_patch(findings[0], scan, "server.js", "r", "", "", "", "a", "b").unwrap().id;
        assert!(db.link_patch(patch, findings[1]).unwrap());
        db.update_patch_status(patch, "applied", None, None).unwrap();
        Lab { eng, db, address, findings, patch }
    }

    impl Lab {
        fn record(&self) -> FindingPatchRecord {
            self.db.get_finding_patch(self.patch).unwrap().unwrap()
        }
        fn statuses(&self) -> [String; 2] {
            self.findings.map(|id| self.db.get_finding(id).unwrap().unwrap().status)
        }
        /// Runs a retest in which the AI opens both addresses and then answers.
        async fn retest(&self, answer: Option<Value>) -> FindingPatchRecord {
            self.db.list_llm_profiles().unwrap().iter().for_each(|p| assert!(self.db.delete_llm_profile(p.id).unwrap()));
            let address = self.address.clone();
            use_ai(&self.db, move |body| {
                let fetch = |path: &str| tool("web_fetch", json!({"url": format!("{address}{path}")}));
                if is_first(body, RETEST_PROMPT) {
                    let task = body["messages"][1]["content"].as_str().unwrap();
                    assert!(task.contains("GET /search?q=' HTTP/1.1") && task.contains("GET /admin/7 HTTP/1.1"), "{task}");
                    return fetch("/search?q='");
                }
                match body["messages"].as_array().unwrap().len() {
                    4 => fetch("/admin/8"),
                    6 => answer.clone(),
                    _ => text("done"),
                }
            })
            .await;
            self.eng.start_retest(&self.record()).unwrap();
            assert_eq!(self.record().retest_state, "running");
            until("the retest ends", || self.record().retest_state != "running").await;
            self.record()
        }
    }

    fn report(poc_works: bool, page_works: bool) -> Option<Value> {
        tool("report_retest", json!({"poc_works": poc_works, "page_works": page_works, "notes": "what the AI saw"}))
    }

    #[tokio::test]
    async fn closed_marks_patch_and_finding() {
        let lab = lab(StatusCode::OK).await;
        // An answer from before the fix proves nothing.
        let search = format!("{}/search?q='", lab.address);
        lab.eng.egress.cache_put(crate::agent::tools::answer_key(lab.record().exploration_id, &search, None), "old".into());
        let p = lab.retest(report(false, true)).await;
        assert_eq!((p.retest_state.as_str(), p.status.as_str()), ("closed", "verified_fixed"), "{}", p.retest_result);
        assert!(p.retest_result.contains("what the AI saw"));
        assert_eq!(lab.statuses(), ["fixed", "fixed"]);

        // It works again, for example after an older version was put online.
        let p = lab.retest(report(true, true)).await;
        assert_eq!((p.retest_state.as_str(), p.status.as_str()), ("open", "applied"));
        assert!(p.retest_result.contains("Jalankan ulang aplikasi"), "{}", p.retest_result);
        assert_eq!(lab.statuses(), ["open", "open"]);
    }

    #[tokio::test]
    async fn unsure_changes_nothing() {
        let broken = lab(StatusCode::BAD_GATEWAY).await;
        let p = broken.retest(report(false, true)).await;
        assert_eq!((p.retest_state.as_str(), p.status.as_str()), ("unsure", "applied"));
        assert!(p.retest_result.contains("HTTP 502"), "{}", p.retest_result);
        assert_eq!(broken.statuses(), ["open", "open"]);

        let healthy = lab(StatusCode::OK).await;
        for silent in [text("I think it is fixed."), None] {
            let p = healthy.retest(silent).await;
            assert_eq!((p.retest_state.as_str(), p.status.as_str()), ("unsure", "applied"));
            assert!(!p.retest_result.is_empty());
        }
    }

    /// Starts a retest whose AI never answers.
    async fn endless(lab: &Lab) {
        let listener = Box::leak(Box::new(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()));
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        lab.db.upsert_llm_profile("silent", "openai", &url, "", "m", "", 1, true, 200, 0).unwrap();
        lab.eng.start_retest(&lab.record()).unwrap();
        assert!(lab.eng.start_retest(&lab.record()).is_err(), "one at a time");
        assert_eq!(lab.record().retest_state, "running");
    }

    #[tokio::test]
    async fn retest_ends_with_what_it_tests() {
        // A new scan replaces it.
        let first = lab(StatusCode::OK).await;
        endless(&first).await;
        first.eng.start_task(first.record().exploration_id).unwrap();
        assert_eq!(first.record().retest_state, "");

        // So does undoing the fix.
        let second = lab(StatusCode::OK).await;
        endless(&second).await;
        second.eng.stop_retest_of(second.patch);
        assert_eq!(second.record().retest_state, "");

        // After a restart nothing is running anymore.
        let third = lab(StatusCode::OK).await;
        third.db.begin_retest(third.patch).unwrap();
        third.eng.resume_running_tasks();
        assert_eq!(third.record().retest_state, "");
    }

    /// A retest of one fix for findings with these PoCs. The AI sends `requests`
    /// (method, address, body) and then says the attack failed and the page works.
    async fn replay(pocs: &[&str], requests: &[(&str, &str, &str)]) -> FindingPatchRecord {
        let lab = lab(StatusCode::OK).await;
        let scan = lab.record().exploration_id;
        let ids: Vec<i64> = pocs
            .iter()
            .map(|poc| lab.db.create_finding(scan, None, "x", "", "High", "high", "executed-live", "s", poc, "", "").unwrap().id)
            .collect();
        let patch = lab.db.create_finding_patch(ids[0], scan, "server.js", "r", "", "", "", "a", "b").unwrap().id;
        for id in &ids[1..] {
            assert!(lab.db.link_patch(patch, *id).unwrap());
        }
        lab.db.update_patch_status(patch, "applied", None, None).unwrap();
        let calls: Vec<Option<Value>> = requests
            .iter()
            .map(|(method, path, body)| tool("web_fetch", json!({"method": method, "url": format!("{}{path}", lab.address), "body": body})))
            .chain([report(false, true)])
            .collect();
        use_ai(&lab.db, move |body| calls.get(body["messages"].as_array().unwrap().len() / 2 - 1).cloned().unwrap_or_else(|| text("done"))).await;
        let record = || lab.db.get_finding_patch(patch).unwrap().unwrap();
        lab.eng.start_retest(&record()).unwrap();
        until("the retest ends", || record().retest_state != "running").await;
        record()
    }

    #[tokio::test]
    async fn closed_needs_the_attack_itself() {
        let login = "POST /login HTTP/1.1\nHost: a.id\n\nuser=admin' OR 1=1--&pass=x";
        let steps = "1. Login (POST /login with {\"username\":\"staf\",\"password\":\"x\"})\n2. Buka GET /api/admin/users";
        let stored = "POST /comments HTTP/1.1\n\ntext=<script>1</script>\n\nThen GET /comments shows it.";
        let cases = [
            (login, &[("GET", "/login", "")][..], "only the page with the form"),
            (login, &[("POST", "/login", "user=staf&pass=secret")], "a normal login"),
            ("GET /search?q=' OR 1=1--", &[("GET", "/search?q=book", "")], "a normal search"),
            ("GET /search?q='", &[("GET", "/search?sort='", "")], "another input"),
            (steps, &[("POST", "/login", "{\"username\":\"staf\",\"password\":\"x\"}")], "only the login"),
            (stored, &[("GET", "/comments", "")], "nothing stored"),
            (stored, &[("POST", "/comments", "text=<b>1</b>")], "never looked at"),
            ("Log in as staff and press approve", &[("GET", "/", "")], "no address"),
        ];
        let results = join_all(cases.map(|(poc, requests, _)| async move { replay(&[poc], requests).await })).await;
        for (p, (_, _, why)) in results.iter().zip(cases) {
            assert_eq!((p.retest_state.as_str(), p.status.as_str()), ("unsure", "applied"), "{why}: {}", p.retest_result);
        }
        let cases = [
            (login, &[("POST", "/login", "user=admin'--&pass=y"), ("POST", "/login", "user=staf&pass=secret")][..]),
            ("GET /search?q=' OR 1=1--", &[("GET", "/search?q=%27+OR+1%3D1", ""), ("GET", "/search?q=book", "")]),
            (steps, &[("GET", "/api/admin/users", "")]),
            ("curl -c c -d 'u=staf' http://a.id/login && curl -b c http://a.id/api/admin/users", &[("GET", "/api/admin/users", "")]),
            ("Send POST /api/users/15/role with {\"role\":\"admin\"}. It's accepted.", &[("POST", "/api/users/16/role", "{\"role\": \"admin\"}")]),
            ("curl -X POST http://a.id/api/x -H 'Origin: http://evil.id' -d 'id=1'", &[("POST", "/api/x", "id=1")]),
            (stored, &[("POST", "/comments", "text=<script>2</script>"), ("GET", "/comments", "")]),
        ];
        let results = join_all(cases.map(|(poc, requests)| async move { replay(&[poc], requests).await })).await;
        for (p, (poc, _)) in results.iter().zip(cases) {
            assert_eq!(p.retest_state, "closed", "{poc}: {}", p.retest_result);
        }
    }

    #[tokio::test]
    async fn every_finding_of_a_fix_is_attacked() {
        let hit = ("GET", "/search?q='", "");
        assert_eq!(replay(&["GET /search?q='", "press approve"], &[hit]).await.retest_state, "unsure");
        assert_eq!(replay(&["GET /search?q='", "GET /admin"], &[hit]).await.retest_state, "unsure");
        // Several findings need more steps than one.
        let variants: Vec<String> = (0..10).map(|n| format!("/search?q='{n}")).collect();
        let many: Vec<_> = variants.iter().map(|path| ("GET", path.as_str(), "")).chain([("GET", "/admin", ""), ("GET", "/search?q=a", "")]).collect();
        let p = replay(&["GET /search?q='", "GET /admin"], &many).await;
        assert_eq!(p.retest_state, "closed", "{}", p.retest_result);
    }

    /// The page still answers, and then the attack finds nobody.
    #[tokio::test]
    async fn an_attack_without_an_answer_proves_nothing() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let lab = lab(StatusCode::OK).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dying = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for _ in 0..2 {
                let (mut call, _) = listener.accept().await.unwrap();
                let _ = call.read(&mut [0u8; 4096]).await;
                let _ = call.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npage").await;
            }
        });
        let scan = lab.record().exploration_id;
        lab.db.add_task_scope(scan, "url", &dying, true).unwrap();
        use_ai(&lab.db, move |body| match body["messages"].as_array().unwrap().len() {
            2 => tool("web_fetch", json!({"url": format!("{dying}/search?q=book")})),
            4 => tool("web_fetch", json!({"url": format!("{dying}/admin/7")})),
            6 => tool("web_fetch", json!({"url": format!("{dying}/search?q='")})),
            _ => report(false, true),
        })
        .await;
        lab.eng.start_retest(&lab.record()).unwrap();
        until("the retest ends", || lab.record().retest_state != "running").await;
        assert_eq!(lab.record().retest_state, "unsure", "{}", lab.record().retest_result);
    }
}
