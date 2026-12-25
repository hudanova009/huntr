# 03 — Authentication & Session Management (OWASP WSTG-ATHN & WSTG-SESS)
Objective: Test login flows, session cookies, JWT tokens, and password recovery.
Checklist:
1. Check `list_task_credentials` first — use `auth_login` or `browser_navigate`/`browser_fill`/`browser_click` to obtain real authenticated sessions for each test role.
2. Inspect session cookies for missing `HttpOnly`, `Secure`, `SameSite`, predictable session IDs, or session fixation (session ID unchanged before/after login).
3. If JWT is used: decode header/payload, test `alg: none`, signature stripping, weak HMAC secret, `kid` injection, and expired token acceptance.
4. Test login bypass (SQLi in login, empty/array password type confusion, response manipulation) and lack of rate limiting / account lockout.
5. Inspect password reset / OTP endpoints for token leakage, host header poisoning, or reusable reset tokens.
6. Verify logout truly invalidates the session/token server-side.
