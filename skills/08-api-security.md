# 08 — API Security Testing (OWASP API Security Top 10)
Objective: Systematically audit REST and GraphQL APIs.
Checklist:
1. API1 (BOLA) & API5 (BFLA): run `identity_diff` across roles on all `/api/*` endpoints.
2. API3 (BOPLA / Excessive Data Exposure): inspect JSON responses for leaked password hashes, internal tokens, NIK/PII, or hidden admin fields; test mass assignment on write endpoints.
3. API4 (Unrestricted Resource Consumption): test oversized pagination (`?limit=999999`), missing rate limits on OTP/SMS/login.
4. API7 (SSRF): test URL-accepting fields (webhooks, avatar URL, PDF generator, import URL) with internal addresses or `oob_allocate` callback URLs.
5. GraphQL: check introspection query, batching abuse, and field-level authorization.
