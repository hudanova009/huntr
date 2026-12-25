# 10 — Cryptography & Raw HTTP Wire Testing (OWASP WSTG-CRYP)
Objective: Check cryptographic weaknesses and low-level HTTP proxy/backend framing bugs.
Checklist:
1. Inspect tokens, reset links, and IDs for weak randomness, sequential predictability, base64-encoded plaintext secrets, or MD5/SHA1 unsalted hashes.
2. Check sensitive data transmitted over plain HTTP or leaked in URL query strings (`?token=...`).
3. Use `raw_http` to test Host header injection, `X-Forwarded-Host` cache poisoning, CRLF header injection, and CL.TE/TE.CL framing anomalies on reverse proxies.
