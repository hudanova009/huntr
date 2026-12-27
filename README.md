<div align="center">

<img src="assets/huntr-logo.png" alt="HUNTR" width="160" height="160" />

# HUNTR

**Autonomous penetration testing that keeps its receipts.**

*<strong>H</strong>udanova <strong>U</strong>nified <strong>N</strong>etwork <strong>T</strong>esting &amp; <strong>R</strong>emediation*

Self-hosted, multi-agent offensive security — written in Rust. A planner breaks a goal into intents, workers run real HTTP and browser tools, and every finding is pinned to the request and response that proves it.

[![Release](https://img.shields.io/badge/release-v0.1.1-6C4BF5)](https://github.com/hudanova009/huntr/releases)
[![License](https://img.shields.io/badge/license-AGPL--3.0-6C4BF5)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-6C4BF5?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Angular](https://img.shields.io/badge/Angular-22-6C4BF5?logo=angular&logoColor=white)](https://angular.dev/)
[![SQLite](https://img.shields.io/badge/SQLite-WAL-6C4BF5?logo=sqlite&logoColor=white)](https://www.sqlite.org/)
[![Playwright](https://img.shields.io/badge/Playwright-sidecar-6C4BF5?logo=playwright&logoColor=white)](https://playwright.dev/)

**English** · [Bahasa Indonesia](README.id.md)

[Quick start](#quick-start) · [Screenshots](#screenshots) · [How it works](#how-it-works) · [Features](#features) · [Installation](#installation) · [Configuration](#configuration) · [Security](#security--disclaimer)

</div>

---

HUNTR is a self-hosted, LLM-driven penetration testing platform. It is **not a chat wrapper around a scanner**. A planner decomposes an authorized goal into intents; autonomous workers execute real tools — raw HTTP, a recording proxy, and a live Playwright browser — against a target you own; and a mandatory verification stage re-opens every finding, logged back in as each test account, before it reaches the report.

- **It explores, it doesn't chat.** Workers drive a real browser and real HTTP, harvest assets and endpoints, and follow the attack surface they discover.
- **Two graphs, one audit trail.** An *asset graph* of what exists and an *exploration graph* of what was tried — so coverage and evidence are never guesswork.
- **Findings with evidence.** Each finding is bound to the captured request/response that reproduces it. No proof, no finding.
- **Verification is mandatory.** After the scan, the agent re-authenticates as every test account and re-checks each finding; unverifiable ones are flagged, not shipped.
- **Model-agnostic and resilient.** A multi-LLM pool rotates across Groq, Gemini, OpenRouter, or local Ollama with a circuit breaker, so one provider going down doesn't stop the scan.

---

## Screenshots

|  |  |
| :---: | :---: |
| **Your websites, with two scans running** | **Start a scan** |
| ![Your websites](screenshots/en/home.jpg) | ![Start a scan](screenshots/en/start-scan.jpg) |
| **Live progress in plain words** | **The fix, side by side, applied only when you confirm** |
| ![Progress](screenshots/en/progress.jpg) | ![Fix](screenshots/en/finding-fix.jpg) |

<details>
<summary>More screenshots (AI services, playbooks)</summary>

|  |  |
| :---: | :---: |
| **Model-agnostic AI services** | **11 OWASP WSTG playbooks, toggleable** |
| ![AI services](screenshots/en/ai-services.jpg) | ![Playbooks](screenshots/en/playbooks.jpg) |

</details>

---

## Quick start

Build the single Rust binary and the Angular UI, then run the daemon:

```bash
# 1. Build the Angular operator UI
cd web && npm install && npm run build && cd ..

# 2. Build the release binary (bundles SQLite)
cargo build --release

# 3. Install the browser sidecar dependencies (uses your system Chrome/Edge)
cd browser-agent && npm install && cd ..

# 4. Generate a starter config, then serve
./target/release/huntr init-config
./target/release/huntr serve
```

Open **http://127.0.0.1:8787** and add an AI service under **Settings → AI services** (a free Groq or Gemini key works), then add your website and start its first scan. HUNTR opens in Indonesian; switch to English under **Pengaturan → Bahasa / Language**.

> **Authorization first.** Only ever point HUNTR at systems you own or are explicitly authorized to test. See [Security & disclaimer](#security--disclaimer).

---

## How it works

### Dual-graph architecture: asset graph + exploration graph

HUNTR keeps two separate graphs so that *what exists* and *what was tried* never blur together. The planner reads both to decide the next intent, and the report is built from the exploration graph's verified edges.

```mermaid
flowchart LR
    G[Goal + authorized scope] --> P[Planner]
    P -->|intents| W[Workers]
    W -->|raw HTTP · proxy · Playwright| T[(Target)]
    W --> AG[Asset graph<br/>endpoints · params · accounts]
    W --> EG[Exploration graph<br/>attempts · evidence]
    AG --> P
    EG --> P
    EG --> V[Verification stage]
    V -->|re-login per account,<br/>re-open each finding| R[Report MD · CSV · JSON]
```

### The engine loop

```mermaid
sequenceDiagram
    participant Planner
    participant Worker
    participant Interceptor
    participant Target
    participant DB as SQLite (WAL)
    Planner->>Worker: dispatch intent
    Worker->>Interceptor: proposed action (tool call)
    Interceptor-->>Worker: allow / ask / deny (scope + budget)
    Worker->>Target: raw_http / browser_navigate / bash_exec
    Target-->>Worker: response (captured as evidence)
    Worker->>DB: persist facts, assets, findings
    Worker-->>Planner: outcome → next intent
```

### Durable by default

State lives in an embedded **SQLite database in WAL mode** — tasks, the dual graph, captured traffic, the credential vault, and findings. If the daemon restarts mid-scan, running tasks and interrupted verifications **auto-resume** on boot.

---

## Features

### Evidence, not chat logs

- **One website, many scans.** Every website keeps its own scans, findings, traffic, test accounts and code folder; scan it again at any time and switch between results.
- **Two scans at the same time.** *Active scans* at the top of every page shows what is running and how far it is, and one click switches between them. The limit can be changed under **Settings → Speed**; a scan that does not fit is refused with the reason.
- **Traffic-bound findings.** Every finding references the exact request and response captured by the recording proxy or the raw-HTTP tool.
- **Live browser, recorded.** A Playwright sidecar drives real Chrome/Edge; the operator can watch it live, take over the session, or let the agent run.
- **Reports in three formats.** Export any scan as Markdown, CSV, or JSON — straight from the UI or `huntr report`.

### Control without slowing down

- **Scope lock.** Workers may only touch hosts and ports inside the authorized scope; everything else is denied at the interceptor.
- **Shell commands are the exception to watch.** A command that names one of HUNTR's own ports is denied and one that names a host outside the scope waits for your approval, but the shell itself runs with your user rights and can hide an address. For the strongest protection, add an *ask* rule for `bash_exec` and keep Turbo off, because Turbo approves *ask* rules by itself.
- **Approvals + Turbo.** Risky actions pause for approval by default; Turbo auto-approves in-scope *ask* rules while *deny* rules still block.
- **Budgets + circuit breaker.** Per-task budgets and a multi-LLM circuit breaker keep a run from spiralling in cost or stalling on a dead provider.

### From finding to fix

- **Fixes prepare themselves.** Set a code folder or an SSH server, and HUNTR looks up the code behind every finding while the scan is still running. One fix can close several findings with the same cause.
- **Only you change the code.** Every fix is a side-by-side red/green diff. Nothing is written until you confirm it, one click undoes it, and a proposal that no longer fits the file is prepared again.
- **"Closed" needs proof.** *Test again* repeats the attack on the running application, and HUNTR compares the requests that were really made with the proof. A fix only counts as proven when that attack was sent and fails, and the page still works; an application that is down or answers with errors, or a proof without an address, gives "not certain".
- **Scans you can compare.** Scan again and see what is new, what is still there, and what is no longer seen, on screen and in the reports. What you marked as "not a vulnerability" stays that way when it is surely the same finding, and the card says in which scan you decided it.
- **A scan that ends.** It stops when all goals are proven, when nothing is left to test, at the AI limit, or when you finish it, and it says which one it was.

### Assets and coverage

- **Asset graph.** Discovered endpoints, parameters, technologies, and test accounts, all first-class.
- **11 OWASP WSTG skill modules.** Recon, config, auth/session, access control, injection/XSS, file/path, API, and business-logic playbooks — each toggleable.
- **Test-account aware.** The agent manages its own test credentials and re-uses them for the verification pass.

### Platform

- **Single Rust binary.** Axum 0.8 API, Angular 22 UI served from disk, recording proxy, and the browser sidecar — one daemon.
- **Encrypted secret vault.** API keys and captured credentials are sealed with **AES-256-GCM**; JWT-signed sessions for the panel.
- **Indonesian and English.** One setting changes the interface, messages, reports, playbooks, and the language the AI writes findings and fixes in.
- **HTTP lab.** Raw-HTTP crafting and a race-condition / last-byte-sync harness for logic bugs.

---

## Installation

> **Requirements:** a recent stable Rust toolchain, Node.js 18+ and npm, and a system Chrome or Edge install for the browser sidecar. No separate database or Chromium download is needed — SQLite is bundled and the sidecar reuses your installed browser.

### Ready-to-run single `.exe` (Windows)

**[Download `HUNTR.exe` from the latest release](https://github.com/hudanova009/huntr/releases/latest)**, check its SHA-256 against the one on the release page, then double-click it. No Rust or Node.js install is needed, only Chrome or Edge.

To build it yourself, run `buat-exe.bat` on a build PC; the result is `dist\HUNTR.exe`. The recipient's guide (SmartScreen, Smart App Control, antivirus, SHA-256 verification, data import) is in [`deploy/README-exe.md`](deploy/README-exe.md).

### Build from source

```bash
git clone https://github.com/hudanova009/huntr.git
cd huntr

# Angular UI → web/dist/web/browser
cd web && npm install && npm run build && cd ..

# Rust daemon → target/release/huntr
cargo build --release

# Browser sidecar deps
cd browser-agent && npm install && cd ..
```

### Run

```bash
./target/release/huntr init-config          # writes huntr.json
./target/release/huntr serve                # API+UI :8787, proxy :8788, sidecar :8789
```

### CLI

| Command | Purpose |
| --- | --- |
| `huntr serve` | Start the API, operator UI, recording proxy, and browser sidecar |
| `huntr init-config` | Generate a starter `huntr.json` |
| `huntr new-task --title … --goal … --domain example.com` | Create an autonomous task from the CLI |
| `huntr add-llm --name … --format … --model …` | Add an LLM provider profile |
| `huntr report --task-id 1 --format md` | Export a task report (md · json · csv) |

---

## Configuration

**Ports.** The daemon binds three loopback ports by default: `8787` (panel + API, serves the Angular UI), `8788` (recording HTTP proxy), and `8789` (Playwright browser sidecar). Override the first two with `--addr` / `--proxy-addr`, or disable the proxy with `--no-proxy`.

**LLM providers.** Add providers in the UI (**Settings → AI services**) or from the CLI. Supported formats: `openai` (OpenAI-compatible, e.g. Groq / OpenRouter), `anthropic`, `openai-responses`, and `ollama` (local, keyless). Add two or more profiles to get automatic **failover** — if one provider errors, the pool rotates to the next by priority.

```bash
# Example: a Groq profile as the default engine
./target/release/huntr add-llm \
  --name groq-free \
  --format openai \
  --model openai/gpt-oss-120b \
  --base-url https://api.groq.com/openai/v1 \
  --api-key "$GROQ_API_KEY" \
  --default
```

**Database.** An embedded SQLite file (WAL mode) created on first run; path is set in `huntr.json`. Secrets are encrypted at rest with a key generated into the configured key directory.

**Skills.** The 11 OWASP WSTG playbooks are seeded from `skills/id` or `skills/en` (following the language setting) on boot and can be edited, disabled, or extended from the UI.

---

## Security & disclaimer

HUNTR is an **offensive security tool for authorized testing only.**

- Use it exclusively against systems you own or have **explicit, written permission** to test. Unauthorized scanning or exploitation is illegal in most jurisdictions.
- Scope lock, approvals, and deny rules are safety controls — not a licence to point the tool at third-party systems.
- All processing is **self-hosted**; targets and captured traffic stay on your infrastructure. Review your chosen LLM provider's data policy before sending request/response evidence to a hosted model, or use local Ollama to keep everything offline.

The authors accept no liability for misuse. You are responsible for operating within the law and your authorization.

---

## Acknowledgements

HUNTR stands on the shoulders of two open-source projects. Our sincere thanks to their authors and contributors:

- **[ARTEX](https://github.com/BaaRai/ARTEX)** (AGPL-3.0), by BaaRai and contributors, originally created by [Autumn-27](https://github.com/Autumn-27). HUNTR's foundation comes from here: the planner/worker design, the separate asset and exploration graphs, and findings bound to their evidence. HUNTR is a Rust + Angular rewrite, and parts of its engine are ported from ARTEX's Go code.
- **[0security](https://github.com/0sec-labs/0security)** (Apache-2.0), by 0sec-labs. It inspired combining static code analysis with testing from the outside. HUNTR can optionally run their scanner, [foxguard](https://github.com/0sec-labs/foxguard) (Apache-2.0), to map a website's local code folder before a scan.

HUNTR is an independent project and is not affiliated with or endorsed by either of them.

---

## License

Licensed under the **GNU Affero General Public License v3.0 or later** (AGPL-3.0-or-later). See [LICENSE](LICENSE).
