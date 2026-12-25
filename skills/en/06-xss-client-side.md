# 06 — Client-Side Attacks (XSS, CSRF, Open Redirect — OWASP WSTG-CLNT)
Objective: Detect Reflected, Stored, and DOM XSS, CSRF, and client-side trust flaws.
Checklist:
1. Stored XSS: submit safe canary payloads (e.g. `"><img src=x onerror=alert(1)>`) in complaint forms, comments, profile names, or titles, then verify unescaped rendering in victim/admin view (via `web_fetch` or `browser_navigate`).
2. Reflected & DOM XSS: test search parameters, error messages, and URL hash fragments.
3. CSRF: check state-changing POST/PUT/DELETE endpoints using cookies — test if requests succeed without CSRF token or with stripped/forged `Origin`/`Referer`.
4. Open Redirect: test `redirect`, `next`, `return_url`, `callback` parameters with `https://evil.example` or `//evil.example`.
5. Clickjacking: verify sensitive actions cannot be framed (`X-Frame-Options` / `frame-ancestors`).
