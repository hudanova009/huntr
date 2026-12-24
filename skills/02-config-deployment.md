# 02 — Configuration & Deployment Security (OWASP WSTG-CONF)
Objective: Identify insecure server, header, CORS, and framework deployment settings.
Checklist:
1. Verify security headers: `Strict-Transport-Security`, `Content-Security-Policy`, `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`.
2. Test CORS by sending `Origin: https://evil.example` and checking if `Access-Control-Allow-Origin` reflects arbitrary origins with `Access-Control-Allow-Credentials: true`.
3. Test HTTP method tampering (`OPTIONS`, `PUT`, `DELETE`, `TRACE`, `PATCH`) and verb-override headers (`X-HTTP-Method-Override`, `X-Original-URL`).
4. Trigger benign malformed inputs to check for stack trace / SQL / framework debug disclosure (`APP_DEBUG=true`).
5. Report only configurations with concrete demonstrable impact or chained risk.
