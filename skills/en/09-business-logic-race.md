# 09 — Business Logic & Race Condition Testing (OWASP WSTG-BUSL)
Objective: Abuse multi-step workflows, state transitions, and concurrency windows.
Checklist:
1. Workflow Skip: attempt calling final step endpoints (e.g. approve/verify/submit) directly without completing prerequisite validation steps.
2. Numeric/Boundary Tampering: test negative quantities, zero prices, huge integers, or invalid status transitions (e.g. changing own complaint status to `approved`/`closed`).
3. TOCTOU Race Conditions: use `race_http` (5–15 synchronized last-byte requests) on one-time coupons, voting/liking limits, balance transfers, or duplicate submission guards.
4. Confirm measurable impact (e.g., "5 of 10 concurrent requests succeeded for a single-use action").
