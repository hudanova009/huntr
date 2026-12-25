# 05 — Server-Side Injection (SQLi, NoSQLi, CMDi, SSTI, XXE — OWASP WSTG-INPV)
Objective: Identify and prove server-side injection flaws on all user-controlled parameters.
Checklist:
1. Enumerate query params, JSON body fields, form inputs, search/sort/filter fields, and custom headers.
2. SQL Injection: test syntax error probes (`'`, `"'`), boolean-based (`' OR '1'='1` vs `' AND '1'='2`), and time-based blind payloads cleanly; prove actual data extraction or auth bypass.
3. NoSQL Injection: test JSON operator injection (`{"$ne": null}`, `{"$gt": ""}`) on MongoDB/JSON endpoints.
4. OS Command Injection: test separators (`;`, `|`, `$(...)`) on ping/export/PDF/filename inputs; verify output or OOB callback (`oob_allocate`).
5. SSTI: test `{{7*7}}`, `${7*7}`, `<%= 7*7 %>` in template-rendered fields (emails, PDFs, profile names).
6. XXE: test external entity resolution on XML/SVG/DOCX upload or SOAP endpoints.
