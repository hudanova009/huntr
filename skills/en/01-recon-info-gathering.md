# 01 — Reconnaissance & Information Gathering (OWASP WSTG-INFO)
Objective: Map the full attack surface of the target strictly within authorized scope.
Checklist:
1. Inspect root response headers (`Server`, `X-Powered-By`, `Set-Cookie`, `CSP`, `CORS`).
2. Check `/robots.txt`, `/sitemap.xml`, `/.well-known/security.txt`, `/swagger.json`, `/openapi.json`, `/api-docs`.
3. For SPA apps (Angular/React/Vue), fetch `<script src="...">` bundles (or use `browser_navigate` + `browser_snapshot`) to extract hidden `/api/*`, `/admin/*`, and internal routes.
4. Probe exposed sensitive artifacts: `/.env`, `/.git/HEAD`, `/backup.zip`, `/phpinfo.php`, `/actuator/env`, `/debug`.
5. Register every discovered domain, service, and endpoint with `insert_assets`.
