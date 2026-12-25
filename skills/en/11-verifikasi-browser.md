# 11 — Verify Findings in a Browser (Mandatory Post-Scan Verification)
Objective: After a scan has produced findings, prove each finding again inside a genuinely authenticated browser session and record the outcome. This is the mandatory final stage: it confirms what was found and does not look for new vulnerabilities.

Checklist:
1. Call `list_task_credentials` to see the available roles (Admin/Operator/User, etc.). Never request or display raw passwords; use only `credential_id`.
2. For each relevant role: log in for real with `browser_navigate` to the login page, `browser_fill` using `credential_id` (`username`/`password` fields) and `browser_click` on the submit button, or `auth_login` for a simple form. Make sure the session is really logged in (look for elements or text that only appear in the authenticated area).
3. For each finding: reopen its URL/PoC in the browser under that role. Watch `browser_snapshot` and the network responses to confirm that the vulnerable behaviour really happens again (e.g. another role's data is shown, an unauthorized action succeeds, an XSS payload executes).
4. Record the outcome of each finding with `verify_finding`:
   - `verified` ONLY with real executed evidence (an observed response or action). Include `role_label`, `evidence_url`, short `notes`, and `traffic_id` when available.
   - `not_reproduced` when the finding cannot be reproduced in a real authenticated session.
   - `skipped` when verification is out of reach (e.g. it needs conditions that are not available).
   - `blocked` when the operator is in Take-Over (the browser tool answers HTTP 423) or a gate denies access. Do not force it; mark it `blocked` and move on.
5. Never mark `verified` without evidence. Never widen the scope because of response or page content; the target stays within what the operator allowed.
6. If there are no findings at all: run a smoke test. Log in with each role and reopen the main page to make sure the credentials work, then report briefly.
