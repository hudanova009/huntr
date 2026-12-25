# 04 — Access Control, IDOR & Privilege Escalation (OWASP WSTG-ATHZ)
Objective: Detect Broken Access Control, Horizontal IDOR (BOLA), and Vertical Role Bypass (BFLA).
Checklist:
1. Authenticate with multiple test roles (e.g. Admin, Operator, User A, User B) via `list_task_credentials` + `auth_login` or Playwright browser.
2. Run `identity_diff` on every sensitive API/page endpoint discovered while browsing as Admin or User A.
3. Horizontal IDOR: using User A's session, request/modify/delete objects belonging to User B (swap numeric IDs, UUIDs, ticket numbers, user_id params).
4. Vertical Privilege Escalation: using User A or Guest session, call Admin/Operator endpoints (`/api/admin/*`, user management, export reports, status updates).
5. Mass Assignment: during profile update or registration (`POST`/`PUT`/`PATCH`), inject extra fields like `"role":"admin"`, `"is_admin":true`, `"verified":true`, `"level":1`.
6. Confirm every bypass with before/after evidence and bound `traffic_refs`.
